// SPDX-License-Identifier: MIT
#include <stdint.h>
int _fltused;
#define API __declspec(dllimport)
API int GdiplusStartup(uintptr_t *, uint32_t *, void *);
API void GdiplusShutdown(uintptr_t);
API int GdipCreateBitmapFromScan0(int, int, int, int, uint32_t *, void **);
API int GdipCreateBitmapFromHBITMAP(uintptr_t, uintptr_t, void **);
API int GdipCreateHBITMAPFromBitmap(void *, uintptr_t *, uint32_t);
API int GdipBitmapGetPixel(void *, int, int, uint32_t *);
API uintptr_t CreateDIBSection(uintptr_t, const uint32_t *, unsigned, uint32_t **, uintptr_t, unsigned);
API int DeleteObject(uintptr_t);
API int GetObjectA(uintptr_t, int, void *);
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
API int GdipSetPixelOffsetMode(void *, int);
API int GdipGetSmoothingMode(void *, int *);
API int GdipSetCompositingMode(void *, int);
API int GdipSetInterpolationMode(void *, int);
API int GdipFillEllipseI(void *, void *, int, int, int, int);
API int GdipDrawImageRectI(void *, void *, int, int, int, int);
API int GdipDeleteBrush(void *);
API int GdipDeleteGraphics(void *);
API int GdipDisposeImage(void *);
API __declspec(noreturn) void ExitProcess(unsigned);

typedef struct {
    unsigned width, height;
    int stride, format;
    uint32_t *pixels;
    uintptr_t reserved;
} BitmapData;
API int GdipBitmapLockBits(void *, const int *, unsigned, int, BitmapData *);
API int GdipBitmapUnlockBits(void *, BitmapData *);
API int GdipBitmapSetPixel(void *, int, int, uint32_t);
API int GdipGetImagePixelFormat(void *, int *);
API int GdipGetImageDimension(void *, float *, float *);
API int GdipGetImageType(void *, int *);
API int GdipDrawImageI(void *, void *, int, int);
API int GdipDrawImageRectRectI(void *, void *, int, int, int, int, int, int, int, int,
                              int, void *, void *, void *);

API int GdipCreateImageAttributes(void **);
API int GdipDisposeImageAttributes(void *);
API int GdipSetImageAttributesColorMatrix(void *,int,int,const float *,const float *,int);
API int GdipSetImageAttributesColorKeys(void *,int,int,uint32_t,uint32_t);
API int GdipDrawImageRectRect(void *,void *,float,float,float,float,float,float,float,float,
                             int,void *,void *,void *);
