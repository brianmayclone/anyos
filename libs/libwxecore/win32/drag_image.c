// SPDX-License-Identifier: MIT
// ImageList_BeginDrag and what belongs to it: a picture that follows the
// pointer over one window. It is drawn into the window itself, which gets its
// pixels back before every step.
#include "control_kit.h"
int __stdcall GetWindowRect(uintptr_t, int *);
int __stdcall ClientToScreen(uintptr_t, int *);
uintptr_t __stdcall GetDC(uintptr_t);
int __stdcall ReleaseDC(uintptr_t, uintptr_t);
int __stdcall IsWindow(uintptr_t);
int __stdcall DrawIconEx(uintptr_t, int, int, uintptr_t, int, int, u32, uintptr_t, u32);
int __stdcall DestroyIcon(uintptr_t);
uintptr_t __stdcall ImageList_GetIcon(uintptr_t, int, u32);

typedef struct { uintptr_t icon; int hot[2], extent[2]; } Picture;
// There is one drag at a time, as in Windows.
static struct {
    uintptr_t list, window, under; // the pixels below the picture
    Picture item, pointer;
    int at[2], origin[2], held[4], active, shown;
} drag;

static int load(Picture *p, uintptr_t list, int index, int x, int y) {
    Picture made = {.hot = {x, y}};
    if (!ImageList_GetIconSize(list, &made.extent[0], &made.extent[1])) return 0;
    made.icon = ImageList_GetIcon(list, index, 1); // ILD_TRANSPARENT; the program may destroy its list
    if (!made.icon) return 0;
    if (p->icon) DestroyIcon(p->icon);
    *p = made;
    return 1;
}
static void restore(void) {
    if (!drag.under) return;
    const uintptr_t dc = GetDC(drag.window), memory = CreateCompatibleDC(dc), old = SelectObject(memory, drag.under);
    BitBlt(dc, drag.held[0], drag.held[1], drag.held[2], drag.held[3], memory, 0, 0, 0xcc0020);
    SelectObject(memory, old), DeleteDC(memory), DeleteObject(drag.under), ReleaseDC(drag.window, dc);
    drag.under = 0;
}
static void draw(void) {
    if (!drag.window || !drag.shown || !IsWindow(drag.window)) return;
    int box[4] = {INT32_MAX, INT32_MAX, INT32_MIN, INT32_MIN};
    const Picture *const both[] = {&drag.item, &drag.pointer};
    for (int i = 0; i < 2; ++i) for (int k = 0; k < 2 && both[i]->icon; ++k) {
        const int low = drag.at[k] - drag.origin[k] - both[i]->hot[k], high = low + both[i]->extent[k];
        if (low < box[k]) box[k] = low;
        if (high > box[k + 2]) box[k + 2] = high;
    }
    const int w = box[2] - box[0], h = box[3] - box[1];
    if (box[2] <= box[0] || w > 1024 || h > 1024) return;
    const uintptr_t dc = GetDC(drag.window), memory = CreateCompatibleDC(dc);
    drag.under = CreateCompatibleBitmap(dc, w, h);
    if (drag.under) {
        const uintptr_t old = SelectObject(memory, drag.under);
        BitBlt(memory, 0, 0, w, h, dc, box[0], box[1], 0xcc0020);
        SelectObject(memory, old);
        drag.held[0] = box[0], drag.held[1] = box[1], drag.held[2] = w, drag.held[3] = h;
        for (int i = 0; i < 2; ++i) if (both[i]->icon)
            DrawIconEx(dc, drag.at[0] - drag.origin[0] - both[i]->hot[0], drag.at[1] - drag.origin[1] - both[i]->hot[1],
                       both[i]->icon, both[i]->extent[0], both[i]->extent[1], 0, 0, 3);
    }
    DeleteDC(memory), ReleaseDC(drag.window, dc);
}
void WIN(ImageList_EndDrag, 0) ImageList_EndDrag(void) {
    restore();
    if (drag.item.icon) DestroyIcon(drag.item.icon);
    if (drag.pointer.icon) DestroyIcon(drag.pointer.icon);
    __builtin_memset(&drag, 0, sizeof drag);
}
int WIN(ImageList_BeginDrag, 16) ImageList_BeginDrag(uintptr_t list, int index, int x, int y) {
    if (drag.active) return 0;
    if (!load(&drag.item, list, index, x, y)) return 0;
    drag.list = list, drag.active = 1;
    return 1;
}
// The place counts from the corner of the window with its frame. Over the
// desktop itself nothing is drawn.
int WIN(ImageList_DragEnter, 12) ImageList_DragEnter(uintptr_t h, int x, int y) {
    if (!drag.active || drag.window) return 0;
    int frame[4] = {0}, client[2] = {0, 0};
    if (h && (!GetWindowRect(h, frame) || !ClientToScreen(h, client))) return 0;
    drag.window = h, drag.shown = 1;
    drag.at[0] = x, drag.at[1] = y;
    for (int k = 0; k < 2; ++k) drag.origin[k] = client[k] - frame[k];
    draw();
    return 1;
}
int WIN(ImageList_DragMove, 8) ImageList_DragMove(int x, int y) {
    if (!drag.active) return 0;
    if (x == drag.at[0] && y == drag.at[1]) return 1;
    restore();
    drag.at[0] = x, drag.at[1] = y;
    draw();
    return 1;
}
int WIN(ImageList_DragShowNolock, 4) ImageList_DragShowNolock(int show) {
    if (!drag.active) return 0;
    if (!show != !drag.shown) {
        restore();
        drag.shown = show != 0;
        draw();
    }
    return 1;
}
int WIN(ImageList_DragLeave, 4) ImageList_DragLeave(uintptr_t h) {
    if (!drag.active || drag.window != h) return 0;
    restore();
    drag.window = 0, drag.shown = 0;
    return 1;
}
// A second picture, such as a pointer, that moves along with the first.
int WIN(ImageList_SetDragCursorImage, 16) ImageList_SetDragCursorImage(uintptr_t list, int index, int x, int y) {
    if (!drag.active) return 0;
    restore();
    const int loaded = load(&drag.pointer, list, index, x, y);
    draw();
    return loaded;
}
uintptr_t WIN(ImageList_GetDragImage, 8) ImageList_GetDragImage(int *at, int *hot) {
    for (int k = 0; k < 2; ++k) {
        if (at) at[k] = drag.at[k];
        if (hot) hot[k] = drag.item.hot[k];
    }
    return drag.active ? drag.list : 0;
}
