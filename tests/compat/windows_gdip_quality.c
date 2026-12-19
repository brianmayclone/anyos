// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport)
API int GdiplusStartup(uintptr_t *, uint32_t *, void *);
API void GdiplusShutdown(uintptr_t);
API int GdipCreateBitmapFromScan0(int, int, int, int, uint32_t *, void **);
API int GdipGetImageGraphicsContext(void *, void **);
API int GdipCreateSolidFill(uint32_t, void **);
API int GdipFillRectangleI(void *, void *, int, int, int, int);
API int GdipSetCompositingQuality(void *, int);
API int GdipGetCompositingQuality(void *, int *);
API int GdipSetSmoothingMode(void *, int);
API int GdipGetSmoothingMode(void *, int *);
API int GdipSetCompositingMode(void *, int);
API int GdipSetInterpolationMode(void *, int);
API int GdipFillEllipseI(void *, void *, int, int, int, int);
API int GdipDrawImageRectI(void *, void *, int, int, int, int);
API int GdipDeleteBrush(void *);
API int GdipDeleteGraphics(void *);
API int GdipDisposeImage(void *);
API __declspec(noreturn) void ExitProcess(unsigned);

void mainCRTStartup(void) {
    uint32_t input[6] = {1};
    uintptr_t token;
    void *image, *graphics, *brush;
    uint32_t pixel = 0xff000000;
    int quality = -1;
    if (GdiplusStartup(&token, input, 0) ||
        GdipCreateBitmapFromScan0(1, 1, 4, 0x26200a, &pixel, &image) ||
        GdipGetImageGraphicsContext(image, &graphics) ||
        GdipCreateSolidFill(0x80ffffff, &brush))
        ExitProcess(1);
    if (GdipGetCompositingQuality(graphics, &quality) || quality ||
        GdipSetCompositingQuality(graphics, -1) != 2 ||
        GdipSetCompositingQuality(graphics, 5) != 2 ||
        GdipGetCompositingQuality(graphics, 0) != 2)
        ExitProcess(2);
    for (int q = 0; q <= 4; ++q) {
        pixel = 0xff000000;
        if (GdipSetCompositingQuality(graphics, q) ||
            GdipGetCompositingQuality(graphics, &quality) || quality != q ||
            GdipFillRectangleI(graphics, brush, 0, 0, 1, 1) ||
            pixel != ((q == 2 || q == 3) ? 0xffbababa : 0xff808080))
            ExitProcess(10 + q);
    }
    if (GdipSetCompositingMode(graphics, 1) ||
        GdipFillRectangleI(graphics, brush, 0, 0, 1, 1) || pixel != 0x80ffffff ||
        GdipSetSmoothingMode(graphics, 5) || GdipGetSmoothingMode(graphics, &quality) ||
        quality != 5 || GdipFillEllipseI(graphics, brush, 0, 0, 1, 1) ||
        (pixel >> 24) >= 128 || (pixel >> 24) < 90)
        ExitProcess(4);
    uint32_t samples[] = {0xff000000, 0xffffffff};
    void *source;
    if (GdipCreateBitmapFromScan0(2, 1, 8, 0x26200a, samples, &source) ||
        GdipSetInterpolationMode(graphics, 3) ||
        GdipDrawImageRectI(graphics, source, 0, 0, 1, 1) || pixel != 0xff808080 ||
        GdipDisposeImage(source))
        ExitProcess(5);
    if (GdipDeleteBrush(brush) || GdipDeleteGraphics(graphics) || GdipDisposeImage(image))
        ExitProcess(3);
    GdiplusShutdown(token);
    ExitProcess(0);
}
