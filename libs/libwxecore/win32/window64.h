// SPDX-License-Identifier: MIT
// Win64 class dispatch and window data live in the PE process. The kernel
// continues to route messages to the same entry point after subclassing.
#include "accprop.h"
typedef uintptr_t (*WindowProc64)(uintptr_t, u32, uintptr_t, uintptr_t);
extern uintptr_t wxe_class_info(uintptr_t, u32 *, uintptr_t *);
extern void wxe_bind_icon(uintptr_t, uintptr_t);
extern void *malloc(size_t);
extern void free(void *);
typedef struct {
    uintptr_t h, proc, instance, parent, id, user, child_of, font;
    u32 style, extended, tid, serial, size;
    int owner_button, drawing;
    unsigned char *extra;
    struct WindowProperty *properties;
    u32 touch_policy;
    Annotation *annotations;
} Window64;
static Window64 bindings[WINDOWS];
static u32 next_serial;

static Window64 *binding(uintptr_t h) {
    for (unsigned i = 0; i < WINDOWS; ++i)
        if (bindings[i].h == h)
            return &bindings[i];
    return NULL;
}
static void release_binding(Window64 *b) {
    free_properties(b->properties);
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

static uintptr_t window_data(uintptr_t h, int index, u32 bytes, int write, uintptr_t value) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (!b) {
        leave();
        return fail(1400);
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
        leave();
        return write ? fail(50) : style;
    }
    case -12: field = &b->id; break;
    case -8: field = &b->parent; break;
    case -6: field = &b->instance; break;
    case -4:
        if (b->proc && bytes == sizeof(uintptr_t))
            field = &b->proc;
        break;
    }
    if (!field || (index == -4 && write && !value)) {
        leave();
        return fail(field ? 87 : 1413);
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

#define WINDOW_ACCESSORS(S) \
    __declspec(dllexport) uintptr_t GetWindowLongPtr##S(uintptr_t h, int i) { \
        return window_data(h, i, 8, 0, 0); \
    } \
    __declspec(dllexport) uintptr_t SetWindowLongPtr##S(uintptr_t h, int i, uintptr_t v) { \
        return window_data(h, i, 8, 1, v); \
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
WINDOW_ACCESSORS(A)
WINDOW_ACCESSORS(W)
#undef WINDOW_ACCESSORS

int WIN(IsWindow, 4) IsWindow(uintptr_t h) {
    enter();
    int valid = h && raw_owner(h) != 0;
    leave();
    return valid;
}

// All threads currently inherit the process policy. WXE freezes that
// policy on first window creation and has no thread-specific overrides.
DISPATCH_IMPORT int IsProcessDPIAware(void);
DISPATCH_IMPORT u32 GetProcessId(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);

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

intptr_t WIN(GetThreadDpiAwarenessContext, 0) GetThreadDpiAwarenessContext(void) {
    return IsProcessDPIAware() ? -2 : -1;
}

int WIN(GetThreadDpiHostingBehavior, 0) GetThreadDpiHostingBehavior(void) {
    return 0; // DPI_HOSTING_BEHAVIOR_DEFAULT, no mixed-hosting support.
}

intptr_t WIN(GetWindowDpiAwarenessContext, 4) GetWindowDpiAwarenessContext(uintptr_t hwnd) {
    if (!IsWindow(hwnd)) {
        SetLastError(1400); // ERROR_INVALID_WINDOW_HANDLE
        return 0;
    }
    return GetThreadDpiAwarenessContext();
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

int WIN(AreDpiAwarenessContextsEqual, 8) AreDpiAwarenessContextsEqual(intptr_t a, intptr_t b) {
    return a == b && GetAwarenessFromDpiAwarenessContext(a) != -1;
}

// CREATE_PROC passes a stack-local CREATESTRUCT. Establish the binding
// before WM_NCCREATE so the app may set GWLP_USERDATA or subclass there.
static u32 create_binding(uintptr_t h, const uintptr_t *create) {
    u32 size = 0;
    uintptr_t icon = 0, proc = wxe_class_info(h, &size, &icon);
    if (!proc || !create || !ensure_queue())
        return 0;
    unsigned char *extra = size ? malloc(size) : NULL;
    if (size && !extra)
        return fail(8);
    if (size)
        __builtin_memset(extra, 0, size);
    enter();
    Window64 *b = binding(0);
    if (!b) {
        leave();
        if (extra)
            free(extra);
        return fail(8);
    }
    u32 style = create[6];
    if (!++next_serial)
        ++next_serial;
    u32 serial = next_serial;
    *b = (Window64){.h = h, .proc = proc, .instance = create[1], .parent = create[3],
                    .id = style & 0x40000000 ? create[2] : 0, .style = style,
                    .child_of = style & 0x40000000 ? create[3] : 0,
                    .extended = (u32)create[9], .tid = me(), .serial = serial,
                    .size = size, .extra = extra};
    leave();
    if (icon)
        wxe_bind_icon(h, icon);
    return serial;
}

static uintptr_t call_bound(uintptr_t h, u32 serial, u32 m, uintptr_t w, uintptr_t l) {
    enter();
    Window64 *b = binding(h);
    WindowProc64 proc = b && b->serial == serial ? (WindowProc64)b->proc : NULL;
    leave();
    return proc ? proc(h, m, w, l) : 0;
}

static void draw_buttons(uintptr_t parent, u32 serial);

uintptr_t wxe_class_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b ? b->serial : 0;
    leave();
    int creating = !serial && m == 1;
    if (creating) {
        serial = create_binding(h, (const uintptr_t *)l);
        if (!serial)
            return UINTPTR_MAX;
    }
    if (!serial)
        return 0;
    int accepted = !creating || call_bound(h, serial, 0x81, 0, l);
    uintptr_t result = accepted ? call_bound(h, serial, m, w, l) : UINTPTR_MAX;
    if (m == 15)
        draw_buttons(h, serial);
    int cancelled = creating && (u32)result == UINT32_MAX;
    if (cancelled || (m == 2 && !WxeWindowOwner(h))) {
        if (cancelled && accepted)
            call_bound(h, serial, 2, 0, 0);
        // The native host removes all its widgets with the root. Deliver
        // destruction to registered children before the parent's NCDESTROY.
        // Do not hold the queue lock across application callbacks.
        for (unsigned i = 0; i < WINDOWS; ++i) {
            enter();
            Window64 *child = &bindings[i];
            uintptr_t hwnd = child->proc && child->tid == me() && child->child_of == h
                             ? child->h : 0;
            leave();
            if (hwnd && !WxeWindowOwner(hwnd)) {
                wxe_class_proc(hwnd, 2, 0, 0);
                wxe_gdi_destroy(hwnd);
            }
        }
        call_bound(h, serial, 0x82, 0, 0);
        enter();
        b = binding(h);
        if (b && b->serial == serial) {
            raw_destroy(h);
            release_children(h);
            release_binding(b);
        }
        leave();
    }
    return result;
}
