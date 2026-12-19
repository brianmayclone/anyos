// SPDX-License-Identifier: MIT
// anyUI owns the widgets. The PE process keeps pointer-sized control IDs
// and accessibility properties for the lifetime of the corresponding HWND.
#include "link_notify.h"
#include "button.h"
DISPATCH_IMPORT int WxeControlPixels(uintptr_t, u32, u32, const u32 *);
DISPATCH_IMPORT int InvalidateRect(uintptr_t, const void *, int);
DISPATCH_IMPORT int GetClientRect(uintptr_t, void *);
uintptr_t CreateCompatibleDC(uintptr_t);
uintptr_t CreateCompatibleBitmap(uintptr_t, int, int);
uintptr_t SelectObject(uintptr_t, uintptr_t);
int DeleteDC(uintptr_t);
int DeleteObject(uintptr_t);
u32 *wxe_dc_pixels(uintptr_t, int *, int *, int *);

// Keep drawing in the requesting PE. Only a completed button bitmap crosses
// the native control boundary. The owner may destroy or replace controls.
static void draw_buttons(uintptr_t parent, u32 serial) {
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Window64 *b = bindings + i;
        if (!b->owner_button || b->drawing || b->parent != parent || b->tid != me()) {
            leave();
            continue;
        }
        DrawItem item = {.type = 4, .id = (u32)b->id, .action = 1, .hwnd = b->h};
        u32 generation = b->serial;
        b->drawing = 1;
        leave();

        if (GetClientRect(item.hwnd, item.rect)) {
            u32 w = item.rect[2], h = item.rect[3];
            if (w && h && w <= 4096 && h <= 4096 && w * h <= 1024 * 1024)
                item.dc = CreateCompatibleDC(0);
            uintptr_t bitmap = item.dc ? CreateCompatibleBitmap(item.dc, w, h) : 0;
            uintptr_t old = bitmap ? SelectObject(item.dc, bitmap) : 0;
            if (old) {
                u32 state = SendMessageW(item.hwnd, 0xf2, 0, 0);
                if (state & 4) item.state |= 1;
                if (state & 8) item.state |= 16;
                if (!IsWindowEnabled(item.hwnd)) item.state |= 4;
                int handled = call_bound(parent, serial, 0x2b, item.id, (uintptr_t)&item) != 0;
                enter();
                int alive = b->serial == generation;
                leave();
                int width, height, pitch;
                u32 *pixels = wxe_dc_pixels(item.dc, &width, &height, &pitch);
                if (alive && handled && pixels && (u32)width == w && (u32)height == h && pitch == width)
                    WxeControlPixels(item.hwnd, w, h, pixels);
                SelectObject(item.dc, old);
            }
            if (item.dc) DeleteDC(item.dc);
            if (bitmap) DeleteObject(bitmap);
        }
        enter();
        if (b->serial == generation)
            b->drawing = 0;
        leave();
    }
}


DISPATCH_IMPORT int WxeRaiseWindow(uintptr_t);
int WIN(BringWindowToTop, 4) BringWindowToTop(uintptr_t h) {
    if (!h || GetWindowThreadProcessId(h, NULL) != me() || !WxeRaiseWindow(h))
        return fail(1400);
    return 1;
}
int WIN(SetForegroundWindow, 4) SetForegroundWindow(uintptr_t h) {
    if (!h || WxeWindowOwner(h) != me())
        return fail(1400);
    return BringWindowToTop(h);
}

// Called with the queue lock held. Native controls have no PE window proc.
static u32 raw_owner(uintptr_t h) {
    Window64 *b = h ? binding(h) : NULL;
    return b && !b->proc ? b->tid : WxeWindowOwner(h);
}

static void release_children(uintptr_t h) {
    // The host currently supports one level of controls inside a rebar.
    // A native root or rebar can destroy the whole subtree in one call.
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < WINDOWS; ++i) {
            Window64 *b = &bindings[i];
            if (!b->h || b->proc || b->tid != me())
                continue;
            Window64 *parent = binding(b->parent);
            int grandchild = parent && !parent->proc && parent->parent == h;
            if (pass ? b->h != h && b->parent != h : !grandchild)
                continue;
            discard(b->tid, b->h);
            raw_destroy(b->h);
            release_binding(b);
        }
    }
}

