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
API int GdipGetImageEncodersSize(U *, U *);
API int GdipGetImageEncoders(U, U, void *);
API int GdipSaveImageToFile(void *, const uint16_t *, const void *, const void *);
API int GdipLoadImageFromFile(const uint16_t *, void **);
API U GetTempPathW(U, uint16_t *);
API U GetTempFileNameW(const uint16_t *, const uint16_t *, U, uint16_t *);
API int DeleteFileW(const uint16_t *);

API void *CreateFileW(const uint16_t *, U, U, void *, U, U, void *);
API int WriteFile(void *, const void *, U, U *, void *);
API int CloseHandle(void *);
API int GdipGetImageRawFormat(void *, void *);

static void check_jpeg(const unsigned char *data, U bytes, U expected, int base) {
    uint16_t dir[260], name[260];
    U n = GetTempPathW(260, dir);
    CHECK(base, n && n < 260 && GetTempFileNameW(dir, L"jpg", 0, name));
    void *file = CreateFileW(name, 0x40000000, 0, 0, 3, 0x80, 0);
    CHECK(base + 1, file && file != (void *)-1);
    CHECK(base + 2, WriteFile(file, data, bytes, &n, 0) && n == bytes && CloseHandle(file));
    void *image = 0;
    U format[4] = {0}, color = 0;
    int status = GdipLoadImageFromFile(name, &image);
    CHECK(base + 3, DeleteFileW(name));
    if (!expected) {
        CHECK(base + 4, status == 13 && !image);
        return;
    }
    CHECK(base + 4, !status && image);
    CHECK(base + 5, !GdipGetImageRawFormat(image, format) && format[0] == 0xb96b3cae);
    for (int i = 0; i < 64; ++i)
        CHECK(base + 6, !GdipBitmapGetPixel(image, i % 8, i / 8, &color) && color == expected);
    CHECK(base + 7, !GdipDisposeImage(image));
}

static void jpeg(void) {
    // One 8x8 block per component. DC codes 00 and 01 select categories
    // zero and four. The single AC code 0 marks the end of the block.
#define ROW 64,1,1,1,1,1,1,1
#define TABLES 0xff,0xd8, 0xff,0xdb,0,67,0, ROW,ROW,ROW,ROW,ROW,ROW,ROW,ROW, \
    0xff,0xc4,0,39, 0, 0,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0, 0,4, \
    16, 1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, 0
    static const unsigned char color[] = {
        TABLES, 0xff,0xc0,0,17,8,0,8,0,8,3, 1,0x11,0, 2,0x11,0, 3,0x11,0,
        0xff,0xda,0,12,3, 1,0,2,0,3,0, 0,63,0, 0x01,0x87, 0xff,0xd9
    };
    static const unsigned char progressive[] = {
        TABLES, 0xff,0xc2,0,11,8,0,8,0,8,1,1,0x11,0,
        0xff,0xda,0,8,1,1,0,0,0,0,0x3f,
        0xff,0xda,0,8,1,1,0,1,63,0,0x7f, 0xff,0xd9
    };
#undef TABLES
#undef ROW
    // Y=128, Cb=128, Cr=128 + 8*64/8. The second image has two gray scans.
    check_jpeg(color, sizeof color, 0xffd95380, 155);
    check_jpeg(progressive, sizeof progressive, 0xff808080, 163);
    check_jpeg(color, 6, 0, 171);
}

