// SPDX-License-Identifier: MIT
// Order of overlapping child windows. The desktop draws the window created
// last in front, as it looks in Windows when all siblings draw over each other.
// A window with WS_CLIPSIBLINGS leaves out what the ones above it cover, and a
// new child is the lowest. This private bit of a position tells the desktop.
#pragma once
enum { SWP_ABOVE_SIBLINGS = 0x20000000, SWP_BEHIND_SIBLINGS = 0x40000000 };
// WS_CHILD | WS_CLIPSIBLINGS in a window of a native host
static inline int wxe_starts_behind(uintptr_t h, uint32_t style) {
    return h >= 0x40000000 && h < 0x7ffe0000 && (style & 0x44000000u) == 0x44000000u;
}
// The bits of a request by the program: HWND_TOP or HWND_BOTTOM without SWP_NOZORDER
static inline uint32_t wxe_child_layout(uintptr_t h, uintptr_t after, uint32_t flags) {
    flags &= 0x1fffffffu;
    if (h < 0x40000000 || h >= 0x7ffe0000 || (flags & 4)) return flags;
    if (after == 0) return flags | SWP_ABOVE_SIBLINGS;
    return after == 1 ? flags | SWP_BEHIND_SIBLINGS : flags;
}
