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
API int ReadFile(void *, void *, U, U *, void *);
API int WriteFile(void *, const void *, U, U *, void *);
API int CloseHandle(void *);
API int GdipGetImageRawFormat(void *, void *);

static void check_image(U raw, U width, const unsigned char *data, U bytes, U expected, int base) {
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
    CHECK(base + 5, !GdipGetImageRawFormat(image, format) && format[0] == 0xb96b3c00 + raw);
    for (U i = 0; i < width * width; ++i)
        CHECK(base + 6, !GdipBitmapGetPixel(image, i % width, i / width, &color) && color == expected);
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
    check_image(0xae, 8, color, sizeof color, 0xffd95380, 155);
    check_image(0xae, 8, progressive, sizeof progressive, 0xff808080, 163);
    check_image(0xae, 8, color, 6, 0, 171);
}

static void other_formats(void) {
    static const unsigned char gif[] = {
        'G','I','F','8','9','a', 1,0,1,0,128,0,0, 17,34,51, 0,0,0,
        44,0,0,0,0,1,0,1,0,0, 2,2,68,1,0,59
    };
    static const unsigned char tiff[] = {
        'I','I',42,0,8,0,0,0, 6,0,
        0,1,3,0,1,0,0,0,1,0,0,0,
        1,1,3,0,1,0,0,0,1,0,0,0,
        2,1,3,0,1,0,0,0,8,0,0,0,
        6,1,3,0,1,0,0,0,1,0,0,0,
        17,1,4,0,1,0,0,0,86,0,0,0,
        23,1,4,0,1,0,0,0,1,0,0,0,
        0,0,0,0, 119
    };
    check_image(0xb0, 1, gif, sizeof gif, 0xff112233, 201);
    check_image(0xb1, 1, tiff, sizeof tiff, 0xff777777, 209);
    check_image(0xb0, 1, gif, 6, 0, 217);
    check_image(0xb1, 1, tiff, 8, 0, 222);
}

typedef struct Stream Stream;
typedef struct {
    U (*query)(Stream *, const void *, void **);
    U (*add)(Stream *);
    U (*release)(Stream *);
    U (*read)(Stream *, void *, U, U *);
    U (*write)(Stream *, const void *, U, U *);
    U (*seek)(Stream *, int64_t, U, uint64_t *);
    U (*resize)(Stream *, uint64_t);
} StreamMethods;
struct Stream { const StreamMethods *v; };
API U CreateStreamOnHGlobal(void *, int, Stream **);
API int GdipSaveImageToStream(void *, Stream *, const void *, const void *);
API int GdipLoadImageFromStream(Stream *, void **);

static void quality(void *image, const uint16_t *name, const void *codec) {
    U value = 101;
    struct {
        U count, pad;
        unsigned char guid[16];
        U number, type;
        U *data;
    } params = {1, 0, {0xb5,0xe4,0x5b,0x1d,0x4a,0xfa,0x2d,0x45,
                      0x9c,0xdd,0x5d,0xb3,0x51,0x05,0xe7,0xeb}, 1, 4, &value};
    CHECK(227, GdipSaveImageToFile(image, name, codec, &params) == 2);
    const U levels[] = {0, 50, 75, 100}, steps[] = {255, 12, 6, 1};
    for (U i = 0; i < 4; ++i) {
        value = levels[i];
        CHECK(228, !GdipSaveImageToFile(image, name, codec, &params));
        void *file = CreateFileW(name, 0x80000000, 0, 0, 3, 0x80, 0);
        unsigned char header[89];
        U n;
        CHECK(229, file && file != (void *)-1);
        CHECK(230, ReadFile(file, header, sizeof header, &n, 0) && n == sizeof header && CloseHandle(file));
        CHECK(231, header[20] == 255 && header[21] == 219);
        for (U j = 25; j < sizeof header; ++j) CHECK(232, header[j] == steps[i]);
        Stream *stream;
        unsigned char streamed[sizeof header];
        CHECK(420, !CreateStreamOnHGlobal(0, 1, &stream));
        CHECK(421, !GdipSaveImageToStream(image, stream, codec, &params));
        CHECK(422, !stream->v->seek(stream, 0, 0, 0));
        CHECK(423, !stream->v->read(stream, streamed, sizeof streamed, &n) && n == sizeof streamed);
        for (U j = 0; j < sizeof streamed; ++j) CHECK(424, streamed[j] == header[j]);
        CHECK(425, !stream->v->release(stream));
        void *loaded;
        CHECK(233, !GdipLoadImageFromFile(name, &loaded) && !GdipDisposeImage(loaded));
    }
}

static void stream_image(void *source, const void *codec, U raw, void *file_image) {
    Stream *stream;
    void *back = 0;
    uint64_t pos;
    U n, format[4];
    unsigned char header[8];
    CHECK(1, !CreateStreamOnHGlobal(0, 1, &stream));
    CHECK(2, !GdipSaveImageToStream(source, stream, codec, 0));
    CHECK(3, !stream->v->seek(stream, 0, 1, &pos) && pos > 54);
    CHECK(4, !stream->v->seek(stream, 0, 0, 0));
    CHECK(5, !stream->v->read(stream, header, 8, &n) && n == 8);
    if (raw == 0xb96b3caf) {
        const unsigned char sig[] = {137,80,78,71,13,10,26,10};
        for (int i = 0; i < 8; ++i) CHECK(6, header[i] == sig[i]);
    } else if (raw == 0xb96b3cae) {
        CHECK(418, header[0] == 0xff && header[1] == 0xd8 && header[2] == 0xff && header[3] == 0xe0);
    } else CHECK(7, header[0] == 'B' && header[1] == 'M');
    // Loading starts at the beginning and must restore our nonzero cursor.
    CHECK(8, !GdipLoadImageFromStream(stream, &back) && back);
    CHECK(9, !stream->v->seek(stream, 0, 1, &pos) && pos == 8);
    CHECK(10, !GdipGetImageRawFormat(back, format) && format[0] == raw);
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x) {
            U color, expected;
            // The file decoder has already been checked against the source
            // with a JPEG tolerance. Stream and file results must match exactly.
            CHECK(419, !GdipBitmapGetPixel(file_image, x, y, &expected));
            CHECK(11, !GdipBitmapGetPixel(back, x, y, &color) && color == expected);
        }
    CHECK(12, !GdipDisposeImage(back));
    back = 0;
    CHECK(13, !stream->v->resize(stream, 8) && !stream->v->seek(stream, 3, 0, 0));
    CHECK(14, GdipLoadImageFromStream(stream, &back) != 0 && !back);
    CHECK(15, !stream->v->seek(stream, 0, 1, &pos) && pos == 3);
    CHECK(16, !stream->v->release(stream));
}