static uintptr_t remember_control(uintptr_t h, uintptr_t parent, uintptr_t id,
                                  uintptr_t module, u32 style, u32 extended, int owner_button) {
    if (!h || !(style & 0x40000000))
        return h;
    enter();
    // Registered classes were already bound before WM_NCCREATE.
    if (binding(h)) {
        leave();
        return h;
    }
    Window64 *b = binding(0);
    if (b) {
        if (!++next_serial)
            ++next_serial;
        *b = (Window64){.h = h, .parent = parent, .id = id, .instance = module,
                        .style = style, .extended = extended, .tid = me(), .serial = next_serial,
                        .owner_button = owner_button};
    }
    leave();
    if (b) {
        if (owner_button)
            InvalidateRect(parent, NULL, 0);
        return h;
    }
    WxeDestroyWindow(h);
    return fail(8);
}

#define CREATE_CONTROL(S) \
    DISPATCH_IMPORT uintptr_t WxeCreateWindowEx##S(u32, uintptr_t, const void *, u32, int, int, \
                                                   int, int, uintptr_t, uintptr_t, uintptr_t, void *); \
    __declspec(dllexport) uintptr_t CreateWindowEx##S(u32 ex, uintptr_t cls, const void *title, \
            u32 style, int x, int y, int w, int height, uintptr_t parent, uintptr_t id, \
            uintptr_t module, void *parameter) { \
        uintptr_t h = WxeCreateWindowEx##S(ex, cls, title, style, x, y, w, height, parent, \
                                           id, module, parameter); \
        return remember_control(h, parent, id, module, style, ex, \
            h && (style & 0x4000000f) == 0x4000000b && is_button(cls, #S[0] == 'W')); \
    }
CREATE_CONTROL(A)
CREATE_CONTROL(W)
#undef CREATE_CONTROL

DISPATCH_IMPORT uintptr_t WxeSendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT uintptr_t WxeSendMessageA(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT int WxeControlFont(uintptr_t, int);
int wxe_font_height(uintptr_t);

typedef Window64 SendBinding;
static SendBinding *send_binding(uintptr_t h) { return binding(h); }
#include "sent.h"

// HFONT is local to the PE. Keep its full value for WM_GETFONT and send
// only its resolved logical height to the native host. Registered window
// procedures and the edit-stream callback retain their usual dispatch.
static uintptr_t control_message(uintptr_t h, u32 m, uintptr_t w, uintptr_t l, int wide) {
    if (h) {
        enter();
        Window64 *b = binding(h);
        if (b && b->tid != me()) {
            u32 serial = b->serial;
            leave();
            return send_to_owner((WinMessage){.h = h, .msg = m, .w = w, .l = l}, wide, serial);
        }
        if (b && __atomic_load_n(&hook_count, __ATOMIC_ACQUIRE)) {
            u32 serial = b->serial;
            leave();
            struct { uintptr_t l, w; u32 msg; uintptr_t hwnd; } cwp = {l, w, m, h};
            run_hook(CALL_HOOK, 0, 1, (uintptr_t)&cwp);
            enter();
            b = binding(h);
            if (!b || b->serial != serial) {
                leave();
                return 0;
            }
        }
        if (b && !b->proc && (m == 0x30 || m == 0x31)) {
            uintptr_t font = b->font;
            u32 serial = b->serial;
            leave();
            if (m == 0x31)
                return font;
            int height = wxe_font_height(w);
            if (height && WxeControlFont(h, height)) {
                enter();
                if (b->serial == serial)
                    b->font = w;
                leave();
            }
            return 0;
        }
        leave();
    }
    return wide ? WxeSendMessageW(h, m, w, l) : WxeSendMessageA(h, m, w, l);
}
uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return control_message(h, m, w, l, 1);
}
uintptr_t WIN(SendMessageA, 16) SendMessageA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return control_message(h, m, w, l, 0);
}

DISPATCH_IMPORT int WxeSetWindowPos(uintptr_t, uintptr_t, int, int, int, int, u32);
typedef struct {
    uintptr_t hwnd, after;
    int x, y, w, h;
    u32 flags;
} WindowPos64;
_Static_assert(sizeof(WindowPos64) == 40, "WINDOWPOS ABI");

