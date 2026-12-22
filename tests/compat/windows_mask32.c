// SPDX-License-Identifier: MIT
// PE32 device bitmaps use WORD-aligned scanlines and MSB-first mask bits.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API H CreateBitmap(int, int, unsigned, unsigned, const void *);
API int GetObjectA(H, int, void *);
API H SelectObject(H, H);
API H GetPixel(H, int, int);
API H SetTextColor(H, H);
API H SetBkColor(H, H);
API int BitBlt(H, int, int, int, int, H, int, int, H);
API int DeleteDC(H);
API int DeleteObject(H);

enum { COPY = 0xcc0020, AND = 0x8800c6, PAINT = 0xee0086,
       RED = 0xff, GREEN = 0xff00, BLUE = 0xff0000, WHITE = 0xffffff };
static const H source[6] = {RED, GREEN, BLUE, WHITE, RED, GREEN};
static const H pattern[6] = {WHITE, 0, WHITE, 0, WHITE, 0};

static void describe(H bitmap, H depth, H stride, H code) {
    H bm[6];
    if (!bitmap || GetObjectA(bitmap, sizeof bm, bm) != sizeof bm ||
        bm[0] || bm[1] != 3 || bm[2] != 2 || bm[3] != stride ||
        bm[4] != ((depth << 16) | 1) || bm[5]) ExitProcess(code);
}

static void check(H dc, int i, H expected, H code) {
    if (GetPixel(dc, i % 3, i / 3) != expected) ExitProcess(code);
}

void mainCRTStartup(void) {
    static const uint8_t bits[] = {0xa0, 0xfe, 0x40, 0xfd};
    static const uint8_t bgr[] = {0,0,255, 0,255,0, 255,0,0, 0xab,
                                  255,255,255, 0,0,255, 0,255,0, 0xcd};
    static const H rgb[] = {0x123456, 0x123456, 0x123456, 0x123456, 0x123456, 0x123456};
    H m = CreateCompatibleDC(0), s = CreateCompatibleDC(0), d = CreateCompatibleDC(0);
    if (!m || !s || !d) ExitProcess(1);
    H mask = CreateBitmap(3, 2, 1, 1, bits);
    H src = CreateBitmap(3, 2, 1, 24, bgr);
    H dst = CreateBitmap(3, 2, 1, 32, rgb);
    describe(mask, 1, 2, 2);
    describe(src, 24, 10, 3);
    describe(dst, 32, 12, 4);
    if (!SelectObject(m, mask) || !SelectObject(s, src) || !SelectObject(d, dst))
        ExitProcess(5);
    for (int i = 0; i < 6; ++i) {
        check(m, i, pattern[i], 6);
        check(s, i, source[i], 7);
        check(d, i, 0x563412, 8);
    }

    // Exercise both raster operations on nontrivial channel combinations.
    if (!BitBlt(d, 0, 0, 3, 2, s, 0, 0, AND)) ExitProcess(10);
    for (int i = 0; i < 6; ++i) check(d, i, 0x563412 & source[i], 11);
    // Reset so substituting SRCCOPY for SRCPAINT cannot pass.
    if (!DeleteDC(d) || !DeleteObject(dst)) ExitProcess(19);
    d = CreateCompatibleDC(0);
    dst = CreateBitmap(3, 2, 1, 32, rgb);
    if (!d || !dst || !SelectObject(d, dst)) ExitProcess(20);
    if (!BitBlt(d, 0, 0, 3, 2, s, 0, 0, PAINT)) ExitProcess(12);
    for (int i = 0; i < 6; ++i) check(d, i, 0x563412 | source[i], 13);

    // Nonwhite source background distinguishes matching from thresholding.
    SetBkColor(s, RED);
    if (!BitBlt(m, 0, 0, 3, 2, s, 0, 0, COPY)) ExitProcess(14);
    for (int i = 0; i < 6; ++i) check(m, i, source[i] == RED ? WHITE : 0, 15);
    SetTextColor(d, 0x456789);
    SetBkColor(d, 0x123456);
    if (!BitBlt(d, 0, 0, 3, 2, m, 0, 0, COPY)) ExitProcess(16);
    for (int i = 0; i < 6; ++i) check(d, i, source[i] == RED ? 0x123456 : 0x456789, 17);

    if (!DeleteDC(m) || !DeleteDC(s) || !DeleteDC(d) || !DeleteObject(mask) ||
        !DeleteObject(src) || !DeleteObject(dst)) ExitProcess(18);
    ExitProcess(0);
}
