// SPDX-License-Identifier: MIT
// Which of several children at a point has the pointer: the one that the
// desktop draws in front there, see sibling_order.h. Included by messages.c
// for both widths, after the table of windows.
#pragma once

// The desktop draws a child in front of all its siblings or behind them now.
void wxe_child_layer(uintptr_t h, int front) {
    enter();
#ifdef _M_X64
    Window64 *b = h ? binding(h) : NULL;
#else
    Owner *b = h ? find_window((u32)h) : NULL;
#endif
    if (b) b->drawn = front ? ++highest_layer : --lowest_layer;
    leave();
}

#ifdef _M_X64
DISPATCH_IMPORT int GetClassNameW(uintptr_t, u16 *, int);
#else
int __stdcall GetClassNameW(u32, u16 *, int);
#endif
static int same_class(const u16 *name, const char *lower) {
    for (;; ++name, ++lower) {
        u16 c = *name >= 'A' && *name <= 'Z' ? *name + 32 : *name;
        if (c != (unsigned char)*lower) return 0;
        if (!c) return 1;
    }
}
// Controls answer WM_NCHITTEST with HTTRANSPARENT where they show nothing to
// click: a label without SS_NOTIFY, a group box, and a tab control below its
// tabs. Another window there gets the pointer. Call without the queue lock.
static int passes_pointer(uintptr_t h, const int *point, const int *bounds) {
    enum { SS_NOTIFY = 0x100, BS_TYPE = 15, BS_GROUP = 7, TCS_BOTTOM = 2, TCS_VERTICAL = 0x80, TCM_GETITEMRECT = 0x130a };
    u16 name[32];
    if (!GetClassNameW(h, name, 32)) return 0;
    const u32 style = (u32)GetWindowLongW(h, -16);
    if (same_class(name, "static")) return !(style & SS_NOTIFY);
    if (same_class(name, "button")) return (style & BS_TYPE) == BS_GROUP;
    if (!same_class(name, "systabcontrol32") || style & (TCS_BOTTOM | TCS_VERTICAL)) return 0;
    int tab[4] = {0};
    return SendMessageW(h, TCM_GETITEMRECT, 0, (uintptr_t)tab) && point[1] >= bounds[1] + tab[3];
}