// Distinguish straight alpha from premultiplied bytes, including hidden
// RGB at alpha zero. Each row has an extra pixel outside the image.
static void png_alpha_stream(const void *codec) {
    U data[2][4] = {{0x00123456, 0x0180ff20, 0x7f4092ee, 0xdeadcafe},
                    {0x80eeddcc, 0xfeddaa55, 0xff102030, 0xbadbeef0}};
    Stream *stream;
    void *image, *back;
    CHECK(426, !GdipCreateBitmapFromScan0(3, 2, 16, ARGB32, *data, &image));
    CHECK(427, !CreateStreamOnHGlobal(0, 1, &stream));
    CHECK(428, !GdipSaveImageToStream(image, stream, codec, 0) && !GdipDisposeImage(image));
    CHECK(429, !GdipLoadImageFromStream(stream, &back));
    for (int y = 0; y < 2; ++y)
        for (int x = 0; x < 3; ++x) {
            U color;
            CHECK(430, !GdipBitmapGetPixel(back, x, y, &color) && color == data[y][x]);
        }
    CHECK(431, !GdipDisposeImage(back) && !stream->v->release(stream));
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
        stream_image(image, codecs + 104*i, format[0], loaded);
        CHECK(126 + i * 5, !GdipDisposeImage(loaded));
        if (i == 1) quality(image, name, codecs + 104);
        if (i == 2) png_alpha_stream(codecs + 104*i);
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
API int GdipRecordMetafileStreamI(Stream *, void *, int, const int *, int, const uint16_t *, void **);
API int GdipCreateMetafileFromStream(Stream *, void **);
API int GdipTranslateWorldTransform(void *, float, float, int);

static void stream_graphics(void *dc, U *dst, const int *frame) {
    Stream *stream;
    void *meta, *g, *other = 0, *brush, *back, *emf = 0;
    uint64_t bytes;
    U header[64] = {0};
    CHECK(400, !CreateStreamOnHGlobal(0, 1, &stream));
    CHECK(401, !GdipRecordMetafileStreamI(stream, dc, 5, frame, 2, L"stream", &meta));
    CHECK(402, !GdipGetImageGraphicsContext(meta, &g));
    CHECK(403, GdipGetImageGraphicsContext(meta, &other) == 4 && !other);
    CHECK(404, GdipGetHemfFromMetafile(meta, &emf) != 0 && !emf);
    CHECK(405, !GdipCreateSolidFill(0xff00ff00, &brush));
    CHECK(406, !GdipFillRectangleI(g, brush, 6, 8, 18, 18));
    CHECK(407, !GdipTranslateWorldTransform(g, 50, 0, 1));
    CHECK(408, !GdipFillRectangleI(g, brush, 6, 8, 18, 18) && !GdipDeleteBrush(brush));
    CHECK(409, !GdipDeleteGraphics(g) && !GdipDisposeImage(meta));
    CHECK(410, !stream->v->seek(stream, 0, 1, &bytes) && bytes > 108);
    CHECK(411, !stream->v->seek(stream, 0, 0, 0) && !GdipCreateMetafileFromStream(stream, &back));
    CHECK(412, !stream->v->release(stream));
    CHECK(413, !GdipGetHemfFromMetafile(back, &emf) && !GdipDisposeImage(back));
    CHECK(414, !GdipGetMetafileHeaderFromEmf(emf, header) && header[0] == 5 && header[1] == bytes);
    for (int i = 0; i < W * H; ++i) dst[i] = 0xffffff;
    CHECK(415, PlayEnhMetaFile(dc, emf, frame) && DeleteEnhMetaFile(emf));
    CHECK(416, (dst[16 * W + 14] & 0xffffff) == 0x00ff00 && dst[16 * W + 36] == 0xffffff);
    CHECK(417, (dst[16 * W + 64] & 0xffffff) == 0x00ff00);
}

API void *CreateDCW(const uint16_t *, const uint16_t *, void *, void *);
API int GetDeviceCaps(void *, int);
API int StartDocW(void *, const void *);
API int StartPage(void *);
API int EndPage(void *);
API int AbortDoc(void *);
API int EndDoc(void *);
API void *GetEnhMetaFileW(const uint16_t *);
API void *CreateSolidBrush(U);
API int Rectangle(void *, int, int, int, int);

static void print_page(void *target, U *dst, const int *frame) {
    uint16_t dir[260], name[260];
    U n = GetTempPathW(260, dir);
    CHECK(303, n && n < 260 && GetTempFileNameW(dir, L"emf", 0, name));
    struct { int size; const uint16_t *title, *output, *type; U flags; } info =
        {sizeof info, L"sample", name, 0, 0};
    void *dc = CreateDCW(L"WINSPOOL", L"anyOS EMF", 0, 0);
    CHECK(304, dc && GetDeviceCaps(dc, 2) == 2 && GetDeviceCaps(dc, 8) == 794);
    CHECK(305, StartPage(dc) < 0 && StartDocW(target, &info) < 0);
    CHECK(306, StartDocW(dc, &info) > 0 && StartPage(dc) > 0 && EndPage(dc) > 0);
    CHECK(307, EndDoc(dc) < 0 && !GetEnhMetaFileW(name) && DeleteFileW(name));
    CHECK(308, StartDocW(dc, &info) > 0 && StartPage(dc) > 0 && AbortDoc(dc) > 0);
    CHECK(309, !DeleteFileW(name) && StartDocW(dc, &info) > 0 && StartDocW(dc, &info) < 0);
    CHECK(310, StartPage(dc) > 0 && StartPage(dc) < 0 && EndDoc(dc) < 0);
    void *brush = CreateSolidBrush(0xff), *old = SelectObject(dc, brush);
    CHECK(311, brush && old && Rectangle(dc, 100, 100, 700, 1000));
    CHECK(312, SelectObject(dc, old) == brush && DeleteObject(brush));
    CHECK(313, EndPage(dc) > 0 && StartPage(dc) > 0 && EndDoc(dc) < 0);
    uint16_t second[260];
    unsigned len = 0;
    while (name[len]) ++len;
    CHECK(371, len + 6 < 260);
    for (unsigned i = 0; i < len; ++i) second[i] = name[i];
    for (unsigned i = 0; i <= 6; ++i) second[len+i] = L".2.emf"[i];
    brush = CreateSolidBrush(0xff00);
    old = SelectObject(dc, brush);
    CHECK(372, brush && old && Rectangle(dc, 100, 100, 700, 1000));
    CHECK(373, SelectObject(dc, old) == brush && DeleteObject(brush));
    CHECK(374, EndPage(dc) > 0 && EndDoc(dc) > 0);
    void *emf = GetEnhMetaFileW(name);
    CHECK(314, emf && DeleteFileW(name));
    for (int i = 0; i < W * H; ++i) dst[i] = 0xffffff;
    CHECK(315, PlayEnhMetaFile(target, emf, frame) && DeleteEnhMetaFile(emf));
    CHECK(316, (dst[H / 2 * W + W / 2] & 0xffffff) == 0xff0000 && dst[0] == 0xffffff);
    // Page two still exists. A collision there must leave its green
    // rectangle intact and roll back the new empty first file.
    CHECK(375, StartDocW(dc, &info) > 0 && StartPage(dc) > 0 && EndPage(dc) > 0);
    CHECK(376, StartPage(dc) > 0 && EndPage(dc) > 0 && EndDoc(dc) < 0);
    CHECK(377, !DeleteFileW(name));
    emf = GetEnhMetaFileW(second);
    CHECK(378, emf && DeleteFileW(second));
    CHECK(379, PlayEnhMetaFile(target, emf, frame) && DeleteEnhMetaFile(emf));
    CHECK(380, (dst[H / 2 * W + W / 2] & 0xffffff) == 0x00ff00);
    CHECK(381, StartDocW(dc, &info) > 0 && StartPage(dc) > 0 && EndPage(dc) > 0);
    CHECK(382, StartPage(dc) > 0 && AbortDoc(dc) > 0 && DeleteDC(dc));
    CHECK(383, !DeleteFileW(name) && !DeleteFileW(second));
}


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
    stream_graphics(dc, bits, frame);
    print_page(dc, bits, frame);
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

API int GdipMeasureString(void *, const uint16_t *, int, void *, const RectF *, void *, RectF *, int *, int *);
API int GdipCreateStringFormat(int, uint16_t, void **);
API int GdipDeleteStringFormat(void *);
API int GdipSetStringFormatAlign(void *, int);
API int GdipSetStringFormatLineAlign(void *, int);
API int GdipSetStringFormatFlags(void *, int);
API int GdipSetStringFormatTrimming(void *, int);

static void layout(void *g, void *font, void *brush) {
    void *fmt;
    int fit, lines;
    RectF page = {0, 0, W, H}, box, line;
    CHECK(234, !GdipCreateStringFormat(0, 0, &fmt));
    CHECK(235, !GdipMeasureString(g, L"Hi", -1, font, &page, fmt, &line, &fit, &lines)
               && fit == 2 && lines == 1 && line.h > 0 && line.h*2 <= H);
    RectF narrow = {0, 0, line.w + 2, H};
    CHECK(236, !GdipMeasureString(g, L"Hi Hi", -1, font, &narrow, fmt, &box, &fit, &lines)
               && fit == 5 && lines == 2 && box.h == 2*line.h);
    CHECK(237, !GdipGraphicsClear(g, 0xff000000) && !GdipDrawString(g, L"Hi Hi", -1, font, &narrow, fmt, brush));
    int rows[2] = {0};
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x)
            if (pixels[y][x] & 0xffffff) {
                CHECK(238, x < narrow.w && y < box.h);
                ++rows[y >= line.h];
            }
    CHECK(239, rows[0] > 10 && rows[0] == rows[1]);
    narrow.h = line.h;
    CHECK(240, !GdipMeasureString(g, L"Hi Hi", -1, font, &narrow, fmt, &box, &fit, &lines)
               && fit >= 2 && fit < 5 && lines == 1);
    for (int i = 2; i >= 0; --i) {
        CHECK(241, !GdipSetStringFormatAlign(fmt, i) && !GdipSetStringFormatLineAlign(fmt, i));
        CHECK(242, !GdipMeasureString(g, L"Hi", 2, font, &page, fmt, &box, &fit, &lines)
                   && box.x == i*(W-line.w)/2 && box.y == i*(H-line.h)/2);
        CHECK(243, !GdipGraphicsClear(g, 0xff000000) && !GdipDrawString(g, L"Hi", 2, font, &page, fmt, brush));
        int ink = 0;
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < PITCH; ++x) {
                if (x >= W) CHECK(244, !pixels[y][x]);
                else if (pixels[y][x] & 0xffffff) {
                    CHECK(245, x >= box.x-1 && x < box.x+box.w+1 && y >= box.y-1 && y < box.y+box.h+1);
                    ++ink;
                }
            }
        CHECK(246, ink == rows[0]);
    }
    static U reference[H][PITCH];
    CHECK(247, !GdipSetStringFormatFlags(fmt, 0x1000));
    CHECK(248, !GdipMeasureString(g, L"WW...", -1, font, &page, fmt, &box, &fit, &lines));
    page.w = box.w;
    CHECK(249, !GdipGraphicsClear(g, 0xff000000) && !GdipDrawString(g, L"WW...", -1, font, &page, fmt, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) reference[y][x] = pixels[y][x];
    CHECK(250, !GdipSetStringFormatTrimming(fmt, 3) && !GdipGraphicsClear(g, 0xff000000));
    CHECK(251, !GdipMeasureString(g, L"WWWWWWWW", -1, font, &page, fmt, &box, &fit, &lines)
               && lines == 1 && box.w <= page.w);
    CHECK(252, !GdipDrawString(g, L"WWWWWWWW", -1, font, &page, fmt, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) CHECK(253, reference[y][x] == pixels[y][x]);
    CHECK(254, !GdipDeleteStringFormat(fmt));
}

API int GdipSetPixelOffsetMode(void *, int);
API int GdipFlattenPath(void *, void *, float);
API int GdipCreatePath(int, void **);
API int GdipAddPathBezierI(void *, int, int, int, int, int, int, int, int);
API int GdipClosePathFigure(void *);
API int GdipFillPath(void *, void *, void *);
API int GdipSetClipPath(void *, void *, int);
API int GdipSetClipRectI(void *, int, int, int, int, int);
API int GdipDeletePath(void *);
API int GdipResetClip(void *);

static void curved_clip(void *g, void *brush) {
    const U white = 0xffffffff, red = 0xffff0000;
    static U mask[H][PITCH];
    void *path;
    // Sample at pixel centers, as the region rasterizer does.
    CHECK(18, !GdipSetPixelOffsetMode(g, 4));
    CHECK(20, !GdipCreatePath(0, &path));
    CHECK(21, !GdipAddPathBezierI(path, 12, 32, 36, 0, 60, 0, 84, 32));
    CHECK(22, !GdipClosePathFigure(path));
    CHECK(23, !GdipGraphicsClear(g, white) && !GdipFillPath(g, brush, path));
    // x = 12 + 72t, y = 8 + (x-48)^2/54. Allow one pixel at the
    // flattened curve, then compare the two rasterizations everywhere.
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            U pixel = mask[y][x] = pixels[y][x];
            int dx = 2*x + 1 - 96, delta = 108*(2*y + 1 - 16) - dx*dx;
            if (x >= W) CHECK(24, pixel == 0);
            else if (y >= 32 || delta < -216) CHECK(25, pixel == white);
            else if (delta > 216) CHECK(26, pixel == red);
        }
    // Match FillPath flatness for an exact edge comparison.
    CHECK(19, !GdipFlattenPath(path, 0, 0.1f));
    CHECK(27, !GdipGraphicsClear(g, white) && !GdipSetClipPath(g, path, 0));
    CHECK(28, !GdipDeletePath(path)); // the clip must own its geometry
    CHECK(29, !GdipSetClipRectI(g, 48, 0, 48, H, 1));
    CHECK(30, !GdipFillRectangleI(g, brush, 0, 0, W, H));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x)
            CHECK(31, pixels[y][x] == (x < 48 ? white : mask[y][x]));
    CHECK(34, !GdipSetPixelOffsetMode(g, 0));
    CHECK(32, !GdipResetClip(g) && !GdipFillRectangleI(g, brush, 0, 0, W, H));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x)
            CHECK(33, pixels[y][x] == (x < W ? red : 0));
}

