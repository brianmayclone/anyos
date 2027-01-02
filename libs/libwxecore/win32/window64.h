// SPDX-License-Identifier: MIT
// Win64 class dispatch and window data live in the PE process. The kernel
// continues to route messages to the same entry point after subclassing.
#include "accprop.h"
#include "button.h"
#include "caret64.h"
#include "pointer.h"
typedef uintptr_t (*WindowProc64)(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t wxe_class_info(uintptr_t, u32 *, uintptr_t *);
int DeleteObject(uintptr_t);
extern void *malloc(size_t);
extern void free(void *);
// Win64 WINDOWPLACEMENT contains only 32-bit coordinates and flags.
// The current desktop has one work area and no independent icon positions.
typedef struct {
    u32 length, flags, show;
    int min_x, min_y, max_x, max_y;
    int left, top, right, bottom;
} Placement64;
_Static_assert(sizeof(Placement64) == 44, "WINDOWPLACEMENT");
typedef struct {
    Placement64 destroying;
    uintptr_t h, proc, instance, parent, id, user, child_of, font;
    u32 style, extended, tid, serial, size;
    u32 framed, framed_ex; // the styles behind the current frame
    u32 layer_flags, color_key, alpha;
    void *composition[2];
    u32 caption, caption_press, caption_button;
    int zoomed;       // the last state reported by the desktop
    u32 zoom_request; // 1 restore, 2 maximize: asked for, not yet confirmed
    uintptr_t caption_point;
    int static_control; // native base class, retained when start_derived changes class_name
    u32 static_colors[2]; // last solid background and text sent to the desktop
    int owner_button, drawing, reparented, edit;
    u32 ending; // see ending.h
    int modal_state, dialog_unit, dialog_unit_y, text_kind; // TEXT_ANSI, TEXT_WIDE
    uintptr_t modal_result;
    unsigned char *extra;
    struct WindowProperty *properties;
    struct WindowStore *shell_store;
    u32 touch_policy, shown, initial_size;
    int put_away; // hidden by ShowOwnedPopups
    int popup_restore[4];
    ScrollState scroll[3];
    Annotation *annotations;
    struct Subclass64 *subclasses;
    uintptr_t subclass_order, subclass_cursor, system_menu;
    uintptr_t image;
    int image_owned; // loaded from a dialog template
    uintptr_t icons[3]; // small, large, of the class or the program file
    uintptr_t dialog_font;
    u32 menu_hash; // of the menu that the desktop shows
    int erased;    // no WM_ERASEBKGND is due
    int told[4];   // outer bounds in the last WM_WINDOWPOSCHANGED
    u32 size_known, size_state, size_sent; // the last WM_SIZE, see size_report.h
    // A window without pixels, such as a message-only one, cannot hold its
    // children itself. Each of them lives in a hidden carrier until SetParent
    // shows it elsewhere. `carrying` is the carrier of a child in creation.
    // `behind` is its place there, see moved_order64.h.
    uintptr_t carrier, carrying, behind;
    const u16 *class_name; // of a control drawn by the desktop
    uintptr_t front;       // the program's procedure before such a control, see derived64.h
    int front_ended, base_painted; // see paint_front
    int drawn; // see sibling_layer.h
} Window64;
static Window64 bindings[WINDOWS];
#define MESSAGE_ONLY (UINTPTR_MAX - 2) // HWND_MESSAGE as parent
static u32 next_serial;

static Window64 *binding(uintptr_t h) {
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (bindings[i].h == h)
            return &bindings[i];
    return NULL;
}
uintptr_t WIN(GetWindow, 8) GetWindow(uintptr_t, u32);
DISPATCH_IMPORT uintptr_t GetForegroundWindow(void);
int WIN(GetWindowLongW, 8) GetWindowLongW(uintptr_t, int);
#include "window_order.h"
typedef int (*EnumProc64)(uintptr_t, intptr_t);
static uintptr_t child_parent(const Window64 *b) {
    return b->child_of ? b->child_of : (b->style & 0x40000000) ? b->parent : 0;
}

// A callback can destroy, recreate, or reparent a window before we reach
// it. Snapshot the initial membership and recheck each binding generation.
static int enumerate_windows(uintptr_t root, u32 tid, EnumProc64 fn, intptr_t data) {
    if (!fn) return fail(87);
    OrderedWindow *items = malloc(WINDOWS * sizeof(*items));
    if (!items) return fail(8);
    unsigned n = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = &bindings[i];
        if (!b->h || b->h == root || (tid && tid != b->tid) || b->parent == MESSAGE_ONLY)
            continue;
        uintptr_t parent = child_parent(b);
        if (root) {
            for (unsigned depth = 0; parent && parent != root && depth < WINDOWS; ++depth) {
                Window64 *up = binding(parent);
                parent = up ? child_parent(up) : 0;
            }
        }
        if (parent == root)
            items[n++] = (OrderedWindow){.h = b->h, .owner = b->parent, .serial = b->serial};
    }
    leave();
    if (!root) order_windows(items, n);
    int result = !tid || n;
    for (unsigned i = 0; i < n; ++i) {
        enter();
        Window64 *b = binding(items[i].h);
        int valid = b && b->serial == items[i].serial;
        leave();
        if (valid && !fn(items[i].h, data)) {
            result = 0;
            break;
        }
    }
    free(items);
    return result;
}
int WIN(EnumChildWindows, 12) EnumChildWindows(uintptr_t root, EnumProc64 fn, intptr_t data) {
    return enumerate_windows(root, 0, fn, data);
}
int WIN(EnumWindows, 8) EnumWindows(EnumProc64 fn, intptr_t data) {
    return enumerate_windows(0, 0, fn, data);
}
int WIN(EnumThreadWindows, 12) EnumThreadWindows(u32 tid, EnumProc64 fn, intptr_t data) {
    return enumerate_windows(0, tid ? tid : me(), fn, data);
}

