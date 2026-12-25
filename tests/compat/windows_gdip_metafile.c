// SPDX-License-Identifier: MIT
// GDI+: metafiles with records of their own, regions as bytes, palettes and
// histograms.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { float x, y, w, h; } RectF;
typedef struct { INT x, y, w, h; } Box;
typedef struct { UINT count; void *data; INT stride, format; void *scan; ULONG_PTR reserved; } BitmapData;
#define F(name, ...) int WINAPI name(__VA_ARGS__);
F(GdiplusStartup, ULONG_PTR *, const void *, void *)
void WINAPI GdiplusShutdown(ULONG_PTR);
F(GdipCreateFromHDC, HDC, void **) F(GdipDeleteGraphics, void *) F(GdipDisposeImage, void *)
F(GdipGetImageGraphicsContext, void *, void **) F(GdipCreateSolidFill, DWORD, void **) F(GdipDeleteBrush, void *)
F(GdipFillRectangleI, void *, void *, INT, INT, INT, INT) F(GdipTranslateWorldTransform, void *, float, float, int)
F(GdipSaveGraphics, void *, UINT *) F(GdipRestoreGraphics, void *, UINT) F(GdipSetClipRectI, void *, INT, INT, INT, INT, int)
F(GdipRecordMetafileI, HDC, int, const Box *, int, const WCHAR *, void **) F(GdipGetHemfFromMetafile, void *, HENHMETAFILE *)
F(GdipGetMetafileHeaderFromEmf, HENHMETAFILE, void *) F(GdipGetImageType, void *, int *)
F(GdipCreateRegionRectI, const Box *, void **) F(GdipCombineRegionRectI, void *, const Box *, int) F(GdipDeleteRegion, void *)
F(GdipGetRegionDataSize, void *, UINT *) F(GdipGetRegionData, void *, BYTE *, UINT, UINT *) F(GdipCreateRegionRgnData, const BYTE *, INT, void **)
F(GdipIsEqualRegion, void *, void *, void *, BOOL *) F(GdipIsVisibleRegionPointI, void *, INT, INT, void *, BOOL *)
F(GdipCreateBitmapFromScan0, INT, INT, INT, INT, BYTE *, void **) F(GdipGetImagePaletteSize, void *, INT *)
F(GdipGetImagePalette, void *, void *, INT) F(GdipSetImagePalette, void *, const void *) F(GdipGetImagePixelFormat, void *, INT *)
F(GdipInitializePalette, void *, int, INT, BOOL, void *) F(GdipBitmapConvertFormat, void *, INT, int, int, void *, float)
F(GdipBitmapGetHistogramSize, int, UINT *) F(GdipBitmapGetHistogram, void *, int, UINT, UINT *, UINT *, UINT *, UINT *)
F(GdipBitmapGetPixel, void *, INT, INT, DWORD *)

static int failures, checks;
static void check(int ok, const char *what) {
    ++checks;
    if (ok) return;
    ++failures;
    printf("FAIL %s\n", what);
}
static int plus_records;
static int CALLBACK visit(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM data) {
    (void)dc, (void)t, (void)n, (void)data;
    plus_records += r->iType == EMR_GDICOMMENT && r->nSize >= 20 && r->dParm[1] == 0x2b464d45; // "EMF+"
    return 1;
}

static void metafile(HDC screen, int type, int plus) {
    void *image = 0, *g = 0, *brush = 0;
    Box frame = {0, 0, 100, 100};
    UINT state;
    int kind = 0;
    check(!GdipRecordMetafileI(screen, type, &frame, 2, L"test", &image) && image, "GdipRecordMetafile");
    check(!GdipGetImageType(image, &kind) && kind == 2, "its type");
    check(!GdipGetImageGraphicsContext(image, &g) && !GdipCreateSolidFill(0xffff0000, &brush), "graphics of a metafile");
    check(!GdipSaveGraphics(g, &state) && !GdipTranslateWorldTransform(g, 40, 0, 0) && !GdipSetClipRectI(g, 0, 0, 10, 100, 0), "state");
    check(!GdipFillRectangleI(g, brush, 0, 0, 30, 30) && !GdipRestoreGraphics(g, state), "a rectangle that is clipped");
    check(!GdipFillRectangleI(g, brush, 0, 50, 20, 20), "a rectangle");
    HDC dc = 0;
    GdipDeleteBrush(brush);
    check(!GdipDeleteGraphics(g), "end of the recording");
    HENHMETAFILE file = 0;
    check(!GdipGetHemfFromMetafile(image, &file) && file, "GdipGetHemfFromMetafile");
    DWORD header[64] = {0};
    check(!GdipGetMetafileHeaderFromEmf(file, header) && header[0] == (DWORD)(plus ? type : 3), "kind in the header");
    plus_records = 0;
    EnumEnhMetaFile(0, file, visit, 0, 0);
    check(plus ? plus_records > 0 : !plus_records, "records of GDI+");
    if (type != 4) { // GDI can play it
        BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 100, -100, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
        void *pixels = 0;
        dc = CreateCompatibleDC(0);
        HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &pixels, 0, 0);
        HGDIOBJ old = SelectObject(dc, bitmap);
        RECT all = {0, 0, 100, 100};
        FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
        ENHMETAHEADER head;
        GetEnhMetaFileHeader(file, sizeof head, &head);
        check(PlayEnhMetaFile(dc, file, &all), "GDI plays it");
        check(GetPixel(dc, 44, 10) == RGB(255, 0, 0) && GetPixel(dc, 10, 60) == RGB(255, 0, 0), "both rectangles are there");
        check(GetPixel(dc, 60, 10) == RGB(255, 255, 255) && GetPixel(dc, 30, 60) == RGB(255, 255, 255), "the clip holds");
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
    DeleteEnhMetaFile(file);
    check(!GdipDisposeImage(image), "GdipDisposeImage");
}