API int GdipAddPathRectangleI(void *, int, int, int, int);
API int GdipSetPathFillMode(void *, int);
API int GdipCreateLineBrushFromRect(const RectF *, U, U, int, int, void **);
API int GdipCreatePathGradientFromPath(void *, void **);
API int GdipSetPathGradientCenterColor(void *, U);

static int near_channel(U pixel, int shift, int expected) {
    int diff = (int)((pixel >> shift) & 255) - expected;
    return diff >= -2 && diff <= 2;
}

static void winding(void *g) {
    const U white = 0xffffffff, red = 0xffff0000, blue = 0xff0000ff;
    RectF box = {8, 4, 80, 32};
    void *path, *brush;
    CHECK(35, !GdipCreatePath(0, &path) && !GdipAddPathRectangleI(path, 8, 4, 80, 32));
    CHECK(36, !GdipCreatePathGradientFromPath(path, &brush) && !GdipSetPathGradientCenterColor(brush, red));
    CHECK(37, !GdipGraphicsClear(g, white) && !GdipFillPath(g, brush, path));
    // For a rectangle the distance to the boundary along a ray gives
    // the larger of the two normalized displacements from the center.
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            U p = pixels[y][x];
            if (x >= W) CHECK(38, p == 0);
            else if (x < 8 || x >= 88 || y < 4 || y >= 36) CHECK(39, p == white);
            else {
                int dx = (x > 48 ? x-48 : 48-x)*2, dy = (y > 20 ? y-20 : 20-y)*5;
                int fade = ((dx > dy ? dx : dy)*255 + 40)/80;
                CHECK(40, (p >> 16) == 0xffff && near_channel(p, 8, fade) && near_channel(p, 0, fade));
            }
        }
    CHECK(41, !GdipDeleteBrush(brush));
    CHECK(43, !GdipAddPathRectangleI(path, 24, 12, 48, 16));
    CHECK(44, !GdipCreateLineBrushFromRect(&box, red, blue, 0, 0, &brush));
    for (int mode = 0; mode < 2; ++mode) {
        CHECK(45, !GdipSetPathFillMode(path, mode) && !GdipGraphicsClear(g, white));
        CHECK(46, !GdipFillPath(g, brush, path));
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < PITCH; ++x) {
                U p = pixels[y][x];
                int hole = !mode && x >= 24 && x < 72 && y >= 12 && y < 28;
                if (x >= W) CHECK(47, p == 0);
                else if (hole || x < 8 || x >= 88 || y < 4 || y >= 36) CHECK(48, p == white);
                else {
                    int fade = ((x-8)*255 + 40)/80;
                    CHECK(49, (p & 0xff00ff00) == 0xff000000 && near_channel(p, 16, 255-fade) && near_channel(p, 0, fade));
                }
            }
    }
    CHECK(50, !GdipDeleteBrush(brush) && !GdipDeletePath(path));
    box = (RectF){8, 8, 80, 20};
    CHECK(51, !GdipCreateLineBrushFromRect(&box, red, blue, 1, 0, &brush));
    CHECK(52, !GdipGraphicsClear(g, white) && !GdipFillRectangleI(g, brush, 8, 8, 80, 20));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            U p = pixels[y][x];
            if (x >= W) CHECK(53, p == 0);
            else if (x < 8 || x >= 88 || y < 8 || y >= 28) CHECK(54, p == white);
            else {
                int fade = ((y-8)*255 + 10)/20;
                CHECK(55, (p & 0xff00ff00) == 0xff000000 && near_channel(p, 16, 255-fade) && near_channel(p, 0, fade));
            }
        }
    CHECK(56, !GdipDeleteBrush(brush));
}

