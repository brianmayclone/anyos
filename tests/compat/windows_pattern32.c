// SPDX-License-Identifier: MIT
// PE32 pattern brushes own a tile independent of the source DDB.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API H CreateBitmap(int, int, unsigned, unsigned, const void *);
API H CreatePatternBrush(H);
API H SelectObject(H, H);
API H SetTextColor(H, H);
API H SetBkColor(H, H);
API int SetBrushOrgEx(H, int, int, int *);
API int GetBrushOrgEx(H, int *);
API int GetObjectW(H, int, void *);
API H GetPixel(H, int, int);
API int FillRect(H, const int *, H);
API int PatBlt(H, int, int, int, int, H);
API int SaveDC(H);
API int RestoreDC(H, int);
API int DeleteDC(H);
API int DeleteObject(H);

enum { BLACKNESS = 0x00000042, WHITENESS = 0x00ff0062,
       PATCOPY = 0x00f00021, PATINVERT = 0x005a0049 };
static const H colors[] = {0xff, 0xff00, 0xff0000, 0xffffff};

static void verify(H dc, H outside, H xor_mask, H code) {
    // Brush origin is the DC origin, even for an inset rectangle.
    for (int y = 0; y < 6; ++y)
        for (int x = 0; x < 8; ++x) {
            H expect = outside;
            if (x >= 1 && x < 7 && y >= 1 && y < 5)
                expect = colors[(y % 2) * 2 + x % 2] ^ xor_mask;
            if (GetPixel(dc, x, y) != expect) ExitProcess(code);
        }
}

void mainCRTStartup(void) {
    static const H pixels[] = {0xff0000, 0xff00, 0xff, 0xffffff};
    H dc = CreateCompatibleDC(0);
    H tile = CreateBitmap(2, 2, 1, 32, pixels);
    H output = CreateBitmap(8, 6, 1, 32, 0);
    if (!dc || !tile || !output || CreatePatternBrush(0)) ExitProcess(1);
    H brush = CreatePatternBrush(tile);
    if (!brush) ExitProcess(2);
    // Mutate the original before deleting it to distinguish a snapshot
    // from a brush that merely retains a reference to the bitmap.
    if (!SelectObject(dc, tile) || !PatBlt(dc, 0, 0, 2, 2, BLACKNESS) ||
        GetPixel(dc, 0, 0) || SelectObject(dc, output) != tile || !DeleteObject(tile))
        ExitProcess(3);
    H description[3];
    if (GetObjectW(brush, sizeof description, description) != sizeof description ||
        description[0] != 3 || description[2] != tile) ExitProcess(15);
    static const int inset[] = {1, 1, 7, 5};
    if (!PatBlt(dc, 0, 0, 8, 6, BLACKNESS) || !FillRect(dc, inset, brush))
        ExitProcess(4);
    verify(dc, 0, 0, 5);
    H stock = SelectObject(dc, brush);
    if (!stock || DeleteObject(brush)) ExitProcess(6);
    int level = SaveDC(dc);
    if (!level || SelectObject(dc, stock) != brush || DeleteObject(brush)) ExitProcess(7);
    if (!RestoreDC(dc, level) || DeleteObject(brush)) ExitProcess(8);
    if (!PatBlt(dc, 0, 0, 8, 6, WHITENESS) || !PatBlt(dc, 1, 1, 6, 4, PATINVERT))
        ExitProcess(9);
    verify(dc, 0xffffff, 0xffffff, 10);
    if (!PatBlt(dc, 1, 1, 6, 4, PATCOPY)) ExitProcess(11);
    verify(dc, 0xffffff, 0, 12);
    if (SelectObject(dc, stock) != brush || !DeleteObject(brush)) ExitProcess(13);
    static const uint8_t mask[] = {0x80, 0, 0x40, 0};
    tile = CreateBitmap(2, 2, 1, 1, mask);
    brush = CreatePatternBrush(tile);
    if (!tile || !brush || !DeleteObject(tile) || SelectObject(dc, brush) != stock)
        ExitProcess(16);
    int pt[2];
    if (!SetBrushOrgEx(dc, -1, 2, pt) || pt[0] || pt[1]) ExitProcess(17);
    level = SaveDC(dc);
    if (!level || !SetBrushOrgEx(dc, 0, 0, pt) || pt[0] != -1 || pt[1] != 2 ||
        !RestoreDC(dc, level) || !GetBrushOrgEx(dc, pt) || pt[0] != -1 || pt[1] != 2)
        ExitProcess(18);
    SetTextColor(dc, 0x123456);
    SetBkColor(dc, 0xabcdef);
    if (!PatBlt(dc, 0, 0, 8, 6, PATCOPY)) ExitProcess(19);
    for (int y = 0; y < 6; ++y)
        for (int x = 0; x < 8; ++x)
            if (GetPixel(dc, x, y) != ((x + y) % 2 ? 0xabcdef : 0x123456))
                ExitProcess(20);
    if (SelectObject(dc, stock) != brush || !DeleteObject(brush)) ExitProcess(21);
    if (!DeleteDC(dc) || !DeleteObject(output)) ExitProcess(14);
    ExitProcess(0);
}
