// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport)
API int GdiplusStartup(uintptr_t *, uint32_t *, void *);
API void GdiplusShutdown(uintptr_t);
API int GdipCreateBitmapFromScan0(int, int, int, int, uint32_t *, void **);
API int GdipCreateBitmapFromHBITMAP(uintptr_t, uintptr_t, void **);
API int GdipBitmapGetPixel(void *, int, int, uint32_t *);
API uintptr_t CreateDIBSection(uintptr_t, const uint32_t *, unsigned, uint32_t **, uintptr_t, unsigned);
API int DeleteObject(uintptr_t);
API int GdipGetImageEncodersSize(unsigned *, unsigned *);
API int GdipGetImageEncoders(unsigned, unsigned, void *);
API int GdipSaveImageToStream(void *, void *, const void *, const void *);
API int GdipLoadImageFromStream(void *, void **);
API int CreateStreamOnHGlobal(uintptr_t, int, void **);
API int GdipSaveImageToFile(void *, const uint16_t *, const void *, const void *);
API int GdipLoadImageFromFile(const uint16_t *, void **);
API unsigned GetTempPathW(unsigned, uint16_t *);
API unsigned GetTempFileNameW(const uint16_t *, const uint16_t *, unsigned, uint16_t *);
API int DeleteFileW(const uint16_t *);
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
    for (int h = -2; h <= 2; h += 4) {
        uint32_t header[10] = {40, 1, (uint32_t)h, 0x200001};
        uint32_t *bits, color;
        uintptr_t bitmap = CreateDIBSection(0, header, 0, &bits, 0, 0);
        if (!bitmap || !bits)
            ExitProcess(21);
        bits[h < 0 ? 0 : 1] = 0x00123456;
        bits[h < 0 ? 1 : 0] = 0x80765432;
        void *copy;
        if (GdipCreateBitmapFromHBITMAP(bitmap, 0, &copy) || !DeleteObject(bitmap) ||
            GdipBitmapGetPixel(copy, 0, 0, &color) || color != 0xff123456 ||
            GdipBitmapGetPixel(copy, 0, 1, &color) || color != 0xff765432 ||
            GdipDisposeImage(copy) || GdipCreateBitmapFromHBITMAP(bitmap, 0, &copy) != 2 || copy)
            ExitProcess(22);
    }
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
    unsigned count, size;
    uintptr_t codec[64];
    if (GdipGetImageEncodersSize(&count, &size) || count != 1 || size < 104 || size > sizeof codec ||
        GdipGetImageEncoders(count, size - 1, codec) != 2 || GdipGetImageEncoders(count, size, codec) ||
        (uint32_t)codec[0] != 0x557cf406 || !codec[8] || ((uint16_t *)codec[8])[6] != 'p')
        ExitProcess(23);
    uint32_t values[] = {0x12345678, 0x80abcdef, 0xff012345, 0xff707070};
    void *stream, *decoded;
    if (CreateStreamOnHGlobal(0, 1, &stream) ||
        GdipCreateBitmapFromScan0(2, 2, 8, 0x26200a, values, &source) ||
        GdipSaveImageToStream(source, stream, codec, 0) || GdipDisposeImage(source) ||
        GdipLoadImageFromStream(stream, &decoded))
        ExitProcess(24);
    unsigned (*release)(void *) = (*(void ***)stream)[2];
    release(stream);
    for (int i = 0; i < 4; ++i)
        if (GdipBitmapGetPixel(decoded, i % 2, i / 2, &pixel) || pixel != values[i])
            ExitProcess(25);
    uint16_t dir[260], file[260];
    uint32_t invalid[4] = {0};
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"PNG", 0, file) ||
        GdipSaveImageToFile(decoded, file, codec, 0) ||
        GdipSaveImageToFile(decoded, file, invalid, 0) != 13 ||
        GdipLoadImageFromFile(file, &source) || !DeleteFileW(file) ||
        GdipBitmapGetPixel(source, 1, 0, &pixel) || pixel != values[1] ||
        GdipDisposeImage(source))
        ExitProcess(27);
    if (GdipDisposeImage(decoded))
        ExitProcess(26);
    GdiplusShutdown(token);
    ExitProcess(0);
}