static void region(void) {
    void *one = 0, *two = 0;
    Box a = {10, 10, 50, 50}, hole = {20, 20, 10, 10};
    UINT size = 0, written = 0;
    BOOL same = 0, inside = 1;
    check(!GdipCreateRegionRectI(&a, &one) && !GdipCombineRegionRectI(one, &hole, 4), "a region with a hole");
    check(!GdipGetRegionDataSize(one, &size) && size >= 16, "GdipGetRegionDataSize");
    BYTE *data = malloc(size);
    check(GdipGetRegionData(one, data, size - 1, &written) != 0, "too little room");
    check(!GdipGetRegionData(one, data, size, &written) && written == size && *(UINT *)data == size - 8, "GdipGetRegionData");
    check(!GdipCreateRegionRgnData(data, (INT)size, &two), "GdipCreateRegionRgnData");
    HDC dc = CreateCompatibleDC(0);
    void *g = 0;
    GdipCreateFromHDC(dc, &g);
    check(!GdipIsEqualRegion(one, two, g, &same) && same, "the same region");
    check(!GdipIsVisibleRegionPointI(two, 25, 25, g, &inside) && !inside && !GdipIsVisibleRegionPointI(two, 15, 15, g, &inside) && inside, "with its hole");
    void *bad = 0;
    data[size - 1] ^= 1;
    check(GdipCreateRegionRgnData(data, (INT)size, &bad) != 0 && !bad, "damaged bytes");
    GdipDeleteGraphics(g);
    DeleteDC(dc);
    free(data);
    GdipDeleteRegion(one), GdipDeleteRegion(two);
}

static void palettes(void) {
    enum { INDEXED8 = 0x30803, ARGB = 0x26200a, RGB24 = 0x21808 };
    void *image = 0;
    INT size = 0, format = 0;
    DWORD color = 0;
    struct { UINT flags, count; DWORD entries[256]; } p = {0, 256, {0}}, q = {0, 0, {0}};
    check(!GdipInitializePalette(&p, 2, 0, 0, 0) && p.count >= 2, "the palette of black and white");
    p.count = 256;
    check(!GdipInitializePalette(&p, 3, 0, 0, 0) && p.count >= 8 && p.count <= 256, "a halftone palette");
    check(!GdipCreateBitmapFromScan0(4, 4, 0, INDEXED8, 0, &image) && !GdipGetImagePaletteSize(image, &size) && size == 8 + 256 * 4, "palette of an image");
    p.flags = 0, p.count = 256;
    for (int i = 0; i < 256; ++i) p.entries[i] = 0xff000000 | (DWORD)i * 0x10101;
    p.entries[0] = 0xff112233;
    check(!GdipSetImagePalette(image, &p) && !GdipGetImagePalette(image, &q, size) && q.count == 256 && q.entries[0] == 0xff112233, "set and get");
    GdipDisposeImage(image);

    DWORD pixels[16];
    for (int i = 0; i < 16; ++i) pixels[i] = i < 4 ? 0xffff0000 : 0xff0000ff;
    check(!GdipCreateBitmapFromScan0(4, 4, 16, ARGB, (BYTE *)pixels, &image), "an image");
    UINT entries = 0, c0[256] = {0}, c1[256] = {0}, c2[256] = {0}, c3[256] = {0};
    check(!GdipBitmapGetHistogramSize(0, &entries) && entries == 256, "GdipBitmapGetHistogramSize");
    check(!GdipBitmapGetHistogram(image, 0, 256, c0, c1, c2, c3) && c0[255] == 16 && c1[255] == 4 && c1[0] == 12 && c2[0] == 16 && c3[255] == 12, "GdipBitmapGetHistogram");
    p.count = 256;
    check(!GdipInitializePalette(&p, 1, 2, 0, image) && p.count == 2, "the best palette of two colors");
    check(!GdipBitmapConvertFormat(image, INDEXED8, 1, 1, &p, 0) && !GdipGetImagePixelFormat(image, &format) && format == INDEXED8, "GdipBitmapConvertFormat");
    check(!GdipBitmapGetPixel(image, 0, 0, &color) && color == 0xffff0000 && !GdipBitmapGetPixel(image, 3, 3, &color) && color == 0xff0000ff, "colors stay");
    GdipDisposeImage(image);
}

int main(void) {
    struct { UINT version; void *callback; BOOL a, b; } input = {1, 0, 0, 0};
    ULONG_PTR token;
    if (GdiplusStartup(&token, &input, 0)) return 2;
    HDC screen = GetDC(0);
    metafile(screen, 3, 0); // EMF
    metafile(screen, 4, 1); // EMF+
    metafile(screen, 5, 1); // both
    ReleaseDC(0, screen);
    region();
    palettes();
    GdiplusShutdown(token);
    printf("gdiplus metafile: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