// Another process can take one of our windows into its own, see peers.rs.
// Call without the queue lock before a parent of a root window is used.
static void sync_container(uintptr_t h) {
    if (!h || h >= 0x7ffe0000) return;
    uintptr_t parent = WxePeers(PEER_CONTAINER, h, 0, 0);
    enter();
    Window64 *b = binding(h);
    if (b && b->proc && parent && b->child_of != parent) {
        b->parent = b->child_of = parent;
        b->reparented = 1;
    } else if (b && !parent && b->child_of && !raw_owner(b->child_of)) {
        b->parent = b->child_of = 0; // released, or the container is gone
    }
    leave();
}

#include "subclass64.h"

extern uintptr_t CreateMenu(void);
extern int IsMenu(uintptr_t);
extern int DestroyMenu(uintptr_t);
extern void wxe_init_system_menu(uintptr_t, u32);

__declspec(dllexport) uintptr_t GetSystemMenu(uintptr_t h, int revert) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b || !(b->style & 0x80000)) { // WS_SYSMENU
        leave();
        PeerInfo peer; // The menu of another process is not available here.
        return b || peer_info(h, &peer) ? 0 : fail(1400);
    }
    if (revert) {
        if (b->system_menu)
            DestroyMenu(b->system_menu);
        b->system_menu = 0;
    } else if (!IsMenu(b->system_menu)) {
        b->system_menu = CreateMenu();
        if (b->system_menu)
            wxe_init_system_menu(b->system_menu, b->style);
    }
    uintptr_t result = b->system_menu;
    leave();
    return result;
}

#include "clipboard64.h"

static unsigned queue_slot(u32 tid);
static uintptr_t capture_window;
static void power_release_window(uintptr_t h);
static void device_release_window(uintptr_t h);
unsigned wxe_release_window_store(struct WindowStore *store);

struct WindowStore **wxe_window_store_lock(uintptr_t hwnd) {
    enter();
    Window64 *b = hwnd ? binding(hwnd) : NULL;
    if (b) return &b->shell_store;
    leave();
    return NULL;
}

void wxe_window_store_unlock(void) { leave(); }

static void class_menu(uintptr_t h);
static void release_binding(Window64 *b) {
    wxe_pointer_blur(b->h);
    power_release_window(b->h);
    device_release_window(b->h);
    wxe_caret_release(queue_slot(b->tid), b->h);
    if (capture_window == b->h) {
        capture_window = 0;
        wxe_pointer_recenter();
    }
    if (clipboard_window == b->h) clipboard_window = 0;
    if (clipboard_owner == b->h) clipboard_owner = 0;
    if (b->system_menu)
        DestroyMenu(b->system_menu);
    if (!child_parent(b) && IsMenu(b->id))
        DestroyMenu(b->id);
    if (b->dialog_font)
        DeleteObject(b->dialog_font);
    if (b->image_owned)
        DeleteObject(b->image);
    while (b->subclasses)
        unlink_subclass(&b->subclasses);
    free_properties(b->properties);
    if (b->shell_store) wxe_release_window_store(b->shell_store);
    wxe_acc_destroy(b->annotations);
    if (b->extra)
        free(b->extra);
    *b = (Window64){0};
}

