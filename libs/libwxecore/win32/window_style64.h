// SPDX-License-Identifier: MIT
// Style changes after the creation of a window. The new bits count at once,
// the frame follows with SetWindowPos(SWP_FRAMECHANGED) or the next show.
#pragma once
DISPATCH_IMPORT int WxeWindowStyle(uintptr_t, uint64_t);

// A window that is no longer layered forgets its opacity and its color key.
static void forget_layer(uintptr_t h) {
    WxeChildLayer(h, 2, 0, 255);
    wxe_repaint_layer(h);
}

// Only the owning thread gets here, without the queue lock.
static uintptr_t change_style(uintptr_t h, u32 serial, int index, u32 old, u32 value) {
    struct { u32 before, after; } styles = {old, value};
    call_bound(h, serial, 0x7c, (uintptr_t)(intptr_t)index, (uintptr_t)&styles); // WM_STYLECHANGING
    enter();
    Window64 *b = binding(h);
    if (!b || b->serial != serial) {
        leave();
        return fail(1400);
    }
    if (index == -16) // ShowWindow owns the visible bit
        b->style = (styles.after & ~0x10000000u) | (b->style & 0x10000000u);
    else
        b->extended = styles.after;
    int plain = b->layer_flags && !(b->extended & 0x80000); // WS_EX_LAYERED
    if (plain) b->layer_flags = 0;
    leave();
    if (plain) forget_layer(h);
    styles.before = old;
    call_bound(h, serial, 0x7d, (uintptr_t)(intptr_t)index, (uintptr_t)&styles); // WM_STYLECHANGED
    SetLastError(0);
    return old;
}

// Give the desktop the style that the frame is made for.
static void apply_style(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    int due = b && !child_parent(b) && b->tid == me() &&
        (b->framed != b->style || b->framed_ex != b->extended);
    u32 style = due ? b->style : 0, ex = due ? b->extended : 0;
    if (due) b->framed = style, b->framed_ex = ex;
    leave();
    if (due) WxeWindowStyle(h, (uint64_t)ex << 32 | style);
}