static void roundtrip(void *image) {
    static _Alignas(8) unsigned char codecs[1024];
    uint16_t dir[260], name[260];
    U count = 0, bytes = 0;
    CHECK(119, !GdipGetImageEncodersSize(&count, &bytes) && count == 3 && bytes >= 104 * count && bytes <= sizeof codecs);
    CHECK(120, !GdipGetImageEncoders(count, bytes, codecs));
    U len = GetTempPathW(260, dir);
    CHECK(121, len && len < 260);
    for (U i = 0; i < count; ++i) {
        void *loaded = 0;
        U color = 0;
        CHECK(122, GetTempFileNameW(dir, L"gdi", 0, name));
        CHECK(123 + i * 5, !GdipSaveImageToFile(image, name, codecs + 104 * i, 0));
        CHECK(124 + i * 5, !GdipLoadImageFromFile(name, &loaded) && loaded);
        U format[4] = {0};
        CHECK(177, !GdipGetImageRawFormat(loaded, format));
        CHECK(178, format[0] == (i == 0 ? 0xb96b3cab : i == 1 ? 0xb96b3cae : 0xb96b3caf));
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < W; ++x) {
                CHECK(179, !GdipBitmapGetPixel(loaded, x, y, &color));
                if (i != 1) CHECK(180, color == pixels[y][x]);
                else {
                    CHECK(181, (color >> 24) == 255);
                    for (int shift = 0; shift < 24; shift += 8) {
                        int diff = (int)((color >> shift) & 255) - (int)((pixels[y][x] >> shift) & 255);
                        CHECK(182, diff >= -24 && diff <= 24);
                    }
                }
            }
        CHECK(126 + i * 5, !GdipDisposeImage(loaded));
        CHECK(127 + i * 5, DeleteFileW(name));
    }
}


API void *CreateCompatibleDC(void *);
API void *CreateDIBSection(void *, const U *, U, void **, void *, U);
API void *SelectObject(void *, void *);
API int DeleteObject(void *);
API int DeleteDC(void *);
API int PlayEnhMetaFile(void *, void *, const int *);
API int DeleteEnhMetaFile(void *);
API int GdipDrawImageRectI(void *, void *, int, int, int, int);
API int GdipRecordMetafileI(void *, int, const int *, int, const uint16_t *, void **);
API int GdipGetHemfFromMetafile(void *, void **);
API int GdipGetMetafileHeaderFromEmf(void *, U *);

static void metafile(void) {
    const int frame[] = {0, 0, W, H};
    const U dib[10] = {40, W, (U)-H, 1 | (32 << 16)};
    void *dc = CreateCompatibleDC(0), *bits = 0;
    CHECK(134, dc);
    void *bitmap = CreateDIBSection(dc, dib, 0, &bits, 0, 0);
    CHECK(135, bitmap && bits);
    void *old = SelectObject(dc, bitmap);
    CHECK(136, old && old != (void *)-1);
    for (int type = 3; type <= 5; ++type) {
        void *meta = 0, *g = 0, *brush = 0, *emf = 0;
        U header[64] = {0};
        CHECK(137, !GdipRecordMetafileI(dc, type, frame, 2, L"test", &meta) && meta);
        CHECK(138, !GdipGetImageGraphicsContext(meta, &g) && g);
        CHECK(139, !GdipCreateSolidFill(0xffff0000, &brush));
        CHECK(140, !GdipFillRectangleI(g, brush, 10, 10, 20, 20));
        CHECK(141, !GdipDeleteBrush(brush) && !GdipDeleteGraphics(g));
        if (type == 4) {
            void *image = 0, *target = 0;
            CHECK(149, !GdipCreateBitmapFromScan0(W, H, 4 * PITCH, ARGB32, pixels[0], &image));
            CHECK(150, !GdipGetImageGraphicsContext(image, &target));
            CHECK(151, !GdipGraphicsClear(target, 0xffffffff));
            CHECK(152, !GdipDrawImageRectI(target, meta, 0, 0, W, H));
            CHECK(153, pixels[20][20] == 0xffff0000 && pixels[20][40] == 0xffffffff);
            CHECK(154, !GdipDeleteGraphics(target) && !GdipDisposeImage(image));
        }
        CHECK(142, !GdipGetHemfFromMetafile(meta, &emf) && emf);
        CHECK(143, !GdipGetMetafileHeaderFromEmf(emf, header) && header[0] == (U)type);
        if (type != 4) { // Plain EMF and EMF+ Dual contain GDI records.
            U *dst = bits;
            for (int i = 0; i < W * H; ++i) dst[i] = 0xffffff;
            CHECK(144, PlayEnhMetaFile(dc, emf, frame));
            CHECK(145, (dst[20 * W + 20] & 0xffffff) == 0xff0000);
            CHECK(146, (dst[20 * W + 40] & 0xffffff) == 0xffffff);
        }
        CHECK(147, DeleteEnhMetaFile(emf) && !GdipDisposeImage(meta));
    }
    CHECK(148, SelectObject(dc, old) == bitmap && DeleteObject(bitmap) && DeleteDC(dc));
}

