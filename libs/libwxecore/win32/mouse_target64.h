// SPDX-License-Identifier: MIT
// The window at a point, for 64-bit programs. mouse_target32.h does it for 32 bits.
#pragma once
// Managed child windows are composited onto the host canvas. Snapshot
// their handles before consulting native geometry outside the queue lock.
enum { SKIP_TRANSPARENT = 0x100 }; // beside the CWP_ flags: what WM_NCHITTEST would let through
static uintptr_t hit_window(uintptr_t parent, const u32 pos[2], u32 flags, u32 tid) {
    int bounds[4];
    uintptr_t handles[WINDOWS];
    int layers[WINDOWS]; // children in the order of drawing, others by age
    unsigned char ranks[WINDOWS];
    unsigned n = 0;
    uintptr_t active = parent ? 0 : GetForegroundWindow();
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = bindings + i;
        if (b->h && (!tid || b->tid == tid) && child_parent(b) == parent &&
            !((flags & 4) && (b->extended & 0x20))) {
            handles[n] = b->h;
            // Topmost windows come first, then the active one below its popups.
            ranks[n] = parent ? 0 : b->extended & 8 ? 2 : active && (b->h == active || b->parent == active);
            layers[n++] = parent ? b->drawn : (int)b->serial;
        }
    }
    leave();
    if (!n) return parent;
    uintptr_t hit = parent;
    int front = INT32_MIN;
    u32 highest = 0;
    for (unsigned i = 0; i < n; ++i) {
        uintptr_t h = handles[i];
        if (ranks[i] < highest || (ranks[i] == highest && layers[i] <= front) || !GetWindowRect(h, bounds) ||
            (int)pos[0] < bounds[0] || (int)pos[1] < bounds[1] ||
            (int)pos[0] >= bounds[2] || (int)pos[1] >= bounds[3] ||
            ((flags & 1) && !IsWindowVisible(h)) || ((flags & 2) && !IsWindowEnabled(h)) ||
            ((flags & SKIP_TRANSPARENT) && parent && GetWindowThreadProcessId(h, NULL) == GetCurrentThreadId() &&
             passes_pointer(h, (const int *)pos, bounds)))
            continue;
        hit = h;
        highest = ranks[i];
        front = layers[i];
    }
    return hit;
}

static uintptr_t child_at(uintptr_t parent, uint64_t point, u32 flags) {
    u32 pos[2] = {(u32)point, (u32)(point >> 32)};
    int bounds[4];
    if (!parent || !GetClientRect(parent, bounds) ||
        (int)pos[0] < bounds[0] || (int)pos[1] < bounds[1] ||
        (int)pos[0] >= bounds[2] || (int)pos[1] >= bounds[3]) return 0;
    MapWindowPoints(parent, 0, pos, 1);
    return hit_window(parent, pos, flags, me());
}
uintptr_t WIN(ChildWindowFromPointEx, 16) ChildWindowFromPointEx(uintptr_t parent, uint64_t point, u32 flags) {
    return child_at(parent, point, flags & 7);
}

// The compositor owns other applications. Search the managed window
// tree only, keeping the point in screen coordinates through each level.
uintptr_t WIN(WindowFromPoint, 8) WindowFromPoint(uint64_t point) {
    const u32 pos[2] = {(u32)point, (u32)(point >> 32)};
    uintptr_t h = 0;
    for (unsigned depth = 0; depth < WINDOWS; ++depth) {
        uintptr_t next = hit_window(h, pos, 7 | SKIP_TRANSPARENT, 0);
        if (next == h) return h;
        h = next;
    }
    return 0;
}

uintptr_t WIN(ChildWindowFromPoint, 12) ChildWindowFromPoint(uintptr_t h, uint64_t point) {
    return ChildWindowFromPointEx(h, point, 0);
}

// The wheel turns what lies under the pointer, as in Windows since version 10.
// Controls of the desktop take it themselves and have no procedure here.
static uintptr_t wheel_window(uintptr_t root, u32 at) {
    const u32 pos[2] = {(u32)(int16_t)at, (u32)(int16_t)(at >> 16)};
    uintptr_t target = root;
    for (unsigned depth = 0; depth < WINDOWS; ++depth) {
        uintptr_t child = hit_window(target, pos, 7 | SKIP_TRANSPARENT, me());
        if (child == target) break;
        enter();
        Window64 *b = binding(child);
        int answers = b && b->proc;
        leave();
        if (!answers) break;
        target = child;
    }
    return target;
}