API int GdipAddPathArcI(void *, int, int, int, int, float, float);
API int GdipAddPathString(void *, const uint16_t *, int, void *, int, float, const RectF *, void *);
API int GdipAddPathStringI(void *, const uint16_t *, int, void *, int, float, const int *, void *);

static void outlines(void *g, void *font, void *family, void *brush) {
    const U white = 0xffffffff, red = 0xffff0000;
    void *path;
    CHECK(57, !GdipCreatePath(0, &path) && !GdipAddPathArcI(path, 32, 4, 32, 32, 0, 180));
    CHECK(58, !GdipClosePathFigure(path) && !GdipGraphicsClear(g, white));
    CHECK(59, !GdipFillPath(g, brush, path) && !GdipDeletePath(path));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x) {
            int r2 = (x-48)*(x-48) + (y-20)*(y-20);
            if (y < 20 || r2 > 17*17) CHECK(60, pixels[y][x] == white);
            else if (r2 < 15*15) CHECK(61, pixels[y][x] == red);
        }
    RectF box = {5, 3, 80, 32};
    int rect[] = {5, 3, 80, 32};
    static U mask[H][PITCH];
    CHECK(62, !GdipGraphicsClear(g, 0xff000000) && !GdipDrawString(g, L"BO8", 3, font, &box, 0, brush));
    int ink = 0;
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            int inside = (pixels[y][x] & 0x800000) != 0;
            ink += inside;
            mask[y][x] = x >= W ? 0 : inside ? red : white;
        }
    CHECK(63, ink > 25);
    for (int i = 0; i < 2; ++i) {
        CHECK(64, !GdipCreatePath(i, &path) && !GdipGraphicsClear(g, white));
        CHECK(65, GdipAddPathString(path, 0, 3, family, 0, 16, &box, 0) == 2);
        if (i) CHECK(66, !GdipAddPathStringI(path, L"BO8", -1, family, 0, 16, rect, 0));
        else CHECK(67, !GdipAddPathString(path, L"BO8", 3, family, 0, 16, &box, 0));
        CHECK(68, !GdipFillPath(g, brush, path) && !GdipDeletePath(path));
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < PITCH; ++x) CHECK(69, pixels[y][x] == mask[y][x]);
    }
}

