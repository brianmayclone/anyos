// SPDX-License-Identifier: MIT
// anyUI owns the widgets. The PE process keeps pointer-sized control IDs
// and accessibility properties for the lifetime of the corresponding HWND.
#include "link_notify.h"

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
                                  uintptr_t module, u32 style, u32 extended) {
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
                        .style = style, .extended = extended, .tid = me(), .serial = next_serial};
    }
    leave();
    if (b)
        return h;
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
        return remember_control(h, parent, id, module, style, ex); \
    }
CREATE_CONTROL(A)
CREATE_CONTROL(W)
#undef CREATE_CONTROL
