// SPDX-License-Identifier: MIT
// PE32 rectangular regions and ownership transfer to a top-level popup.
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int DestroyWindow(H);
API H CreateRectRgn(int, int, int, int);
API int SetRectRgn(H, int, int, int, int);
API int GetRgnBox(H, int *);
API int DeleteObject(H);
API int SetWindowRgn(H, H, int);
API int GetWindowRgn(H, H);

static H __stdcall window_proc(H hwnd, unsigned msg, H w, H l) {
    (void)hwnd;
    (void)w;
    (void)l;
    return msg == 0x81; // WM_NCCREATE
}

static int bounds(H r, int kind, int left, int top, int right, int bottom) {
    int b[4] = {1, 2, 3, 4};
    return GetRgnBox(r, b) == kind && b[0] == left && b[1] == top &&
           b[2] == right && b[3] == bottom;
}

void mainCRTStartup(void) {
    static const char name[] = "Region32";
    static const H cls[12] = {sizeof cls, 0, (H)window_proc, [10] = (H)name};
    if (!RegisterClassExA(cls)) ExitProcess(10);
    H h = CreateWindowExA(0, name, name, 0x90000000, 50, 50, 80, 48, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    H r = CreateRectRgn(8, 3, -2, -4);
    H copy = CreateRectRgn(1, 2, 3, 4);
    if (!r || !copy || !bounds(r, 2, -2, -4, 8, 3)) ExitProcess(12);
    if (!SetRectRgn(r, 3, -1, 3, 8) || !bounds(r, 1, 0, 0, 0, 0)) ExitProcess(13);
    if (!SetRectRgn(r, -3, 1, 20, 10) || SetWindowRgn(0, r, 0) ||
        !bounds(r, 2, -3, 1, 20, 10)) ExitProcess(14);
    if (GetWindowRgn(h, copy) || !bounds(copy, 2, 1, 2, 3, 4)) ExitProcess(15);
    if (!SetWindowRgn(h, r, 1) || DeleteObject(r) || GetWindowRgn(h, r)) ExitProcess(16);
    if (GetWindowRgn(h, copy) != 2 || !bounds(copy, 2, -3, 1, 20, 10)) ExitProcess(17);
    if (!SetRectRgn(copy, 0, 0, 0, 0) || GetWindowRgn(h, copy) != 2 ||
        !bounds(copy, 2, -3, 1, 20, 10)) ExitProcess(18);
    // An empty mask differs from a window with no mask.
    H empty = CreateRectRgn(0, 0, 0, 0);
    if (!empty || !SetWindowRgn(h, empty, 0) || GetWindowRgn(h, copy) != 1 ||
        !bounds(copy, 1, 0, 0, 0, 0)) ExitProcess(19);
    if (!SetWindowRgn(h, 0, 0) || GetWindowRgn(h, copy)) ExitProcess(20);
    H last = CreateRectRgn(1, 1, 9, 9);
    if (!last || !SetWindowRgn(h, last, 0) || !DestroyWindow(h)) ExitProcess(22);
    if (GetWindowRgn(h, copy) || SetWindowRgn(h, copy, 0) ||
        !bounds(copy, 1, 0, 0, 0, 0)) ExitProcess(23);
    int box[4];
    if (!DeleteObject(copy) || GetRgnBox(copy, box) || DeleteObject(copy)) ExitProcess(21);
    ExitProcess(0);
}
