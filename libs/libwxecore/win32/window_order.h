// SPDX-License-Identifier: MIT
// The order of top-level windows on the desktop, from front to back. EnumWindows
// promises it. Chromium, for example, stops a window that it finds behind others.
// Included by messages.c for both widths.
#pragma once
typedef struct {
    uintptr_t h, owner;
    u32 serial, slot;
    int rank;
} OrderedWindow;

static int order_owned(const OrderedWindow *all, unsigned count, uintptr_t h, uintptr_t by) {
    for (unsigned depth = 0; h && depth < count; ++depth) {
        unsigned i = 0;
        while (i < count && all[i].h != h) ++i;
        if (i == count) return 0;
        h = all[i].owner;
        if (h == by) return 1;
    }
    return 0;
}
static void order_move(OrderedWindow *all, unsigned from, unsigned to) {
    OrderedWindow moved = all[from];
    for (; from > to; --from) all[from] = all[from - 1];
    all[to] = moved;
}
// Call without the queue lock. A window that disappears meanwhile only ends
// the walk early.
static void order_windows(OrderedWindow *all, unsigned count) {
    uintptr_t next = 0;
    unsigned sorted = 0;
    for (unsigned i = 0; i < count && !next; ++i) next = GetWindow(all[i].h, 0); // GW_HWNDFIRST
    for (unsigned steps = 0; next && steps < WINDOWS; ++steps, next = GetWindow(next, 2)) // GW_HWNDNEXT
        for (unsigned i = sorted; i < count; ++i)
            if (all[i].h == next) {
                order_move(all, i, sorted++);
                break;
            }
    // The desktop raises a window that the user selects, together with the
    // windows it owns. Topmost ones stay in front of all others.
    uintptr_t front = GetForegroundWindow();
    for (unsigned i = 0; i < count; ++i) {
        int group = all[i].h == front ? 1 : front && order_owned(all, count, all[i].h, front) ? 0 : 2;
        all[i].rank = group + (GetWindowLongW(all[i].h, -20) & 8 ? 0 : 3); // GWL_EXSTYLE, WS_EX_TOPMOST
    }
    for (unsigned i = 1; i < count; ++i) {
        unsigned to = i;
        while (to && all[to - 1].rank > all[i].rank) --to;
        order_move(all, i, to);
    }
}