API int GdipCreateMatrix(void **);
API int GdipScaleMatrix(void *, float, float, int);
API int GdipRotateMatrix(void *, float, int);
API int GdipTranslateMatrix(void *, float, float, int);
API int GdipSetWorldTransform(void *, void *);
API int GdipResetWorldTransform(void *);
API int GdipDeleteMatrix(void *);
API int GdipSetLineTransform(void *, const void *);
API int GdipSetPathGradientTransform(void *, const void *);

static void brush_matrix(void *g) {
    const U red = 0xffff0000, blue = 0xff0000ff;
    RectF box = {0, 0, 24, 16};
    void *m, *line, *path, *radial;
    CHECK(384, !GdipCreateMatrix(&m) && !GdipScaleMatrix(m, 2, 1, 1) && !GdipTranslateMatrix(m, 12, 4, 1));
    CHECK(385, !GdipCreateLineBrushFromRect(&box, red, blue, 0, 0, &line) && !GdipSetLineTransform(line, m));
    CHECK(386, !GdipCreatePath(0, &path) && !GdipAddPathRectangleI(path, 0, 0, 24, 16));
    CHECK(387, !GdipCreatePathGradientFromPath(path, &radial) && !GdipDeletePath(path));
    CHECK(388, !GdipSetPathGradientCenterColor(radial, red) && !GdipSetPathGradientTransform(radial, m));
    CHECK(389, !GdipDeleteMatrix(m) && !GdipFillRectangleI(g, line, 12, 4, 48, 16));
    for (int x = 12; x < 60; ++x) {
        int fade = ((x-12)*255 + 24)/48;
        CHECK(390, near_channel(pixels[12][x], 16, 255-fade) && near_channel(pixels[12][x], 0, fade));
    }
    CHECK(391, !GdipFillRectangleI(g, radial, 12, 4, 48, 16) && pixels[12][36] == red);
    CHECK(392, near_channel(pixels[12][48], 8, 128) && near_channel(pixels[8][36], 0, 128));
    CHECK(393, !GdipDeleteBrush(line) && !GdipDeleteBrush(radial));
}

static void text_matrix(void *g, void *font, void *brush) {
    RectF box = {2, 1, 60, 26};
    static U mask[H][PITCH];
    void *m;
    const U white = 0xffffffff;
    CHECK(394, !GdipGraphicsClear(g, white) && !GdipDrawString(g, L"BO8", 3, font, &box, 0, brush));
    int ink = 0;
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x) {
            mask[y][x] = pixels[y][x];
            ink += mask[y][x] != white;
        }
    CHECK(395, ink && !GdipCreateMatrix(&m) && !GdipTranslateMatrix(m, 21, 8, 1));
    CHECK(396, !GdipSetWorldTransform(g, m) && !GdipDeleteMatrix(m));
    CHECK(397, !GdipGraphicsClear(g, white) && !GdipDrawString(g, L"BO8", 3, font, &box, 0, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < W; ++x)
            CHECK(398, pixels[y][x] == (x < 21 || y < 8 ? white : mask[y-8][x-21]));
    CHECK(399, !GdipResetWorldTransform(g));
}

static void transformed(void *g, void *brush, void *pen) {
    U src[2][4] = {{0xff102030,0xff405060,0xff708090,0},
                   {0xff112233,0xff445566,0xff778899,0}};
    void *m, *path, *image;
    CHECK(70, !GdipCreateMatrix(&m) && !GdipScaleMatrix(m, 2, 2, 1));
    CHECK(71, !GdipRotateMatrix(m, 90, 1) && !GdipTranslateMatrix(m, 80, 4, 1));
    CHECK(72, !GdipGraphicsClear(g, 0xffffffff) && !GdipSetWorldTransform(g, m));
    CHECK(73, !GdipDeleteMatrix(m) && !GdipDrawLineI(g, pen, 2, 3, 9, 3));
    CHECK(74, !GdipCreatePath(0, &path) && !GdipAddPathRectangleI(path, 2, 8, 6, 4));
    CHECK(75, !GdipFillPath(g, brush, path) && !GdipDeletePath(path));
    CHECK(76, !GdipCreateBitmapFromScan0(3, 2, 16, ARGB32, *src, &image));
    CHECK(77, !GdipSetInterpolationMode(g, 5) && !GdipDrawImageRectI(g, image, 3, 17, 3, 2));
    CHECK(78, !GdipDisposeImage(image) && !GdipResetWorldTransform(g));
    CHECK(79, !GdipFillRectangleI(g, brush, 1, 1, 1, 1));
    // (x,y) -> (80-2y, 4+2x). A pixel-unit pen keeps its width.
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            U expected = x < W ? 0xffffffff : 0;
            if (x == 74 && y >= 8 && y <= 22) expected = 0xff0000ff;
            if (x >= 56 && x < 64 && y >= 8 && y < 20) expected = 0xffff0000;
            if (x >= 42 && x < 46 && y >= 10 && y < 16) expected = src[(45-x)/2][(y-10)/2];
            if (x == 1 && y == 1) expected = 0xffff0000;
            CHECK(80, pixels[y][x] == expected);
        }
}

API int GdipCreateRegionRectI(const int *, void **);
API int GdipCombineRegionRectI(void *, const int *, int);
API int GdipSetClipRegion(void *, void *, int);
API int GdipDeleteRegion(void *);
API int GdipCreatePathGradientI(const int *, int, int, void **);
API int GdipSetPathGradientCenterPointI(void *, const int *);
API int GdipSetPathGradientSurroundColorsWithCount(void *, const U *, int *);
API int GdipSetPathGradientFocusScales(void *, float, float);
API int GdipSetPathGradientPresetBlend(void *, const U *, const float *, int);