Annotation **wxe_acc_lock(u32 hwnd, u32 *serial) {
    enter();
    Window64 *b = hwnd ? binding(hwnd) : NULL;
    if (!b || (*serial && *serial != b->serial)) {
        leave();
        return NULL;
    }
    *serial = b->serial;
    return &b->annotations;
}

void wxe_acc_unlock(void) { leave(); }

// A desktop target owns its slot until release or HWND destruction.
// Compare the owner pointer on detach so a reused HWND stays untouched.
u32 wxe_bind_target(uintptr_t hwnd, int top, void *target, int attach) {
    enter();
    Window64 *window = hwnd ? binding(hwnd) : NULL;
    u32 error = 0;
    if (!window) error = 0x80070578;
    else if (!attach) {
        if (window->composition[!!top] == target) window->composition[!!top] = NULL;
    } else if (window->tid != me()) error = 0x8001010e;
    else if (window->composition[!!top]) error = 0x88980800; // DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED
    else window->composition[!!top] = target;
    leave();
    return error;
}

DISPATCH_IMPORT int WxeChildSprites(uintptr_t, uintptr_t, const void *);
void wxe_publish_visual(uintptr_t hwnd, void *target, uintptr_t count, const void *nodes) {
    enter();
    Window64 *window = binding(hwnd);
    // A child shows one tree above its own picture, preferably the topmost
    // one. A window shows the tree that belongs below its children.
    int child = window && child_parent(window) != 0;
    int current = window && window->composition[child && window->composition[1]] == target;
    leave();
    if (current) WxeChildSprites(hwnd, count, nodes);
}
DISPATCH_IMPORT int WxeChildLayer(uintptr_t, uintptr_t, uintptr_t, uintptr_t);
void wxe_repaint_layer(uintptr_t);

__declspec(dllexport) int SetLayeredWindowAttributes(uintptr_t hwnd, u32 key, unsigned char alpha, u32 flags) {
    enter();
    Window64 *b = hwnd ? binding(hwnd) : NULL;
    if (!b || !(b->extended & 0x80000) || !flags || flags > 3) {
        u32 error = !b ? 1400 : 87;
        leave();
        return fail(error);
    }
    u32 serial = b->serial, bitmap = !(b->extended & 0x200000);
    leave();
    // Without a GDI picture there is nothing to key or to fade.
    if (bitmap && !WxeChildLayer(hwnd, flags, key, alpha)) return fail(50);
    enter();
    b = binding(hwnd);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
    b->layer_flags = flags;
    b->color_key = key;
    b->alpha = alpha;
    leave();
    // Re-present the original GDI surface. Repeated opacity changes must
    // never accumulate rounding or destroy the pixels under a color key.
    wxe_repaint_layer(hwnd);
    return 1;
}

__declspec(dllexport) int GetLayeredWindowAttributes(uintptr_t hwnd, u32 *key, unsigned char *alpha, u32 *flags) {
    enter();
    Window64 *b = hwnd ? binding(hwnd) : NULL;
    if (!b || !b->layer_flags) {
        leave();
        return fail(b ? 87 : 1400);
    }
    if (key) *key = b->color_key;
    if (alpha) *alpha = (unsigned char)b->alpha;
    if (flags) *flags = b->layer_flags;
    leave();
    return 1;
}

