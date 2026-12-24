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
    ExitProcess(0);
}
