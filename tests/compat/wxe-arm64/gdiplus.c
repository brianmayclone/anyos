// SPDX-License-Identifier: MIT
// Exercise the flat GDI+ ABI on a caller-owned bitmap with padded rows.
#include <stdint.h>
int _fltused;
typedef uint32_t U;
typedef struct { float x, y, w, h; } RectF;
#define API __declspec(dllimport)
API void ExitProcess(U);
API int GdiplusStartup(uintptr_t *, const U *, void *);
API void GdiplusShutdown(uintptr_t);
API int GdipCreateBitmapFromScan0(int, int, int, int, U *, void **);
API int GdipGetImageGraphicsContext(void *, void **);
API int GdipGraphicsClear(void *, U);
API int GdipBitmapGetPixel(void *, int, int, U *);
API int GdipCreateSolidFill(U, void **);
API int GdipCreatePen1(U, float, int, void **);
API int GdipFillRectangleI(void *, void *, int, int, int, int);
API int GdipDrawLineI(void *, void *, int, int, int, int);
API int GdipGetGenericFontFamilySansSerif(void **);
API int GdipCreateFont(void *, float, int, int, void **);
API int GdipDrawString(void *, const uint16_t *, int, void *, const RectF *, void *, void *);
API int GdipDeleteFont(void *);
API int GdipDeleteFontFamily(void *);
API int GdipDeletePen(void *);
API int GdipDeleteBrush(void *);
API int GdipDeleteGraphics(void *);
API int GdipDisposeImage(void *);

#define CHECK(code, cond) do { if (!(cond)) ExitProcess(code); } while (0)
enum { W = 96, H = 40, PITCH = W + 2, ARGB32 = 0x26200a };
static U pixels[H][PITCH];

void mainCRTStartup(void) {
    U input[6] = {1}, color;
    uintptr_t token = 0;
    void *image = 0, *g = 0, *pen = 0, *brush = 0, *family = 0, *font = 0;
    const U red = 0xffff0000, blue = 0xff0000ff, white = 0xffffffff;
    CHECK(101, GdipGetGenericFontFamilySansSerif(&family) == 18);
    CHECK(102, !GdiplusStartup(&token, input, 0) && token);
    CHECK(103, !GdipCreateBitmapFromScan0(W, H, 4 * PITCH, ARGB32, pixels[0], &image) && image);
    CHECK(104, !GdipGetImageGraphicsContext(image, &g) && g);
    CHECK(105, !GdipCreateSolidFill(red, &brush) && !GdipCreatePen1(blue, 1, 2, &pen));

    // The integer rectangle and one-pixel stroke from windows_gdip_shapes.c.
    CHECK(106, !GdipGraphicsClear(g, white) && !GdipFillRectangleI(g, brush, 10, 10, 5, 5));
    CHECK(107, !GdipDrawLineI(g, pen, 5, 5, 15, 5));
    CHECK(108, !GdipBitmapGetPixel(image, 14, 14, &color) && color == red);
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            U expected = x >= W ? 0 : white;
            if (x >= 10 && x < 15 && y >= 10 && y < 15) expected = red;
            if (y == 5 && x >= 5 && x <= 15) expected = blue;
            CHECK(109, pixels[y][x] == expected);
        }

    // Like windows_gdip_text.c, allow different glyph outlines but require
    // red ink near the left edge and a clean area beyond the two glyphs.
    CHECK(110, !GdipGetGenericFontFamilySansSerif(&family) && !GdipCreateFont(family, 16, 0, 2, &font));
    RectF page = {0, 0, W, H};
    CHECK(111, !GdipGraphicsClear(g, 0xff000000));
    CHECK(112, !GdipDrawString(g, L"Hi", 2, font, &page, 0, brush));
    int ink = 0;
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            if (x < 40) ink += ((pixels[y][x] >> 16) & 255) > 128;
            else CHECK(113, pixels[y][x] == (x < W ? 0xff000000u : 0));
        }
    CHECK(114, ink > 10);
    CHECK(115, !GdipDeleteFont(font) && !GdipDeleteFontFamily(family));
    CHECK(116, !GdipDeletePen(pen) && !GdipDeleteBrush(brush));
    CHECK(117, !GdipDeleteGraphics(g) && !GdipDisposeImage(image));
    GdiplusShutdown(token);
    CHECK(118, GdipGetGenericFontFamilySansSerif(&family) == 18);
    ExitProcess(42);
}
