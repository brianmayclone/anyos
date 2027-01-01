// SPDX-License-Identifier: MIT
// Input for children that live in a hidden carrier and are shown in a window
// of the same program, see carrier32.h and window64.h. The desktop reports
// their input through the carrier, which the program never hears of.
// Included by messages.c.
#pragma once

// The child that this carrier shows elsewhere, and the window it is in.
static uintptr_t carried_child(uintptr_t carrier, uintptr_t *container) {
    uintptr_t child = 0;
    enter();
    for (unsigned i = 0; carrier && i < WINDOWS && !child; ++i) {
#ifdef _M_X64
        const Window64 *b = bindings + i;
        if (!b->h || b->carrier != carrier || !carried_elsewhere(b)) continue;
        *container = b->child_of;
#else
        const Owner *b = owners + i;
        if (!b->h || b->carrier != carrier || !b->moved) continue;
        *container = b->info.parent;
#endif
        child = b->h;
    }
    leave();
    return child;
}
// Does the window handle keys itself, as the child or inside it?
static int takes_keys(uintptr_t h, uintptr_t child) {
    enter();
#ifdef _M_X64
    const Window64 *b = h ? binding(h) : NULL;
    int able = b && (b->proc || b->front);
    for (unsigned depth = 0; b && b->h != child && depth < WINDOWS; ++depth) {
        const uintptr_t up = child_parent(b);
        b = up ? binding(up) : NULL;
    }
#else
    const Owner *b = h ? find_window((u32)h) : NULL;
    int able = b && b->info.proc;
    for (unsigned depth = 0; b && b->h != child && depth < WINDOWS; ++depth)
        b = b->info.style & 0x40000000u ? find_window(b->info.parent) : NULL;
#endif
    able = able && b && b->h == child;
    leave();
    return able;
}
// 1 if the event is for the carrier only and the program does not get it.
static int carrier_event(uint64_t *event) {
    const u32 message = (u32)event[1];
    const int mouse = message >= 0x200 && message <= 0x20e, key = message >= 0x100 && message <= 0x109;
    if (!mouse && !key && message != 6) return 0;
    uintptr_t container = 0, child = carried_child((uintptr_t)event[0], &container);
    if (!child) return 0;
    if (message == 6) return 1; // WM_ACTIVATE, the container has its own
    // The carrier covers the client area of the container from its corner on,
    // so the position is right there. The usual search finds the window.
    if (mouse) {
        event[0] = container;
        return 0;
    }
    const uintptr_t focus = GetFocus();
    event[0] = takes_keys(focus, child) ? focus : child;
    return 0;
}
