// SPDX-License-Identifier: MIT
// GDI+ graphics of the screen and of windows, their resolution and DCs.
#include <stdint.h>
int _fltused;
#define API(type) __declspec(dllimport) type __stdcall
API(int) GdiplusStartup(uintptr_t *, const uint32_t *, void *);
API(int) GdipCreateFromHWND(uintptr_t, void **);
API(int) GdipCreateFromHWNDICM(uintptr_t, void **);
API(int) GdipCreateFromHDC(uintptr_t, void **);
API(int) GdipDeleteGraphics(void *);
API(int) GdipGetDpiX(void *, float *);
API(int) GdipGetDpiY(void *, float *);
API(int) GdipCreateSolidFill(uint32_t, void **);
API(int) GdipFillRectangleI(void *, void *, int, int, int, int);
API(int) GdipGetDC(void *, uintptr_t *);
API(int) GdipReleaseDC(void *, uintptr_t);
API(int) GdipCreateBitmapFromScan0(int, int, int, int, void *, void **);
API(int) GdipGetImageGraphicsContext(void *, void **);
API(int) GdipDisposeImage(void *);
API(uint32_t) SetPixel(uintptr_t, int, int, uint32_t);
API(uint32_t) SetTextColor(uintptr_t, uint32_t);
API(uint32_t) GetTextColor(uintptr_t);
API(uintptr_t) GdipCreateHalftonePalette(void);
API(uint32_t) GetPaletteEntries(uintptr_t, uint32_t, uint32_t, uint32_t *);
API(int) DeleteObject(uintptr_t);
API(uintptr_t) CreateWindowExW(uint32_t, const uint16_t *, const uint16_t *, uint32_t, int, int, int, int,
                               uintptr_t, uintptr_t, uintptr_t, void *);
API(int) DestroyWindow(uintptr_t);
API(uintptr_t) GetDC(uintptr_t);
API(int) ReleaseDC(uintptr_t, uintptr_t);
API(int) GetDeviceCaps(uintptr_t, int);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)

static void resolution(void *g, int dpi) {
    float x = 0, y = 0;
    CHECK(GdipGetDpiX(g, &x) == 0 && x == (float)dpi);
    CHECK(GdipGetDpiY(g, &y) == 0 && y == (float)dpi);
    CHECK(GdipGetDpiX(g, 0) == 2 && GdipGetDpiX(0, &x) == 2);
}

// A graphics object lends its DC: of a picture and of a DC of the caller.
static void lends(uintptr_t dc) {
    void *g, *image;
    uintptr_t lent = 0, other = 1;
    uint32_t pixels[] = {0x40404040, 0x80112233, 0, 0};
    CHECK(GdipCreateBitmapFromScan0(2, 2, 8, 0x26200a, pixels, &image) == 0);
    CHECK(GdipGetImageGraphicsContext(image, &g) == 0 && GdipGetDC(g, &lent) == 0 && lent);
    CHECK(GdipGetDC(g, &other) == 4 && !other && GdipDeleteGraphics(g) == 4);
    CHECK(SetPixel(lent, 1, 1, 0x123456) == 0x123456 && GdipReleaseDC(g, lent + 1) == 2);
    CHECK(GdipReleaseDC(g, lent) == 0 && GdipReleaseDC(g, lent) == 2);
    CHECK(pixels[1] == 0x80112233 && pixels[3] == 0xff563412);
    CHECK(GdipDeleteGraphics(g) == 0 && GdipDisposeImage(image) == 0);

    SetTextColor(dc, 0x123456);
    CHECK(GdipCreateFromHDC(dc, &g) == 0 && GdipGetDC(g, &lent) == 0 && lent);
    SetTextColor(lent, 0xabcdef);
    CHECK(GdipReleaseDC(g, lent) == 0 && GetTextColor(dc) == 0x123456 && GdipDeleteGraphics(g) == 0);
}

void mainCRTStartup(void) {
    void *g = 0, *brush = 0;
    // Nothing works before the startup.
    CHECK(GdipCreateFromHWND(0, &g) == 18 && !g);
    uint32_t input[6] = {1};
    uintptr_t token;
    CHECK(GdiplusStartup(&token, input, 0) == 0);

    uintptr_t dc = GetDC(0);
    int dpi = GetDeviceCaps(dc, 88);
    CHECK(dc && dpi >= 96);
    CHECK(GdipCreateFromHDC(dc, &g) == 0 && g);
    resolution(g, dpi);
    CHECK(GdipDeleteGraphics(g) == 0);
    lends(dc);
    CHECK(GetDeviceCaps(dc, 88) == dpi); // the DC still belongs to the caller
    CHECK(ReleaseDC(0, dc));

    // Many times: every DC has to be returned.
    for (int i = 0; i < 600; ++i) {
        CHECK(GdipCreateFromHWND(0, &g) == 0 && g);
        if (!i) resolution(g, dpi);
        CHECK(GdipDeleteGraphics(g) == 0);
    }
    CHECK(GdipCreateFromHWNDICM(0, &g) == 0 && GdipDeleteGraphics(g) == 0);
    CHECK(GdipCreateFromHWND(0, 0) == 2);
    CHECK(GdipCreateFromHWND(0x7fff1234, &g) != 0 && !g);

    static const uint16_t class[] = {'S', 'T', 'A', 'T', 'I', 'C', 0};
    uintptr_t window = CreateWindowExW(0, class, class, 0x10cf0000, 20, 20, 200, 120, 0, 0, 0, 0);
    CHECK(window);
    CHECK(GdipCreateSolidFill(0xff3366cc, &brush) == 0);
    for (int i = 0; i < 100; ++i) {
        CHECK(GdipCreateFromHWND(window, &g) == 0 && g);
        CHECK(GdipFillRectangleI(g, brush, 10, 10, 40, 20) == 0);
        if (!i) resolution(g, dpi);
        CHECK(GdipDeleteGraphics(g) == 0);
    }
    CHECK(DestroyWindow(window));
    CHECK(GdipCreateFromHWND(window, &g) != 0 && !g);

    // More often than there is room for palettes: each can be deleted.
    for (int i = 0; i < 300; ++i) {
        uint32_t colors[256];
        uintptr_t palette = GdipCreateHalftonePalette();
        CHECK(palette && GetPaletteEntries(palette, 0, 256, colors) == 256);
        int black = 0, white = 0;
        for (int c = 0; c < 256; ++c) black |= !(colors[c] & 0xffffff), white |= (colors[c] & 0xffffff) == 0xffffff;
        CHECK(black && white && DeleteObject(palette));
    }
    ExitProcess(0);
}