DISPATCH_IMPORT int IsWindowVisible(uintptr_t);
int WIN(InvalidateRect, 12) InvalidateRect(uintptr_t, const void *, int);
static uintptr_t change_style(uintptr_t h, u32 serial, int index, u32 old, u32 value);
// Tells the desktop about a new owner (0) or a lock (1) of a top-level window.
DISPATCH_IMPORT int WxeWindowRelation(uintptr_t, int, uintptr_t);
static uintptr_t exchange_front(Window64 *, int write, uintptr_t value, int wide);
static void end_fronts_of(uintptr_t parent);
static uintptr_t window_data(uintptr_t h, int index, u32 bytes, int write, uintptr_t value) {
    if (h == DESKTOP_WINDOW) {
        if (write) return fail(5);
        return index == -16 ? (u32)DESKTOP_STYLE : 0;
    }
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b) {
        leave();
        PeerInfo peer;
        if (!peer_info(h, &peer)) return fail(1400);
        if (write) return fail(5); // Only the owner changes window data.
        switch (index) {
        case -20: return peer.extended;
        case -16: return (peer.style & ~0x10000000u) | (peer.visible ? 0x10000000u : 0);
        case -8: return peer.parent;
        }
        return fail(5);
    }
    // cbWndExtra is byte-addressed. A LONG can occupy the last four
    // bytes of a region where a LONG_PTR no longer fits.
    if (index >= 0) {
        if ((u32)index > b->size || b->size - (u32)index < bytes) {
            leave();
            return fail(1413);
        }
        uintptr_t old = 0;
        __builtin_memcpy(&old, b->extra + index, bytes);
        if (write)
            __builtin_memcpy(b->extra + index, &value, bytes);
        leave();
        return old;
    }
    uintptr_t *field = NULL;
    switch (index) {
    case -21: field = &b->user; break;
    case -20:
    case -16: {
        u32 style = index == -20 ? b->extended : b->style;
        // The visible bit follows ShowWindow, SetWindowPos and rebar
        // changes. Query it outside the message queue lock.
        if (!write && index == -16 && b->tid == me()) {
            leave();
            return (style & ~0x10000000u) | (IsWindowVisible(h) ? 0x10000000u : 0);
        }
        // A dialog can give a native pushbutton to its owner after creation.
        // Keep the native click target. Only its painting changes hands.
        if (write && index == -16 && !b->proc && b->parent && b->tid == me() &&
            (style & 0x40000000u) && ((style & 15) <= 1 || b->owner_button) &&
            ((u32)value & 15) == 11 && is_button((uintptr_t)b->class_name, 1)) {
            u32 serial = b->serial;
            leave();
            u32 old = (style & ~0x10000000u) | (IsWindowVisible(h) ? 0x10000000u : 0);
            if ((u32)value != ((old & ~15u) | 11u)) return fail(50);
            enter();
            b = binding(h);
            if (!b || b->serial != serial || b->style != style) {
                leave();
                return fail(1400);
            }
            uintptr_t parent = b->parent;
            b->style = (style & ~15u) | 11u;
            b->owner_button = 1;
            leave();
            if (old != (u32)value) InvalidateRect(parent, NULL, 0);
            SetLastError(0);
            return old;
        }
        // WS_CHILD changes with SetParent only.
        u32 serial = b->serial;
        int own = b->proc && b->tid == me() &&
            (index == -20 || !((style ^ (u32)value) & 0x40000000u));
        leave();
        if (!write) return style;
        if (own && index == -16) style = (style & ~0x10000000u) | (IsWindowVisible(h) ? 0x10000000u : 0);
        return own ? change_style(h, serial, index, style, (u32)value) : fail(50);
    }
    case -12: field = &b->id; break;
    case -8: field = &b->parent; break;
    case -6: field = &b->instance; break;
    case -4:
        if (!b->proc && b->class_name && bytes == sizeof(uintptr_t) && (value || !write)) {
            uintptr_t old = exchange_front(b, write, value, 1);
            leave();
            return old;
        }
        if (b->proc && bytes == sizeof(uintptr_t))
            field = &b->proc;
        break;
    }
    if (!field || (index == -4 && write && !value)) {
        leave();
        return fail(field ? 87 : 1413);
    }
    if (write && index == -8 && !child_parent(b) && b->parent != MESSAGE_ONLY) {
        // A top-level window gets another owner, or none.
        leave();
        if (value == 1) value = 0; // GetDesktopWindow, which owns nothing
        if (value && !IsWindow(value)) return fail(1400);
        enter();
        b = binding(h);
        uintptr_t before = b ? b->parent : 0;
        if (b) b->parent = value;
        leave();
        if (!b) return fail(1400);
        WxeWindowRelation(h, 0, value);
        return before;
    }
    if (write && (index == -8 || (index == -12 && !(b->style & 0x40000000)))) {
        leave();
        return fail(50);
    }
    uintptr_t old = *field;
    if (write)
        *field = value;
    leave();
    return old;
}

