// SPDX-License-Identifier: MIT
// Where the scroll bars of a window are, and what their parts look like.
#include "dispatcher.h"
DISPATCH_IMPORT void SetLastError(u32);
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { u32 size, mask; int min, max; u32 page; int pos, track; } ScrollInfo;
typedef struct { u32 size; Rect bar; int button, thumb_top, thumb_bottom; u32 reserved, state[6]; } ScrollBarInfo;
_Static_assert(sizeof(ScrollBarInfo) == 60, "SCROLLBARINFO");
int __stdcall GetWindowRect(uintptr_t, Rect *);
int __stdcall GetClientRect(uintptr_t, Rect *);
int __stdcall ClientToScreen(uintptr_t, int *);
int __stdcall GetScrollInfo(uintptr_t, u32, ScrollInfo *);
u32 __stdcall GetWindowLongW(uintptr_t, int);
int __stdcall GetSystemMetrics(int);

enum { UNAVAILABLE = 1, INVISIBLE = 0x8000, OBJ_VSCROLL = -5, OBJ_HSCROLL = -6, OBJ_CLIENT = -4 };
int WIN(GetScrollBarInfo, 12) GetScrollBarInfo(uintptr_t window, int object, ScrollBarInfo *out) {
    Rect client;
    int origin[2] = {0, 0};
    if (!out || out->size != sizeof *out || object > OBJ_CLIENT || object < OBJ_HSCROLL) {
        SetLastError(87);
        return 0;
    }
    if (!GetClientRect(window, &client) || !ClientToScreen(window, origin)) return 0;
    u32 style = GetWindowLongW(window, -16);
    int vertical = object == OBJ_VSCROLL || (object == OBJ_CLIENT && (style & 1)), shown = 1;
    Rect bar = {origin[0], origin[1], origin[0] + client.right, origin[1] + client.bottom};
    if (object == OBJ_VSCROLL) {
        bar.left = bar.right;
        bar.right += GetSystemMetrics(2); // SM_CXVSCROLL
        shown = (style & 0x200000) != 0;
    } else if (object == OBJ_HSCROLL) {
        bar.top = bar.bottom;
        bar.bottom += GetSystemMetrics(3); // SM_CYHSCROLL
        shown = (style & 0x100000) != 0;
    }
    ScrollInfo info = {.size = sizeof info, .mask = 7};
    if (!GetScrollInfo(window, object == OBJ_CLIENT ? 2 : object == OBJ_VSCROLL, &info)) return 0;
    *out = (ScrollBarInfo){.size = sizeof *out};
    if (!shown) {
        out->state[0] = INVISIBLE;
        return 1;
    }
    int length = vertical ? bar.bottom - bar.top : bar.right - bar.left;
    int button = GetSystemMetrics(vertical ? 20 : 21); // SM_CYVSCROLL, SM_CXHSCROLL
    if (button > length / 2) button = length / 2;
    int track = length - 2 * button;
    int64_t count = (int64_t)info.max - info.min + 1;
    int64_t travel = count - (info.page ? info.page : 1);
    out->bar = bar;
    out->button = button;
    out->thumb_top = button;
    out->thumb_bottom = length - button;
    if (travel <= 0) out->state[0] = UNAVAILABLE;
    else {
        // Whole numbers of 32 bits are enough after scaling long ranges down.
        while (count > 0x7fff) count >>= 1, travel >>= 1, info.page >>= 1, info.pos = (info.pos - info.min) >> 1, info.min = 0;
        if (!travel) travel = 1;
        int thumb = info.page ? track * (int)info.page / (int)count : button;
        if (thumb < 8) thumb = track < 8 ? track : 8;
        out->thumb_top = button + (track - thumb) * (info.pos - info.min) / (int)travel;
        out->thumb_bottom = out->thumb_top + thumb;
    }
    return 1;
}