static void gradient_points(void *g) {
    const int points[] = {8,4, 88,4, 88,36, 8,36}, center[] = {28,20};
    const U red = 0xffff0000, green = 0xff00ff00, blue = 0xff0000ff;
    const U rim[] = {blue, green, green, blue}, stops[] = {blue, green, red};
    const float positions[] = {0, 0.5f, 1};
    void *brush;
    int count = 4;
    CHECK(357, !GdipCreatePathGradientI(points, 4, 4, &brush));
    CHECK(358, !GdipSetPathGradientCenterPointI(brush, center) && !GdipSetPathGradientCenterColor(brush, red));
    CHECK(359, !GdipSetPathGradientSurroundColorsWithCount(brush, rim, &count));
    CHECK(360, !GdipFillRectangleI(g, brush, 8, 4, 80, 32) && pixels[20][28] == red);
    // Halfway to the left, right and top. The top edge is 1/4 green.
    CHECK(361, near_channel(pixels[20][18], 16, 128) && near_channel(pixels[20][18], 0, 128));
    CHECK(362, near_channel(pixels[20][58], 16, 128) && near_channel(pixels[20][58], 8, 128));
    CHECK(363, near_channel(pixels[12][28], 8, 32) && near_channel(pixels[12][28], 0, 96));
    CHECK(364, !GdipSetPathGradientFocusScales(brush, 0.5f, 0.5f));
    CHECK(365, !GdipFillRectangleI(g, brush, 8, 4, 80, 32) && pixels[20][58] == red);
    CHECK(366, !GdipSetPathGradientFocusScales(brush, 0, 0));
    CHECK(367, !GdipSetPathGradientPresetBlend(brush, stops, positions, 3));
    CHECK(368, !GdipFillRectangleI(g, brush, 8, 4, 80, 32));
    CHECK(369, pixels[20][28] == red && pixels[20][18] == green && pixels[20][58] == green);
    CHECK(370, !GdipDeleteBrush(brush));
}

API int GdipAddPathLineI(void *, int, int, int, int);
API int GdipDrawPath(void *, void *, void *);
API int GdipSetPenWidth(void *, float);
API int GdipSetPenLineCap197819(void *, int, int, int);
API int GdipSetPenLineJoin(void *, int);
API int GdipSetPenDashStyle(void *, int);
API int GdipSetPenDashArray(void *, const float *, int);
API int GdipSetPenDashOffset(void *, float);

static void stroke_paths(void *g) {
    void *path, *pen;
    const U red = 0xffff0000, white = 0xffffffff;
    CHECK(337, !GdipCreatePen1(red, 4, 2, &pen) && !GdipCreatePath(0, &path));
    CHECK(338, !GdipAddPathLineI(path, 16, 12, 64, 12));
    const float custom[] = {2, 2};
    const char *pattern[] = {"1", "1110", "10", "111010", "11101010", "1001"};
    const int period[] = {1, 4, 2, 6, 8, 4};
    for (int i = 0; i <= 5; ++i) {
        if (i < 5) CHECK(339, !GdipSetPenDashStyle(pen, i));
        else CHECK(340, !GdipSetPenDashArray(pen, custom, 2) && !GdipSetPenDashOffset(pen, 1));
        CHECK(341, !GdipGraphicsClear(g, white) && !GdipDrawPath(g, pen, path));
        for (int k = 0; k < 12; ++k)
            CHECK(342+i, pixels[12][18+4*k] == (pattern[i][k % period[i]] == '1' ? red : white));
    }
    CHECK(348, !GdipSetPenDashStyle(pen, 0) && !GdipSetPenWidth(pen, 16));
    CHECK(349, !GdipAddPathLineI(path, 64, 12, 64, 32));
    for (int i = 0; i < 3; ++i) {
        // Flat, square and round ends. Miter, bevel and round outer corners.
        CHECK(350, !GdipSetPenLineCap197819(pen, i, i, 0) && !GdipSetPenLineJoin(pen, i));
        CHECK(351, !GdipGraphicsClear(g, white) && !GdipDrawPath(g, pen, path));
        CHECK(352, pixels[12][10] == (i ? red : white) && pixels[38][64] == (i ? red : white));
        CHECK(353, pixels[5][9] == (i == 1 ? red : white) && pixels[38][70] == (i == 1 ? red : white));
        CHECK(354, pixels[5][70] == (i == 0 ? red : white));
        CHECK(355, pixels[7][69] == (i == 1 ? white : red));
    }
    CHECK(356, !GdipDeletePath(path) && !GdipDeletePen(pen));
}

API int GdipAddPathEllipseI(void *, int, int, int, int);
API int GdipCreateRegionPath(void *, void **);
API int GdipCloneRegion(void *, void **);
API int GdipTranslateRegionI(void *, int, int);
API int GdipFillRegion(void *, void *, void *);
API int GdipIsVisiblePathPointI(void *, int, int, void *, int *);
API int GdipIsVisibleRegionPointI(void *, int, int, void *, int *);
API int GdipIsVisibleRegionPoint(void *, float, float, void *, int *);
API int GdipIsVisibleRegionRectI(void *, int, int, int, int, void *, int *);
API int GdipIsVisibleRegionRect(void *, float, float, float, float, void *, int *);
API int GdipIsVisiblePointI(void *, int, int, int *);
API int GdipIsVisibleRectI(void *, int, int, int, int, int *);

static void path_region(void *g, void *brush) {
    void *path, *region, *copy;
    int hit;
    // Alternate fill leaves the small central ellipse empty.
    CHECK(317, !GdipCreatePath(0, &path) && !GdipAddPathEllipseI(path, 8, 4, 64, 32));
    CHECK(318, !GdipAddPathEllipseI(path, 32, 12, 16, 16));
    CHECK(319, !GdipIsVisiblePathPointI(path, 16, 20, g, &hit) && hit);
    CHECK(320, !GdipIsVisiblePathPointI(path, 40, 20, g, &hit) && !hit);
    CHECK(321, !GdipCreateRegionPath(path, &region) && !GdipDeletePath(path));
    CHECK(322, !GdipCloneRegion(region, &copy) && !GdipTranslateRegionI(copy, 12, 0));
    CHECK(323, !GdipIsVisibleRegionPointI(region, 16, 20, 0, &hit) && hit);
    CHECK(324, !GdipIsVisibleRegionPointI(copy, 16, 20, g, &hit) && !hit);
    CHECK(325, !GdipIsVisibleRegionPoint(region, 8.5f, 4.5f, g, &hit) && !hit);
    CHECK(326, !GdipIsVisibleRegionRectI(region, 38, 18, 4, 4, g, &hit) && !hit);
    CHECK(327, !GdipIsVisibleRegionRect(region, 3.5f, 18, 8, 4, 0, &hit) && hit);
    CHECK(328, !GdipDeleteRegion(region) && !GdipGraphicsClear(g, 0xffffffff));
    CHECK(329, !GdipFillRegion(g, brush, copy));
    CHECK(330, pixels[20][28] == 0xffff0000 && pixels[20][52] == 0xffffffff);
    CHECK(331, !GdipSetClipRegion(g, copy, 0) && !GdipDeleteRegion(copy));
    CHECK(332, !GdipIsVisibleRectI(g, 16, 18, 8, 4, &hit) && hit);
    CHECK(333, !GdipIsVisibleRectI(g, 50, 18, 4, 4, &hit) && !hit);
    for (int y = 1; y < H; y += 3)
        for (int x = 1; x < W; x += 3) {
            CHECK(334, !GdipIsVisiblePointI(g, x, y, &hit));
            CHECK(335, !!hit == (pixels[y][x] == 0xffff0000));
        }
    CHECK(336, !GdipResetClip(g));
}