// ANSI programs get the ANSI procedure of a native control.
static uintptr_t control_w(uintptr_t, u32, uintptr_t, uintptr_t), control_a(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t wxe_list_procedure(int wide);
static uintptr_t own_kind(uintptr_t proc, int index, int kind) {
    if (index != -4 || kind != TEXT_ANSI) return proc;
    return proc == (uintptr_t)control_w ? (uintptr_t)control_a : proc == wxe_list_procedure(1) ? wxe_list_procedure(0) : proc;
}
static uintptr_t set_window_data(uintptr_t h, int index, uintptr_t value, int kind) {
    uintptr_t old = own_kind(window_data(h, index, 8, 1, value), index, kind);
    if (index == -4 && old) {
        enter();
        Window64 *b = binding(h);
        if (b) b->text_kind = kind;
        leave();
    }
    return old;
}

#define WINDOW_ACCESSORS(S, KIND) \
    __declspec(dllexport) uintptr_t GetWindowLongPtr##S(uintptr_t h, int i) { \
        return own_kind(window_data(h, i, 8, 0, 0), i, KIND); \
    } \
    __declspec(dllexport) uintptr_t SetWindowLongPtr##S(uintptr_t h, int i, uintptr_t v) { \
        return set_window_data(h, i, v, KIND); \
    } \
    __declspec(dllexport) int GetWindowLong##S(uintptr_t h, int i) { \
        return (int)window_data(h, i, 4, 0, 0); \
    } \
    __declspec(dllexport) int SetWindowLong##S(uintptr_t h, int i, int v) { \
        return (int)window_data(h, i, 4, 1, (u32)v); \
    } \
    __declspec(dllexport) uintptr_t CallWindowProc##S(WindowProc64 proc, uintptr_t h, u32 m, uintptr_t w, uintptr_t l) { \
        return proc ? proc(h, m, w, l) : fail(87); \
    }
WINDOW_ACCESSORS(A, TEXT_ANSI)
WINDOW_ACCESSORS(W, TEXT_WIDE)
#undef WINDOW_ACCESSORS

// A hidden helper window is neither minimized nor maximized merely
// because it has no visible native surface.
int WIN(IsIconic, 4) IsIconic(uintptr_t h) {
    return (GetWindowLongW(h, -16) & 0x20000000) != 0;
}
int WIN(IsZoomed, 4) IsZoomed(uintptr_t h) {
    return (GetWindowLongW(h, -16) & 0x01000000) != 0;
}

int WIN(IsWindow, 4) IsWindow(uintptr_t h) {
    if (h == DESKTOP_WINDOW) return 1;
    enter();
    int valid = h && raw_owner(h) != 0;
    leave();
    PeerInfo peer;
    return valid || peer_info(h, &peer);
}

// Process awareness is independent of per-thread overrides.
DISPATCH_IMPORT int IsProcessDPIAware(void);
DISPATCH_IMPORT int SetProcessDpiAwarenessContext(intptr_t);
DISPATCH_IMPORT u32 GetProcessId(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);

u32 WIN(SetProcessDpiAwareness, 4) SetProcessDpiAwareness(int mode) {
    // Share USER32's one-time process policy, including any manifest.
    // The WXE desktop has no per-monitor WM_DPICHANGED notifications.
    if (mode < 0 || mode > 2)
        return 0x80070057; // E_INVALIDARG
    if (mode == 2)
        return 0x80070032; // HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)
    return SetProcessDpiAwarenessContext(mode ? -2 : -1) ? 0 : 0x80070005;
}

u32 WIN(GetProcessDpiAwareness, 8) GetProcessDpiAwareness(uintptr_t process, int *awareness) {
    if (!awareness)
        return 0x80070057; // E_INVALIDARG
    if (process && process != UINTPTR_MAX) {
        u32 pid = GetProcessId(process);
        if (!pid)
            return GetLastError() == 5 ? 0x80070005 : 0x80070057;
        // The WXE desktop is scoped to this process. A valid handle to
        // another process never makes its DPI state available here.
        if (pid != GetCurrentProcessId())
            return 0x80070005; // E_ACCESSDENIED
    }
    *awareness = IsProcessDPIAware() ? 1 : 0;
    return 0;
}

// WXE never refuses a parent of another awareness. The behavior is only a
// property of the thread, kept in the USER32 area of its TEB.
static volatile int *dpi_hosting(void) {
    unsigned char *block;
    __asm__("movq %%gs:0x30, %0" : "=r"(block));
    return (volatile int *)(block + 0x9e8);
}
int WIN(GetThreadDpiHostingBehavior, 0) GetThreadDpiHostingBehavior(void) {
    return *dpi_hosting();
}

