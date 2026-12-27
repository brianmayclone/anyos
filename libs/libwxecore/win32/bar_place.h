// SPDX-License-Identifier: MIT
// Where a tool bar, a rebar and a status bar place themselves in their parent.
#pragma once
#include "control_kit.h"
uintptr_t __stdcall GetParent(uintptr_t);
int __stdcall GetWindowRect(uintptr_t, int *);
int __stdcall MapWindowPoints(uintptr_t, uintptr_t, int *, u32);

enum { CCS_TOP = 1, CCS_BOTTOM = 3, CCS_NORESIZE = 4, CCS_NOPARENTALIGN = 8, CCS_NODIVIDER = 0x40 };
enum { SWP_KEEP = 0x4 | 0x10 }; // neither order nor activation

// Width that the bar will have, without its frame.
static inline int bar_width(uintptr_t h, int *frame_x, int *frame_y) {
    int client[4] = {0}, whole[4] = {0}, parent[4] = {0};
    const u32 style = style_of(h);
    GetClientRect(h, client);
    GetWindowRect(h, whole);
    *frame_x = whole[2] - whole[0] - client[2], *frame_y = whole[3] - whole[1] - client[3];
    if (*frame_x < 0) *frame_x = 0;
    if (*frame_y < 0) *frame_y = 0;
    if (style & (CCS_NORESIZE | CCS_NOPARENTALIGN) || !GetClientRect(GetParent(h), parent)) return client[2];
    return parent[2] - *frame_x;
}
// Moves the bar only if something changes, so that WM_SIZE does not come back.
// `height` is that of the client area. With CCS_NOPARENTALIGN only the height
// is up to the control.
static inline void place_bar(uintptr_t h, int bottom, int height) {
    int whole[4] = {0}, parent[4] = {0}, frame_x, frame_y;
    const u32 style = style_of(h);
    const uintptr_t owner = GetParent(h);
    if (style & CCS_NORESIZE || !owner || !GetClientRect(owner, parent)) return;
    const int width = bar_width(h, &frame_x, &frame_y) + frame_x;
    height += frame_y;
    GetWindowRect(h, whole);
    MapWindowPoints(0, owner, whole, 2);
    if ((style & 3) == CCS_BOTTOM) bottom = 1;
    else if ((style & 3) == CCS_TOP) bottom = 0;
    const int fixed = style & CCS_NOPARENTALIGN;
    const int x = fixed ? whole[0] : 0, y = fixed ? whole[1] : bottom ? parent[3] - height : 0;
    if (whole[0] == x && whole[1] == y && whole[2] - whole[0] == width && whole[3] - whole[1] == height) return;
    SetWindowPos(h, 0, x, y, width, height, SWP_KEEP);
}