API int GdipCreateImageAttributes(void **);
API int GdipSetImageAttributesColorMatrix(void *, U, int, const float *, const float *, U);
API int GdipDisposeImageAttributes(void *);

static void region_colors(void *g, void *brush) {
    CHECK(97, !GdipGraphicsClear(g, 0xffffffff));
    const int first[] = {7, 3, 43, 21}, second[] = {29, 11, 54, 25};
    const int modes[] = {2, 1, 4}; // union, intersection, exclusion
    for (int i = 0; i < 3; ++i) {
        void *r;
        CHECK(81, !GdipCreateRegionRectI(first, &r));
        CHECK(82, !GdipCombineRegionRectI(r, second, modes[i]));
        CHECK(83, !GdipSetClipRegion(g, r, 0) && !GdipDeleteRegion(r));
        CHECK(84, !GdipFillRectangleI(g, brush, 0, 0, W, H));
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < PITCH; ++x) {
                int a = x >= 7 && x < 50 && y >= 3 && y < 24;
                int b = x >= 29 && x < 83 && y >= 11 && y < 36;
                int in = i == 0 ? a || b : i == 1 ? a && b : a && !b;
                CHECK(85+i, pixels[y][x] == (x >= W ? 0 : in ? 0xffff0000 : 0xffffffff));
            }
        CHECK(88, !GdipResetClip(g) && !GdipGraphicsClear(g, 0xffffffff));
    }

    // R' = B, G' = R, B' = 255-G. Distinct channels catch transposition.
    static const float matrix[25] = {
        0,1,0,0,0, 0,0,-1,0,0, 1,0,0,0,0, 0,0,0,1,0, 0,0,1,0,1
    };
    U src[2][4] = {{0xff102030,0xff00ff80,0xff000000,0},
                   {0xff123456,0xffaabbcc,0xffffffff,0}};
    void *a, *image;
    CHECK(89, !GdipCreateBitmapFromScan0(3, 2, 16, ARGB32, *src, &image));
    CHECK(90, !GdipCreateImageAttributes(&a) && !GdipSetInterpolationMode(g, 5));
    CHECK(91, GdipSetImageAttributesColorMatrix(a, 1, 1, 0, 0, 0) == 2);
    for (int enabled = 1; enabled >= 0; --enabled) {
        CHECK(92, !GdipSetImageAttributesColorMatrix(a, 1, enabled, enabled ? matrix : 0, 0, 0));
        CHECK(93, !GdipDrawImageRectRectI(g, image, 8, 6, 12, 8, 0, 0, 3, 2, 2, a, 0, 0));
        for (int y = 0; y < H; ++y)
            for (int x = 0; x < PITCH; ++x) {
                U expected = x >= W ? 0 : 0xffffffff;
                if (x >= 8 && x < 20 && y >= 6 && y < 14) {
                    U c = src[(y-6)/4][(x-8)/4];
                    expected = enabled ? 0xff000000 | ((c & 255) << 16) | ((c >> 8) & 0xff00)
                                         | (255 - ((c >> 8) & 255)) : c;
                }
                CHECK(94+enabled, pixels[y][x] == expected);
            }
    }
    CHECK(96, !GdipDisposeImageAttributes(a) && !GdipDisposeImage(image));
}

API int GdipNewPrivateFontCollection(void **);
API int GdipDeletePrivateFontCollection(void **);
API int GdipPrivateAddFontFile(void *, const uint16_t *);
API int GdipPrivateAddMemoryFont(void *, const void *, int);
API int GdipGetFontCollectionFamilyCount(void *, int *);
API int GdipGetFontCollectionFamilyList(void *, int, void **, int *);
API int GdipCreateFontFamilyFromName(const uint16_t *, const void *, void **);
API int GdipGetFamilyName(void *, uint16_t *, uint16_t);
API int GdipGetEmHeight(void *, int, uint16_t *);
API int GdipGetCellAscent(void *, int, uint16_t *);
API int GdipGetCellDescent(void *, int, uint16_t *);
API int GdipGetLineSpacing(void *, int, uint16_t *);

API int GdipGetPointCount(void *, int *);
API int GdipGetPathTypes(void *, unsigned char *, int);
API int GdipCloneFont(void *, void **);
static void private_wrap(void *g, void *font, void *brush) {
    // At 12 px each glyph advances 7.2 px. Fit five in the 37 px box.
    RectF box = {4, 1, 37, 36}, measured;
    static U mask[H][PITCH];
    int fit, lines;
    void *fmt;
    CHECK(287, !GdipCreateStringFormat(0, 0, &fmt) && !GdipSetStringFormatAlign(fmt, 1));
    CHECK(288, !GdipMeasureString(g, L"BO8 BO8", -1, font, &box, fmt, &measured, &fit, &lines));
    CHECK(289, fit == 7 && lines == 2 && measured.w > 21.59f && measured.w < 21.61f);
    CHECK(290, !GdipGraphicsClear(g, 0xffffffff) && !GdipDrawString(g, L"BO8 BO8", -1, font, &box, fmt, brush));
    int upper = 0, lower = 0;
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            mask[y][x] = pixels[y][x];
            if (pixels[y][x] == 0xffff0000) {
                if (y < 17) ++upper;
                else ++lower;
            }
        }
    CHECK(291, upper && lower && !GdipGraphicsClear(g, 0xffffffff));
    CHECK(292, !GdipDrawString(g, L"BO8\r\nBO8", -1, font, &box, fmt, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) CHECK(293, mask[y][x] == pixels[y][x]);
    CHECK(294, !GdipSetStringFormatFlags(fmt, 0x1000) && !GdipSetStringFormatTrimming(fmt, 3));
    CHECK(295, !GdipMeasureString(g, L"BO8BO8", -1, font, &box, fmt, &measured, &fit, &lines));
    CHECK(296, fit == 2 && lines == 1 && measured.w > 35.99f && measured.w < 36.01f);
    CHECK(297, !GdipGraphicsClear(g, 0xffffffff) && !GdipDrawString(g, L"BO8BO8", -1, font, &box, fmt, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) mask[y][x] = pixels[y][x];
    CHECK(298, !GdipGraphicsClear(g, 0xffffffff) && !GdipDrawString(g, L"BO...", -1, font, &box, fmt, brush));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) CHECK(299, mask[y][x] == pixels[y][x]);
    CHECK(300, !GdipDeleteStringFormat(fmt));
}

