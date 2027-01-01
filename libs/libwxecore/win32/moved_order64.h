// SPDX-License-Identifier: MIT
// The place among its siblings of a child that lives in a carrier and is
// shown in another window, see window64.h. The host of that window does not
// know the child, so its place is kept here. Included by controls64.h.
#pragma once
DISPATCH_IMPORT uintptr_t WxeRelatedWindow(uintptr_t, u32);

// Called with the queue lock held.
static int carried_elsewhere(const Window64 *b) {
    return b->carrier && b->child_of && b->child_of < 0x7ffe0000;
}

// What SetWindowPos asks of the native host. A carried child keeps the place
// for itself, and behind such a child means behind the native one before it.
static void native_place(uintptr_t h, uintptr_t *after, u32 *flags) {
    if (*flags & 4) return; // SWP_NOZORDER
    enter();
    Window64 *b = h ? binding(h) : NULL;
    if (b && carried_elsewhere(b)) {
        b->behind = *after >= UINTPTR_MAX - 1 ? 0 : *after; // HWND_TOPMOST, HWND_NOTOPMOST
        b->drawn = ++highest_layer;
        *after = 0;
        *flags |= 4;
    } else {
        for (unsigned depth = 0; *after > 1 && depth < WINDOWS; ++depth) {
            const Window64 *before = binding(*after);
            if (!before || !carried_elsewhere(before)) break;
            *after = before->behind;
        }
    }
    leave();
}

// All children of a window from the top down, 0 if none of them is carried.
static unsigned ordered_children(uintptr_t parent, uintptr_t *list) {
    uintptr_t carried[WINDOWS], behind[WINDOWS];
    int layer[WINDOWS];
    unsigned found = 0, n = 0;
    enter();
    for (unsigned i = 0; parent && i < WINDOWS; ++i) {
        const Window64 *b = bindings + i;
        if (!b->h || b->child_of != parent || !carried_elsewhere(b)) continue;
        unsigned at = found++; // in the order in which they got their places
        for (; at && layer[at - 1] > b->drawn; --at)
            carried[at] = carried[at - 1], behind[at] = behind[at - 1], layer[at] = layer[at - 1];
        carried[at] = b->h, behind[at] = b->behind, layer[at] = b->drawn;
    }
    leave();
    if (!found) return 0;
    for (uintptr_t h = WxeRelatedWindow(parent, 5); h && n + found < WINDOWS; h = WxeRelatedWindow(h, 2))
        list[n++] = h;
    for (unsigned i = 0; i < found; ++i) {
        unsigned at = behind[i] ? n : 0;
        for (unsigned k = 0; behind[i] > 1 && k < n; ++k)
            if (list[k] == behind[i]) at = k + 1;
        for (unsigned k = n++; k > at; --k) list[k] = list[k - 1];
        list[at] = carried[i];
    }
    return n;
}
// GetWindow for such siblings. 0 if the native host has the answer.
static int carried_relation(uintptr_t h, u32 relation, uintptr_t *result) {
    if (relation > 3 && relation != 5) return 0;
    enter();
    const Window64 *b = h ? binding(h) : NULL;
    const uintptr_t parent = !b ? 0 : relation == 5 ? h : child_parent(b);
    leave();
    uintptr_t list[WINDOWS];
    const unsigned n = ordered_children(parent, list);
    if (!n) return 0;
    unsigned at = 0;
    while (at < n && list[at] != h) ++at;
    *result = relation == 0 || relation == 5 ? list[0]
            : relation == 1 ? list[n - 1]
            : relation == 2 ? (at + 1 < n ? list[at + 1] : 0)
                            : (at && at < n ? list[at - 1] : 0);
    return 1;
}