static u32 child_serial(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    u32 serial = b && b->child_of && b->proc && b->tid == me() ? b->serial : 0;
    leave();
    return serial;
}

// DefWindowProc derives WM_SIZE and WM_MOVE from WM_WINDOWPOSCHANGED.
// A subclass consuming the latter must be able to suppress both.
static void child_placed(uintptr_t h, uintptr_t data) {
    u32 serial = child_serial(h);
    if (!serial || !data) return;
    WindowPos64 p = *(const WindowPos64 *)data;
    if (p.hwnd != h) return;
    if (!(p.flags & 1))
        call_bound(h, serial, 5, 0, (u16)p.w | (u32)(u16)p.h << 16);
    if (!(p.flags & 2))
        call_bound(h, serial, 3, 0, (u16)p.x | (u32)(u16)p.y << 16);
}
int WIN(SetWindowPos, 28) SetWindowPos(uintptr_t h, uintptr_t after, int x, int y, int w, int height, u32 flags) {
    u32 serial = child_serial(h);
    WindowPos64 p = {h, after, x, y, w, height, flags};
    if (serial && !(flags & 0x400)) { // SWP_NOSENDCHANGING
        call_bound(h, serial, 0x46, 0, (uintptr_t)&p);
        if (child_serial(h) != serial) return fail(1400);
        p.hwnd = h;
    }
    int result = WxeSetWindowPos(h, p.after, p.x, p.y, p.w, p.h, p.flags);
    if (result && serial)
        call_bound(h, serial, 0x47, 0, (uintptr_t)&p);
    return result;
}
int WIN(MoveWindow, 24) MoveWindow(uintptr_t h, int x, int y, int w, int height, int repaint) {
    return SetWindowPos(h, 0, x, y, w, height, repaint ? 0x14 : 0x1c);
}

// A batch is owned by its creating UI thread. Resolve stored HWNDs again
// at commit so handle reuse cannot apply a stale placement to a new child.
typedef struct {
    uintptr_t hwnd, after;
    int x, y, w, h;
    u32 flags, serial;
} Placement;
typedef struct {
    uintptr_t handle, parent;
    u32 tid, count;
    Placement items[WINDOWS];
} PositionBatch;
static PositionBatch *positions[32];
static u32 position_generation;
static PositionBatch *position_batch(uintptr_t handle, u32 tid) {
    PositionBatch *b = positions[handle % 32];
    return b && b->handle == handle && b->tid == tid ? b : NULL;
}
static void release_positions(u32 tid) {
    for (unsigned i = 0; i < 32; ++i) {
        if (positions[i] && positions[i]->tid == tid) {
            free(positions[i]);
            positions[i] = NULL;
        }
    }
}
uintptr_t WIN(BeginDeferWindowPos, 4) BeginDeferWindowPos(int count) {
    if (count < 0 || count > WINDOWS)
        return fail(87);
    if (!ensure_queue())
        return fail(8);
    PositionBatch *b = malloc(sizeof *b);
    if (!b)
        return fail(8);
    u32 tid = me();
    enter();
    for (unsigned i = 0; i < 32; ++i) {
        if (!positions[i]) {
            uintptr_t h = 0x6e000000u | ((++position_generation & 0x7ffffu) << 5) | i;
            b->handle = h;
            b->tid = tid;
            b->count = 0;
            positions[i] = b;
            leave();
            return h;
        }
    }
    leave();
    free(b);
    return fail(8);
}
uintptr_t WIN(DeferWindowPos, 32)
    DeferWindowPos(uintptr_t handle, uintptr_t hwnd, uintptr_t after, int x, int y, int w, int h, u32 flags) {
    u32 tid = me();
    enter();
    PositionBatch *b = position_batch(handle, tid);
    if (!b) {
        leave();
        return fail(6);
    }
    Window64 *window = hwnd ? binding(hwnd) : NULL;
    if (!window || window->tid != tid || (b->count && window->parent != b->parent) || b->count == WINDOWS) {
        positions[handle % 32] = NULL;
        leave();
        free(b);
        return fail(1400);
    }
    b->parent = window->parent;
    b->items[b->count++] = (Placement){hwnd, after, x, y, w, h, flags, window->serial};
    leave();
    return handle;
}
int WIN(EndDeferWindowPos, 4) EndDeferWindowPos(uintptr_t handle) {
    u32 tid = me();
    enter();
    PositionBatch *b = position_batch(handle, tid);
    if (!b) {
        leave();
        return fail(6);
    }
    positions[handle % 32] = NULL;
    leave();
    int ok = 1;
    for (u32 i = 0; ok && i < b->count; ++i) {
        Placement *p = b->items + i;
        enter();
        Window64 *window = binding(p->hwnd);
        int valid = window && window->serial == p->serial && window->tid == tid;
        leave();
        ok = valid ? SetWindowPos(p->hwnd, p->after, p->x, p->y, p->w, p->h, p->flags) : fail(1400);
    }
    free(b);
    return ok;
}