static void private_fonts(void) {
    static unsigned char data[512*1024];
    const uint16_t *file = L"C:\\test\\private.ttf";
    void *c, *family, *listed, *font;
    int count;
    U n;
    CHECK(98, !GdipNewPrivateFontCollection(&c));
    CHECK(99, !GdipGetFontCollectionFamilyCount(c, &count) && !count);
    CHECK(100, !GdipPrivateAddFontFile(c, file));
    CHECK(256, !GdipGetFontCollectionFamilyList(c, 1, &listed, &count) && count == 1);
    CHECK(257, !GdipDeletePrivateFontCollection(&c) && !c);
    uint16_t name[32], value;
    CHECK(258, !GdipGetFamilyName(listed, name, 0));
    for (int i = 0; i <= 17; ++i) CHECK(259, name[i] == L"JetBrains Mono NL"[i]);
    CHECK(260, !GdipDeleteFontFamily(listed));
    void *f = CreateFileW(file, 0x80000000, 0, 0, 3, 0x80, 0);
    CHECK(261, f && f != (void *)-1 && ReadFile(f, data, sizeof data, &n, 0) && CloseHandle(f));
    CHECK(262, !GdipNewPrivateFontCollection(&c) && GdipPrivateAddMemoryFont(c, data, 12) == 16);
    CHECK(263, !GdipPrivateAddMemoryFont(c, data, n) && !GdipPrivateAddMemoryFont(c, data, n));
    for (U i = 0; i < n; ++i) data[i] = 0;
    CHECK(264, !GdipGetFontCollectionFamilyCount(c, &count) && count == 1);
    CHECK(265, GdipCreateFontFamilyFromName(L"Arial", c, &family) == 14 && !family);
    CHECK(266, !GdipCreateFontFamilyFromName(L"jetbrains mono nl", c, &family));
    CHECK(267, !GdipDeletePrivateFontCollection(&c) && !c);
    CHECK(268, !GdipGetEmHeight(family, 0, &value) && value == 1000);
    CHECK(269, !GdipGetCellAscent(family, 0, &value) && value == 1020);
    CHECK(270, !GdipGetCellDescent(family, 0, &value) && value == 300);
    CHECK(271, !GdipGetLineSpacing(family, 0, &value) && value == 1320);
    void *path, *copy, *image, *g, *brush;
    RectF box = {4, 2, 88, 38}, measured;
    void *small;
    CHECK(301, !GdipCreateFont(family, 12, 0, 2, &small));
    CHECK(272, !GdipCreateFont(family, 27, 0, 2, &font) && !GdipCloneFont(font, &copy));
    CHECK(273, !GdipDeleteFont(font) && !GdipCreatePath(1, &path));
    CHECK(274, !GdipAddPathString(path, L"BO8", 3, family, 0, 27, &box, 0) && !GdipDeleteFontFamily(family));
    unsigned char types[1024];
    CHECK(275, !GdipGetPointCount(path, &count) && count > 0 && count <= 1024);
    CHECK(276, !GdipGetPathTypes(path, types, count));
    int closed = 0, curves = 0;
    for (int i = 0; i < count; ++i) {
        closed += !!(types[i] & 128);
        curves += (types[i] & 7) == 3;
    }
    // JetBrains Mono NL has 3, 2 and 3 contours, each glyph advances 600/1000 em.
    CHECK(277, closed == 8 && curves > 0 && curves % 3 == 0);
    CHECK(278, !GdipCreateBitmapFromScan0(W, H, 4*PITCH, ARGB32, *pixels, &image));
    CHECK(279, !GdipGetImageGraphicsContext(image, &g) && !GdipCreateSolidFill(0xffff0000, &brush));
    CHECK(280, !GdipMeasureString(g, L"BO8", -1, copy, &box, 0, &measured, 0, 0));
    CHECK(281, measured.w > 48.59f && measured.w < 48.61f && measured.h > 35.63f && measured.h < 35.65f);
    CHECK(282, !GdipGraphicsClear(g, 0xffffffff) && !GdipDrawString(g, L"BO8", 3, copy, &box, 0, brush));
    CHECK(283, !GdipDeleteFont(copy));
    static U mask[H][PITCH];
    int ink = 0;
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) {
            mask[y][x] = pixels[y][x];
            ink += mask[y][x] == 0xffff0000;
        }
    CHECK(284, ink > 100 && !GdipGraphicsClear(g, 0xffffffff) && !GdipFillPath(g, brush, path));
    for (int y = 0; y < H; ++y)
        for (int x = 0; x < PITCH; ++x) CHECK(285, mask[y][x] == pixels[y][x]);
    text_matrix(g, small, brush);
    private_wrap(g, small, brush);
    CHECK(302, !GdipDeleteFont(small));
    CHECK(286, !GdipDeletePath(path) && !GdipDeleteBrush(brush) && !GdipDeleteGraphics(g) && !GdipDisposeImage(image));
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

    curved_clip(g, brush);
    winding(g);
    transformed(g, brush, pen);
    stroke_paths(g);
    gradient_points(g);
    path_region(g, brush);
    region_colors(g, brush);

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
    brush_matrix(g);
    text_matrix(g, font, brush);
    outlines(g, font, family, brush);
    layout(g, font, brush);
    CHECK(115, !GdipDeleteFont(font) && !GdipDeleteFontFamily(family));
    CHECK(116, !GdipDeletePen(pen) && !GdipDeleteBrush(brush));
    CHECK(117, !GdipDeleteGraphics(g));
    roundtrip(image);
    CHECK(133, !GdipDisposeImage(image));
    metafile();
    jpeg();
    geometry();
    other_formats();
    private_fonts();
    GdiplusShutdown(token);
    CHECK(118, GdipGetGenericFontFamilySansSerif(&family) == 18);
    ExitProcess(42);
}