int WIN(SetThreadDpiHostingBehavior, 4) SetThreadDpiHostingBehavior(int mode) {
    if (mode != 0 && mode != 1) { // DPI_HOSTING_BEHAVIOR_DEFAULT and _MIXED
        SetLastError(87);
        return -1; // DPI_HOSTING_BEHAVIOR_INVALID
    }
    int previous = *dpi_hosting();
    *dpi_hosting() = mode;
    return previous;
}

// Context constants can be inspected even when the corresponding
// per-monitor or GDI-scaled mode cannot be selected in WXE.
int WIN(GetAwarenessFromDpiAwarenessContext, 4) GetAwarenessFromDpiAwarenessContext(intptr_t context) {
    switch (context) {
        case -1: case -5: return 0; // unaware, including GDI scaling
        case -2: return 1;          // system aware
        case -3: case -4: return 2; // per-monitor v1 and v2
        default: return -1;
    }
}

// Valid means that the system supports it: a thread can select it. Programs
// switch to every valid context in turn and expect it to be in effect.
int WIN(IsValidDpiAwarenessContext, 4) IsValidDpiAwarenessContext(intptr_t context) {
    return context == -1 || context == -2;
}
int WIN(AreDpiAwarenessContextsEqual, 8) AreDpiAwarenessContextsEqual(intptr_t a, intptr_t b) {
    return a == b && GetAwarenessFromDpiAwarenessContext(a) != -1;
}

// CREATE_PROC passes a stack-local CREATESTRUCT. Establish the binding
// before WM_NCCREATE so the app may set GWLP_USERDATA or subclass there.
// Whether a window of another thread, or one above it, ends right now.
// Called with the queue lock held.
static int parent_gone(uintptr_t parent) {
    const Window64 *up = parent ? binding(parent) : NULL;
    if (!up || up->tid == me()) return 0;
    for (unsigned depth = 0; up && depth < WINDOWS; ++depth) {
        if (up->ending) return 1;
        up = child_parent(up) ? binding(child_parent(up)) : NULL;
    }
    return 0;
}
static u32 create_binding(uintptr_t h, uintptr_t *create, uintptr_t *icon) {
    u32 size = 0;
    uintptr_t proc = wxe_class_info(h, &size, icon);
    if (!proc || !create || !ensure_queue())
        return 0;
    unsigned char *extra = size ? malloc(size) : NULL;
    if (size && !extra)
        return fail(8);
    if (size)
        __builtin_memset(extra, 0, size);
    enter();
    for (unsigned i = 0; create[3] && i < WINDOWS; ++i)
        if (bindings[i].carrying == create[3]) {
            bindings[i].carrying = 0;
            create[3] = bindings[i].h; // the parent the program named
            break;
        }
    Window64 *b = binding(0);
    u32 style = create[6];
    int late = style & 0x40000000 && parent_gone(create[3]);
    if (!b || late) {
        leave();
        if (extra)
            free(extra);
        return fail(late ? 1400 : 8);
    }
    if (!++next_serial)
        ++next_serial;
    u32 serial = next_serial;
    *b = (Window64){.h = h, .proc = proc, .instance = create[1], .parent = create[3],
                    .id = create[2], .style = style, // a menu for a top-level window
                    .child_of = style & 0x40000000 ? create[3] : 0,
                    .extended = (u32)create[9], .framed = style, .framed_ex = (u32)create[9], .tid = me(), .serial = serial,
                    .scroll = {{.max = 100}, {.max = 100}, {0}},
                    .size = size, .extra = extra};
    leave();
    // WS_EX_NOREDIRECTIONBITMAP: GDI output of a child never shows, only
    // composition content. Layer mode 4 takes the opacity of every pixel.
    if (style & 0x40000000 && create[9] & 0x200000) WxeChildLayer(h, 4, 0, 0);
    if (!(style & 0x40000000) && !create[2]) class_menu(h);
    return serial;
}

static uintptr_t call_bound(uintptr_t h, u32 serial, u32 m, uintptr_t w, uintptr_t l) {
    return dispatch_subclass(h, serial, m, w, l);
}

static void draw_controls(uintptr_t parent, u32 serial);

static int caption_hit(uintptr_t h, uintptr_t point) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 height = b ? b->caption : 0;
    leave();
    int r[4];
    if (!height || !GetWindowRect(h,r)) return 0;
    int x = (int16_t)point, y = (int16_t)(point>>16);
    return x >= r[0] && x < r[2] && (u32)y - r[1] < height;
}