API int GdipDrawImageRect(void *,void *,float,float,float,float);
static void bitmap_region(void) {
    enum { argb = 0x26200a };
    uint32_t pixels[] = {0,0xff123456,0,0,0xff789abc,0};
    void *src, *dst, *g;
    int kind = 0, format = 0;
    float w, h;
    if (GdipCreateBitmapFromScan0(2,2,12,argb,pixels,&src) ||
        GdipGetImagePixelFormat(src,&format) || format != argb ||
        GdipGetImageType(src,&kind) || kind != 1 ||
        GdipGetImageDimension(src,&w,&h) || w != 2 || h != 2) ExitProcess(30);
    int area[] = {1,0,1,2};
    BitmapData data, other;
    if (GdipBitmapLockBits(src,area,3,argb,&data) ||
        data.width != 1 || data.height != 2 || data.format != argb ||
        data.stride != 12 || data.pixels[0] != pixels[1] || data.pixels[3] != pixels[4] ||
        GdipBitmapLockBits(src,area,1,argb,&other) != 4 ||
        GdipBitmapUnlockBits(src,&other) != 2 || GdipDisposeImage(src) != 4) ExitProcess(31);
    data.pixels[0] = 0xff224466;
    if (GdipBitmapUnlockBits(src,&data) || GdipBitmapUnlockBits(src,&data) != 2 ||
        GdipBitmapSetPixel(src,1,1,0xffabcdef) || pixels[1] != 0xff224466 ||
        GdipBitmapSetPixel(src,2,1,0) != 2) ExitProcess(32);
    uint32_t out[4];
    if (GdipCreateBitmapFromScan0(2,2,8,argb,out,&dst) || GdipGetImageGraphicsContext(dst,&g) ||
        GdipSetCompositingMode(g,1) || GdipDrawImageI(g,src,0,0) || out[3] != 0xffabcdef ||
        GdipDrawImageRectRectI(g,src,0,0,2,2,1,0,1,2,2,0,0,0) ||
        out[0] != 0xff224466 || out[2] != 0xffabcdef ||
        // Beyond the picture there is nothing to draw, which is no error.
        GdipDrawImageRectRectI(g,src,0,0,2,2,1,0,2,2,2,0,0,0) || out[0] != 0xff224466 ||
        GdipDrawImageRect(g,src,0,0,2,2) || out[1] != 0xff224466) ExitProcess(33);
    // Exchange R/B, halve alpha, then override the default adjustment
    // with an inclusive bitmap color key.
    static const float swap[25] = {0,0,1,0,0, 0,1,0,0,0, 1,0,0,0,0,
                                   0,0,0,.5f,0, 0,0,0,0,1};
    void *attrs;
    if (GdipCreateImageAttributes(&attrs) ||
        GdipSetImageAttributesColorMatrix(attrs,0,1,swap,0,0) ||
        GdipDrawImageRectRect(g,src,-1,0,2,2,1,0,1,2,2,attrs,0,0) ||
        out[0] != 0x80664422 || out[2] != 0x80efcdab || out[1] != 0xff224466 ||
        GdipSetImageAttributesColorKeys(attrs,1,1,0x214365,0x234567) ||
        GdipDrawImageRectRectI(g,src,0,0,2,2,1,0,1,2,2,attrs,0,0) ||
        out[0] || out[2] != 0xffabcdef || pixels[1] != 0xff224466 ||
        GdipSetImageAttributesColorKeys(attrs,1,0,0,0) ||
        GdipSetImageAttributesColorMatrix(attrs,0,0,0,0,0) ||
        GdipDrawImageRectRectI(g,src,0,0,2,2,1,0,1,2,2,attrs,0,0) ||
        out[0] != 0xff224466 || GdipDisposeImageAttributes(attrs) ||
        GdipDeleteGraphics(g) || GdipDisposeImage(dst) || GdipDisposeImage(src)) ExitProcess(34);
}

API int GdipGetDC(void *, uintptr_t *);
API int GdipReleaseDC(void *, uintptr_t);
API int GdipCreateFromHDC(uintptr_t, void **);
API uintptr_t CreateCompatibleDC(uintptr_t);
API int DeleteDC(uintptr_t);
API uintptr_t SelectObject(uintptr_t, uintptr_t);
API uint32_t SetPixel(uintptr_t, int, int, uint32_t);
API uint32_t GetPixel(uintptr_t, int, int);
API uint32_t SetTextColor(uintptr_t, uint32_t);
API uint32_t GetTextColor(uintptr_t);

