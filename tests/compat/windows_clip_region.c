// SPDX-License-Identifier: MIT
// ExtSelectClipRgn joins a region with the clip of a device context.
#include <stdint.h>
typedef uintptr_t H;
typedef struct { int l, t, r, b; } Rect;
__declspec(dllimport) void ExitProcess(unsigned);
__declspec(dllimport) H CreateCompatibleDC(H);
__declspec(dllimport) H CreateBitmap(int, int, unsigned, unsigned, const void *);
__declspec(dllimport) H SelectObject(H, H);
__declspec(dllimport) H CreateRectRgn(int, int, int, int);
__declspec(dllimport) int ExtSelectClipRgn(H, H, int);
__declspec(dllimport) int GetClipBox(H, Rect *);
__declspec(dllimport) int GetClipRgn(H, H);

static H dc;
static int clip_is(int l, int t, int r, int b) {
    Rect x;
    return GetClipBox(dc, &x) == 2 && x.l == l && x.t == t && x.r == r && x.b == b;
}
void mainCRTStartup(void) {
    dc = CreateCompatibleDC(0);
    H bitmap = CreateBitmap(100, 100, 1, 32, 0);
    if (!dc || !bitmap || !SelectObject(dc, bitmap)) ExitProcess(1);
    H a = CreateRectRgn(10, 10, 60, 60), b = CreateRectRgn(40, 20, 90, 50), top = CreateRectRgn(0, 0, 100, 20);
    if (ExtSelectClipRgn(dc, a, 1) != 2 || !clip_is(10, 10, 60, 60)) ExitProcess(2); // no clip yet
    if (ExtSelectClipRgn(dc, b, 1) != 2 || !clip_is(40, 20, 60, 50)) ExitProcess(3);
    if (!ExtSelectClipRgn(dc, a, 2) || !clip_is(10, 10, 60, 60)) ExitProcess(4);
    if (!ExtSelectClipRgn(dc, top, 4) || !clip_is(10, 20, 60, 60)) ExitProcess(5);
    if (ExtSelectClipRgn(dc, 0, 1) || ExtSelectClipRgn(dc, a, 6)) ExitProcess(6);
    if (ExtSelectClipRgn(dc, top, 5) != 2 || !clip_is(0, 0, 100, 20)) ExitProcess(7);
    if (ExtSelectClipRgn(dc, 0, 5) != 2 || !clip_is(0, 0, 100, 100) || GetClipRgn(dc, a)) ExitProcess(8);
    ExitProcess(0);
}