// Win64 WINDOWPLACEMENT contains only 32-bit coordinates and flags.
// The current desktop has one work area and no independent icon positions.
typedef struct {
    u32 length, flags, show;
    int min_x, min_y, max_x, max_y;
    int left, top, right, bottom;
} Placement64;
_Static_assert(sizeof(Placement64) == 44, "WINDOWPLACEMENT");
DISPATCH_IMPORT int GetWindowRect(uintptr_t, void *);
DISPATCH_IMPORT int IsWindowVisible(uintptr_t);
// anyOS composites native host windows. There is no DWM redirection
// surface, timing queue, or independent DWM cloaking state in WXE.
u32 WIN(DwmIsCompositionEnabled, 4) DwmIsCompositionEnabled(int *enabled) {
    if (!enabled) return 0x80070057;
    *enabled = 0;
    return 0;
}
u32 WIN(DwmFlush, 0) DwmFlush(void) {
    return 0x80263001; // DWM_E_COMPOSITIONDISABLED
}
u32 WIN(DwmGetWindowAttribute, 16) DwmGetWindowAttribute(uintptr_t h, u32 id, void *out, u32 size) {
    enum { EXTENDED_FRAME_BOUNDS = 9, CLOAKED = 14 };
    if (!out || (id != EXTENDED_FRAME_BOUNDS && id != CLOAKED) ||
        size != (id == CLOAKED ? 4 : 16))
        return 0x80070057;
    int rect[4];
    if (!h || !GetWindowRect(h, rect)) return 0x80070578;
    if (id == CLOAKED)
        *(u32 *)out = 0;
    else
        for (u32 i = 0; i < 4; ++i) ((int *)out)[i] = rect[i];
    return 0;
}

int WIN(GetWindowPlacement, 8) GetWindowPlacement(uintptr_t h, Placement64 *placement) {
    if (!placement || placement->length != sizeof(*placement))
        return fail(87);
    int r[4];
    if (!GetWindowRect(h, r))
        return fail(1400);
    *placement = (Placement64){sizeof(*placement), 0, IsWindowVisible(h) ? 1 : 0,
                               -1, -1, -1, -1, r[0], r[1], r[2], r[3]};
    return 1;
}
int WIN(SetWindowPlacement, 8) SetWindowPlacement(uintptr_t h, const Placement64 *p) {
    if (!p || p->length != sizeof(*p))
        return fail(87);
    int64_t width = (int64_t)p->right - p->left, height = (int64_t)p->bottom - p->top;
    if (width <= 0 || height <= 0 || width > INT32_MAX || height > INT32_MAX)
        return fail(87);
    // Do not silently convert minimized, maximized or asynchronous placement
    // into an ordinary resize. All supported modes use the native host.
    if (p->flags || (p->show != 0 && p->show != 1 && p->show != 4 && p->show != 5 &&
                     p->show != 8 && p->show != 9 && p->show != 10))
        return fail(50);
    u32 flags = 4 | (p->show ? 0x40 : 0x80);
    if (!p->show || p->show == 4 || p->show == 8)
        flags |= 0x10;
    return SetWindowPos(h, 0, p->left, p->top, (int)width, (int)height, flags);
}