static void test_dc(void) {
    uintptr_t dc = 0, other = 0;
    void *g, *image;
    uint32_t pixels[] = {0x40404040, 0x80112233, 0, 0};
    if (GdipCreateBitmapFromScan0(2, 2, 8, 0x26200a, pixels, &image) ||
        GdipGetImageGraphicsContext(image, &g) || GdipGetDC(g, &dc) || !dc ||
        GdipGetDC(g, &other) != 4 || other || GdipDeleteGraphics(g) != 4 ||
        GdipSetSmoothingMode(g, 3) != 4 || GdipReleaseDC(g, dc + 1) != 2 ||
        GetPixel(dc, 1, 0) != 0x332211 || SetPixel(dc, 1, 1, 0x123456) != 0x123456 ||
        GdipReleaseDC(g, dc) || pixels[1] != 0x80112233 || pixels[3] != 0xff563412 ||
        GdipReleaseDC(g, dc) != 2 || GdipDeleteGraphics(g) || GdipDisposeImage(image))
        ExitProcess(35);
    dc = CreateCompatibleDC(0);
    uint32_t header[10] = {40, 2, (uint32_t)-2, 0x200001};
    uint32_t *bits;
    uintptr_t bmp = CreateDIBSection(dc, header, 0, &bits, 0, 0);
    if (!dc || !bmp || !SelectObject(dc, bmp) || SetTextColor(dc, 0x123456) == 0xffffffff ||
        GdipCreateFromHDC(dc, &g) || GdipGetDC(g, &other) || other != dc ||
        SetTextColor(other, 0xabcdef) != 0x123456 || GdipReleaseDC(g, other) ||
        GetTextColor(dc) != 0x123456 || GdipDeleteGraphics(g) || !DeleteDC(dc) || !DeleteObject(bmp))
        ExitProcess(36);
}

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
    test_dc();
    {
        uint32_t src[] = {0x00112233, 0x80ff0000, 0xff123456}, color;
        uintptr_t bitmap = 1;
        void *copy, *original;
        if (GdipCreateHBITMAPFromBitmap(0, &bitmap, 0) != 2 || bitmap ||
            GdipCreateBitmapFromScan0(1, 3, -4, 0x26200a, src + 2, &original) ||
            GdipCreateHBITMAPFromBitmap(original, &bitmap, 0xff0000ff) || !bitmap ||
            GdipDisposeImage(original)) ExitProcess(71);
        src[2] = 0;
        if (GdipCreateBitmapFromHBITMAP(bitmap, 0, &copy) || !DeleteObject(bitmap) ||
            GdipBitmapGetPixel(copy, 0, 0, &color) || color != 0xff123456 ||
            GdipBitmapGetPixel(copy, 0, 1, &color) || color != 0xff80007f ||
            GdipBitmapGetPixel(copy, 0, 2, &color) || color != 0xff0000ff ||
            GdipDisposeImage(copy)) ExitProcess(72);
    }
    {
        // Rows from bottom to top, premultiplied, with the alpha value of the
        // image. The expected values are those of Windows.
        uint32_t src[] = {0x68686868, 0x00686868, 0xff123456, 0x68686868};
        static const uint32_t grounds[] = {0, 0xff00ff, 0x80ff00ff}, expected[][4] = {
            {0xff123456, 0x682a2a2a, 0x682a2a2a, 0x00000000},
            {0xff123456, 0x68c12ac1, 0x68c12ac1, 0x00ff00ff},
            {0xff123456, 0x68c12ac1, 0x68c12ac1, 0x00ff00ff}};
        for (int i = 0; i < 3; i++) {
            void *original;
            uintptr_t bitmap = 0;
            struct { int type, width, height, stride; uint16_t planes, depth; const uint32_t *bits; } info = {0};
            if (GdipCreateBitmapFromScan0(2, 2, 8, 0x26200a, src, &original) ||
                GdipCreateHBITMAPFromBitmap(original, &bitmap, grounds[i]) || GdipDisposeImage(original) ||
                GetObjectA(bitmap, sizeof info, &info) != sizeof info || info.height != 2 || info.stride != 8 || !info.bits)
                ExitProcess(73);
            for (int k = 0; k < 4; k++) if (info.bits[k] != expected[i][k]) ExitProcess(74 + i);
            DeleteObject(bitmap);
        }
    }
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
        quality != 5 || GdipSetPixelOffsetMode(graphics, 4) || // whole numbers between pixels
        GdipFillEllipseI(graphics, brush, 0, 0, 1, 1) ||
        (pixel >> 24) >= 128 || (pixel >> 24) < 90 || GdipSetPixelOffsetMode(graphics, 0))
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
    uintptr_t codecs[128], *codec = codecs;
    if (GdipGetImageEncodersSize(&count, &size) || !count || size < 104 * count || size > sizeof codecs ||
        GdipGetImageEncoders(count, size - 1, codecs) != 2 || GdipGetImageEncoders(count, size, codecs))
        ExitProcess(23);
    for (unsigned i = 0; i < count && (uint32_t)*codec != 0x557cf406; ++i) codec += 13; // PNG
    if (codec == codecs + 13 * count ||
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
    bitmap_region();
    GdiplusShutdown(token);
    ExitProcess(0);
}