// WS_MAXIMIZE changes with the call. The desktop follows and confirms it
// with a size message, earlier sizes on the way do not take it back.
static void zoom_now(uintptr_t h, int on) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    // Any window but a popup or child, a program may add its frame later.
    if (b && !child_parent(b) && !(b->style & 0xc0000000u)) {
        b->style = (b->style & ~0x01000000u) | (on ? 0x01000000u : 0);
        b->zoom_request = b->zoomed == on ? 0 : on ? 2 : 1;
    }
    leave();
}

// Remember the place of a root window before it becomes maximized.
static void keep_normal(uintptr_t h) {
    int r[4];
    if (IsZoomed(h) || !GetWindowRect(h, r)) return;
    enter();
    Window64 *b = binding(h);
    if (b && !child_parent(b)) __builtin_memcpy(b->popup_restore, r, sizeof r);
    leave();
}

// A caption button works when the pointer is released over it again.
static uintptr_t caption_button(uintptr_t h, int down, uintptr_t hit, uintptr_t point) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 pressed = b ? b->caption_button : 0;
    if (b) b->caption_button = down ? (u32)hit : 0;
    leave();
    if (down || !hit || pressed != hit) return 0;
    uintptr_t command = hit == 20 ? 0xf060 : hit == 8 ? 0xf020 : hit != 9 ? 0 : IsZoomed(h) ? 0xf120 : 0xf030;
    if (command) SendMessageW(h, 0x112, command, point);
    return 0;
}

int WIN(GetSystemMetrics, 4) GetSystemMetrics(int);
#include "window_style64.h"
static void client_frame(uintptr_t h, u32 serial, u32 style) {
    // Any root with a caption, also a popup or a fixed size. The proposed outer rectangle
    // becomes the entire client only when the class leaves it unchanged. The
    // result just tells how to redraw (WVR_*), WPF asks for all of it.
    if ((style & 0x40c00000u) != 0x00c00000u) return;
    struct { uintptr_t h, after; int x, y, width, height; u32 flags; } pos = {.h = h};
    struct { int r[3][4]; void *pos; } params = {.pos = &pos};
    if (!GetWindowRect(h, params.r[0])) return;
    int *r = params.r[0];
    pos.x = r[0];
    pos.y = r[1];
    pos.width = (u32)r[2] - r[0];
    pos.height = (u32)r[3] - r[1];
    __builtin_memcpy(params.r[1], r, sizeof params.r[0]);
    __builtin_memcpy(params.r[2], r, sizeof params.r[0]);
    call_bound(h, serial, 0x83, 1, (uintptr_t)&params);
    uint64_t inset = (u16)((u32)r[0] - pos.x) | (uint64_t)(u16)((u32)r[1] - pos.y) << 16 |
        (uint64_t)(u16)((u32)pos.x + pos.width - r[2]) << 32 |
        (uint64_t)(u16)((u32)pos.y + pos.height - r[3]) << 48;
    // On Windows the frame of a maximized window lies outside the work area.
    // A program with its own caption takes this border off all four sides,
    // which leaves the whole visible area as its client.
    uint64_t border = (u16)(GetSystemMetrics(33) + GetSystemMetrics(92));
    if (IsZoomed(h) && border && inset == border * 0x0001000100010001u)
        inset = (border + (u16)GetSystemMetrics(4)) << 16;
    // Since Windows 10 the sizing border is invisible. Many programs take the
    // caption away and keep that border. All of the window is theirs here.
    const u16 *edge = (const u16 *)&inset; // left, top, right, bottom
    // A maximized window may give up a part of its upper border as well.
    if (edge[0] == edge[2] && edge[0] <= border && edge[3] <= border &&
        (!edge[1] || (IsZoomed(h) && edge[1] < border))) inset = 0;
    if (WxeClientFrame(h, !inset, inset, style)) {
        enter();
        Window64 *b = binding(h);
        if (b && b->serial == serial) b->caption = (u16)(inset >> 16);
        leave();
    }
}

