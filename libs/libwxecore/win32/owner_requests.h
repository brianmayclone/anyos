// SPDX-License-Identifier: MIT
// Position, visibility and painting belong to the thread of a window. Other
// threads send these private requests and wait until it has done them.
enum { PLACE_WINDOW = 0x7fff0001, SHOW_WINDOW, REDRAW_WINDOW, ENABLE_CONTROL, CHANGE_STYLE, END_WINDOW };
typedef struct {
    const int *rect;
    uintptr_t region;
    unsigned flags;
} RedrawRequest;
