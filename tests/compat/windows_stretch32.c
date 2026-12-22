// SPDX-License-Identifier: MIT
// PE32 display DC ownership, independent stretch modes and SRCCOPY scaling.
#include <stdint.h>
typedef uint32_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateDCA(const char *, const char *, const char *, const void *);
API H CreateDCW(const W *, const W *, const W *, const void *);
API int GetDeviceCaps(H, int);
API H GetDC(H);
API int ReleaseDC(H, H);
API H CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int);
API int DeleteDC(H);
API H SelectObject(H, H);
API int DeleteObject(H);
API H GetPixel(H, int, int);
API H CreateSolidBrush(H);
API int FillRect(H, const int *, H);
API int GetStretchBltMode(H);
API int SetStretchBltMode(H, int);
API int StretchBlt(H, int, int, int, int, H, int, int, int, int, H);

enum { COPY = 0xcc0020, COLORONCOLOR = 3 };
static const H colors[4] = {0xff, 0xff00, 0xff0000, 0xffffff};

static void fill(H dc, int x, int y, int w, int h, H color) {
    int r[] = {x, y, x + w, y + h};
    H brush = CreateSolidBrush(color);
    if (!brush || !FillRect(dc, r, brush) || !DeleteObject(brush)) ExitProcess(20);
}

void mainCRTStartup(void) {
    H a = CreateDCA("display", 0, 0, 0), b = CreateDCW(L"DISPLAY", 0, 0, 0);
    H borrowed = GetDC(0);
    if (!a || !b || a == b || !borrowed || a == borrowed || b == borrowed)
        ExitProcess(1);
    static const int caps[] = {8, 10, 88, 90}; // resolution and logical DPI
    for (unsigned i = 0; i < 4; ++i) {
        int n = GetDeviceCaps(borrowed, caps[i]);
        if (n <= 0 || GetDeviceCaps(a, caps[i]) != n || GetDeviceCaps(b, caps[i]) != n)
            ExitProcess(2 + i);
    }
    if (ReleaseDC(0, a) || ReleaseDC(0, b) || DeleteDC(borrowed) ||
        !ReleaseDC(0, borrowed)) ExitProcess(6);
    H src = CreateCompatibleDC(a), dst = CreateCompatibleDC(b);
    H small = CreateCompatibleBitmap(a, 2, 2), large = CreateCompatibleBitmap(b, 6, 8);
    if (!src || !dst || !small || !large || !SelectObject(src, small) ||
        !SelectObject(dst, large)) ExitProcess(7);
    if (!DeleteDC(a) || !DeleteDC(b) || DeleteDC(a) || GetDeviceCaps(b, 8)) ExitProcess(8);

    if (GetStretchBltMode(dst) != 1 || GetStretchBltMode(0) || SetStretchBltMode(0, 2))
        ExitProcess(10);
    for (int mode = 1; mode <= 4; ++mode)
        if (SetStretchBltMode(dst, mode) != (mode == 1 ? 1 : mode - 1) ||
            GetStretchBltMode(dst) != mode) ExitProcess(10 + mode);
    if (SetStretchBltMode(dst, -1) || SetStretchBltMode(dst, 0) || SetStretchBltMode(dst, 5) ||
        GetStretchBltMode(dst) != 4 || GetStretchBltMode(src) != 1) ExitProcess(15);
    if (SetStretchBltMode(dst, COLORONCOLOR) != 4 ||
        SetStretchBltMode(src, COLORONCOLOR) != 1) ExitProcess(16);

    // Nonuniform 2x3 magnification leaves a one-pixel border untouched.
    for (int i = 0; i < 4; ++i) fill(src, i % 2, i / 2, 1, 1, colors[i]);
    fill(dst, 0, 0, 6, 8, 0x123456);
    if (!StretchBlt(dst, 1, 1, 4, 6, src, 0, 0, 2, 2, COPY)) ExitProcess(21);
    for (int y = 0; y < 8; ++y)
        for (int x = 0; x < 6; ++x) {
            H expect = x && y && x < 5 && y < 7 ? colors[(y-1)/3*2 + (x-1)/2] : 0x123456;
            if (GetPixel(dst, x, y) != expect) ExitProcess(22);
        }
    // Clear the original before scaling the inset region back down.
    fill(src, 0, 0, 2, 2, 0);
    if (!StretchBlt(src, 0, 0, 2, 2, dst, 1, 1, 4, 6, COPY)) ExitProcess(23);
    for (int i = 0; i < 4; ++i)
        if (GetPixel(src, i % 2, i / 2) != colors[i]) ExitProcess(24);
    if (!DeleteDC(src) || !DeleteDC(dst) || !DeleteObject(small) || !DeleteObject(large))
        ExitProcess(25);
    ExitProcess(0);
}