static void first_show(uintptr_t h, int created);
#include "ending.h"
// A child hears of its first size and place right after WM_CREATE.
static void child_started(uintptr_t h, u32 serial, const uintptr_t *create) {
    int r[4];
    if (!(create[6] & 0x40000000) || !GetClientRect(h, r)) return;
    const int *place = (const int *)(create + 4); // height, width, y, x
    u32 at = (u16)place[3] | (u32)(u16)place[2] << 16;
    call_bound(h, serial, 5, 0, (u16)r[2] | (u32)(u16)r[3] << 16);
    call_bound(h, serial, 3, 0, at);
}
// The native host removes all its widgets with the root. The classes of the
// process hear of it here: first WM_DESTROY for the whole tree, from the parent
// down, then WM_NCDESTROY on the way back up. A program frees the data of a
// window with the latter, and siblings may use it until then. The queue lock is
// not held during a callback, which can end any of the windows itself.
uintptr_t wxe_class_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l);
static uintptr_t ending_child(unsigned slot, uintptr_t parent, u32 *serial, u32 *stage, int *moved) {
    enter();
    const Window64 *b = &bindings[slot];
    const uintptr_t h = b->proc && b->tid == me() && b->child_of == parent && b->ending < ENDING_LAST ? b->h : 0;
    *serial = b->serial, *stage = b->ending, *moved = b->reparented;
    leave();
    return h;
}
static void end_children_elsewhere(uintptr_t h);
static void tell_children(uintptr_t parent) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        u32 serial, stage;
        int moved;
        const uintptr_t h = ending_child(i, parent, &serial, &stage, &moved);
        if (!h || stage >= ENDING_TOLD) continue;
        if (!WxeWindowOwner(h)) {
            ending_step(h, ENDING_TOLD);
            call_bound(h, serial, 2, 0, 0);
            tell_children(h);
        } else if (moved) {
            // A reparented class can still own a separate native host.
            DestroyWindow(h);
        }
    }
}
static void finish_window(uintptr_t h, u32 serial) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        u32 number, stage;
        int moved;
        const uintptr_t child = ending_child(i, h, &number, &stage, &moved);
        if (!child || WxeWindowOwner(child)) continue;
        if (stage < ENDING_TOLD) wxe_class_proc(child, 2, 0, 0); // it came while the others heard
        else finish_window(child, number);
        if (!number_reused(child, number)) wxe_gdi_destroy(child);
    }
    enter();
    Window64 *b = binding(h);
    const int ended = !b || b->serial != serial;
    leave();
    if (ended) return;
    end_fronts_of(h);
    ending_step(h, ENDING_LAST);
    call_bound(h, serial, 0x82, 0, 0);
    uintptr_t carrier = 0;
    enter();
    b = binding(h);
    if (b && b->serial == serial) {
        carrier = b->carrier;
        raw_destroy(h);
        discard(b->tid, h);
        release_children(h);
        release_binding(b);
    }
    leave();
    wxe_sync_hidden(0, 0);
    wxe_departed(h);
    if (carrier) WxeDestroyWindow(carrier);
}
#include "window_icon64.h"
uintptr_t wxe_class_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b ? b->serial : 0;
    leave();
    int creating = !serial && m == 1;
    uintptr_t icon = 0;
    if (creating) {
        serial = create_binding(h, (uintptr_t *)l, &icon);
        if (!serial)
            return UINTPTR_MAX;
    }
    int refused = creating && creation_refused(h, (const void *)l);
    if (!serial)
        return 0;
    int accepted = !creating || (!refused && call_bound(h, serial, 0x81, 0, l));
    if (accepted && creating) {
        client_frame(h, serial, ((const uintptr_t *)l)[6]);
        first_icon64(h, icon);
    }
    if (m == 2) ending_step(h, ENDING_TOLD);
    uintptr_t result = accepted ? call_bound(h, serial, m, w, l) : UINTPTR_MAX;
    if (m == 15)
        draw_controls(h, serial);
    int cancelled = creating && (u32)result == UINT32_MAX;
    if (creating && !cancelled) first_show(h, 1);
    if (creating && !cancelled) child_started(h, serial, (const uintptr_t *)l);
    if (cancelled || (m == 2 && !WxeWindowOwner(h))) {
        if (cancelled && accepted)
            call_bound(h, serial, 2, 0, 0);
        enter();
        b = binding(h);
        int ended = !b || b->serial != serial;
        leave();
        if (ended) return result; // by a DestroyWindow in WM_DESTROY
        tell_children(h);
        end_children_elsewhere(h); // parent_gone() refuses new ones since wxe_end_tree()
        finish_window(h, serial);
    }
    return result;
}