API int GdipSetInterpolationMode(void *, int);
API int GdipDrawImageRectRectI(void *, void *, int, int, int, int, int, int, int, int, int, void *, void *, void *);
API int GdipDrawImagePointsI(void *, void *, const int *, int);
API int GdipImageRotateFlip(void *, int);
API int GdipGetImageWidth(void *, U *);
API int GdipGetImageHeight(void *, U *);

static void geometry(void) {
    static const char *const order[] = {
        "ABCDEF", "DAEBFC", "FEDCBA", "CFBEAD", "CBAFED", "ADBECF", "DEFABC", "FCEBDA"
    };
    U src[2][4] = {{0xff000041,0xff000042,0xff000043,0},
                   {0xff000044,0xff000045,0xff000046,0}}, dst[4][8] = {0};
    void *a, *b, *g;
    CHECK(183, !GdipCreateBitmapFromScan0(3, 2, 16, ARGB32, *src, &a));
    CHECK(184, !GdipCreateBitmapFromScan0(6, 4, 32, ARGB32, *dst, &b));
    CHECK(185, !GdipGetImageGraphicsContext(b, &g) && !GdipSetInterpolationMode(g, 5));
    CHECK(186, !GdipDrawImageRectI(g, a, 0, 0, 6, 4));
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 8; ++x)
            CHECK(187, dst[y][x] == (x < 6 ? src[y/2][x/2] : 0));
    CHECK(188, !GdipGraphicsClear(g, 0xff000000));
    CHECK(189, !GdipDrawImageRectRectI(g, a, 1, 0, 4, 4, 1, 0, 2, 2, 2, 0, 0, 0));
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 8; ++x)
            CHECK(190, dst[y][x] == (x >= 1 && x < 5 ? src[y/2][1+(x-1)/2] : x < 6 ? 0xff000000 : 0));
    const int corners[] = {2,0, 2,3, 0,0};
    CHECK(191, !GdipGraphicsClear(g, 0xff000000) && !GdipDrawImagePointsI(g, a, corners, 3));
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 8; ++x)
            CHECK(192, dst[y][x] == (x < 2 && y < 3 ? src[1-x][y] : x < 6 ? 0xff000000 : 0));
    CHECK(193, !GdipDeleteGraphics(g) && !GdipDisposeImage(b) && !GdipDisposeImage(a));

    for (int mode = 0; mode < 8; ++mode) {
        U w, h, pixel;
        CHECK(194, !GdipCreateBitmapFromScan0(3, 2, 16, ARGB32, *src, &a));
        CHECK(195, GdipImageRotateFlip(a, 8) == 2 && !GdipImageRotateFlip(a, mode));
        CHECK(196, !GdipGetImageWidth(a, &w) && !GdipGetImageHeight(a, &h));
        CHECK(197, w == (mode & 1 ? 2 : 3) && h == 6/w);
        for (U i = 0; i < 6; ++i) {
            CHECK(198, !GdipBitmapGetPixel(a, i%w, i/w, &pixel));
            CHECK(199, pixel == (0xff000000u | (U)order[mode][i]));
        }
        CHECK(200, !GdipDisposeImage(a) && !src[0][3] && !src[1][3]);
    }
}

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
    CHECK(117, !GdipDeleteGraphics(g));
    roundtrip(image);
    CHECK(133, !GdipDisposeImage(image));
    metafile();
    jpeg();
    geometry();
    GdiplusShutdown(token);
    CHECK(118, GdipGetGenericFontFamilySansSerif(&family) == 18);
    ExitProcess(42);
}
