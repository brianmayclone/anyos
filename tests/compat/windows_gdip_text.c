// SPDX-License-Identifier: MIT
// GDI+ font families, fonts, text formats, measuring and drawing.
#include <stdint.h>
int _fltused;
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { float x, y, w, h; } RectF;
typedef struct { int height, width, escapement, orientation, weight; uint8_t attr[8]; uint16_t face[32]; } LogFont;
API(int) GdiplusStartup(uintptr_t *, const uint32_t *, void *);
API(int) GdipCreateFontFamilyFromName(const uint16_t *, void *, void **);
API(int) GdipGetGenericFontFamilySansSerif(void **);
API(int) GdipDeleteFontFamily(void *);
API(int) GdipGetFamilyName(void *, uint16_t *, uint16_t);
API(int) GdipGetEmHeight(void *, int, uint16_t *);
API(int) GdipGetLineSpacing(void *, int, uint16_t *);
API(int) GdipCreateFont(void *, float, int, int, void **);
API(int) GdipCreateFontFromLogfontW(uintptr_t, const LogFont *, void **);
API(int) GdipGetLogFontW(void *, void *, LogFont *);
API(int) GdipGetFamily(void *, void **);
API(int) GdipGetFontSize(void *, float *);
API(int) GdipGetFontStyle(void *, int *);
API(int) GdipGetFontHeightGivenDPI(void *, float, float *);
API(int) GdipDeleteFont(void *);
API(int) GdipCreateStringFormat(int, uint16_t, void **);
API(int) GdipStringFormatGetGenericTypographic(void **);
API(int) GdipSetStringFormatAlign(void *, int);
API(int) GdipGetStringFormatAlign(void *, int *);
API(int) GdipDeleteStringFormat(void *);
API(int) GdipSetStringFormatMeasurableCharacterRanges(void *, int, const int (*)[2]);
API(int) GdipGetStringFormatMeasurableCharacterRangeCount(void *, int *);
API(int) GdipMeasureCharacterRanges(void *, const uint16_t *, int, void *, const RectF *, void *, int, void **);
API(int) GdipCreateRegion(void **);
API(int) GdipGetRegionBounds(void *, void *, RectF *);
API(int) GdipDeleteRegion(void *);
API(int) GdipMeasureString(void *, const uint16_t *, int, void *, const RectF *, void *, RectF *, int *, int *);
API(int) GdipDrawString(void *, const uint16_t *, int, void *, const RectF *, void *, void *);
API(int) GdipCreateFromHDC(uintptr_t, void **);
API(int) GdipDeleteGraphics(void *);
API(int) GdipCreateSolidFill(uint32_t, void **);
API(uintptr_t) CreateCompatibleDC(uintptr_t);
API(uintptr_t) CreateDIBSection(uintptr_t, const void *, unsigned, void **, uintptr_t, unsigned);
API(uintptr_t) SelectObject(uintptr_t, uintptr_t);
API(int) GdiFlush(void);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { W = 200, H = 60 };

static int inked(const uint32_t *p, int from, int to) { // red pixels in some columns
    int n = 0;
    for (int y = 0; y < H; ++y)
        for (int x = from; x < to; ++x) n += (p[y * W + x] >> 16 & 255) > 128;
    return n;
}
void mainCRTStartup(void) {
    void *family = 0, *other = 0, *font = 0, *half = 0, *g = 0, *format = 0, *tight = 0, *brush = 0, *bits = 0;
    uint32_t input[6] = {1};
    uintptr_t token;
    uint16_t name[32], em, spacing;
    CHECK(GdipGetGenericFontFamilySansSerif(&family) == 18);
    CHECK(!GdiplusStartup(&token, input, 0));
    CHECK(GdipCreateFontFamilyFromName(L"No such family", 0, &family) == 14 && !family);
    // A family of every Windows is there, whatever the font service has.
    CHECK(!GdipCreateFontFamilyFromName(L"Palatino Linotype", 0, &family) && family && !GdipDeleteFontFamily(family));
    family = 0;
    CHECK(!GdipGetGenericFontFamilySansSerif(&family) && !GdipGetFamilyName(family, name, 0) && name[0]);
    CHECK(!GdipCreateFontFamilyFromName(name, 0, &other) && !GdipDeleteFontFamily(other));
    CHECK(!GdipGetEmHeight(family, 0, &em) && !GdipGetLineSpacing(family, 0, &spacing) && em >= 1000 && spacing > em);

    uintptr_t dc = CreateCompatibleDC(0);
    int header[10] = {40, W, -H, 0x200001};
    SelectObject(dc, CreateDIBSection(dc, header, 0, &bits, 0, 0));
    CHECK(bits && !GdipCreateFromHDC(dc, &g));

    // Points become pixels at the resolution of the target.
    LogFont log;
    float size, height;
    int style, align;
    CHECK(GdipCreateFont(family, 0, 0, 3, &font) == 2 && GdipCreateFont(family, 9, 0, 1, &font) == 2);
    CHECK(!GdipCreateFont(family, 9, 1 | 4, 3, &font) && !GdipGetLogFontW(font, g, &log));
    CHECK(log.height == -12 && log.weight == 700 && !log.attr[0] && log.attr[1] == 1 && log.face[0] == name[0]);
    CHECK(!GdipDeleteFont(font) && !GdipCreateFontFromLogfontW(dc, &log, &font));
    CHECK(!GdipGetFontSize(font, &size) && size == 12 && !GdipGetFontStyle(font, &style) && style == 5);
    CHECK(!GdipGetFontHeightGivenDPI(font, 96, &height) && height > 12 && height < 20);
    CHECK(!GdipGetFamily(font, &other) && !GdipDeleteFontFamily(other) && !GdipDeleteFont(font));

    CHECK(!GdipCreateFont(family, 16, 0, 2, &font) && !GdipCreateFont(family, 8, 0, 2, &half));
    CHECK(!GdipCreateStringFormat(0, 0, &format) && !GdipStringFormatGetGenericTypographic(&tight));
    RectF all = {0, 0, 0, 0}, page = {0, 0, W, H}, a, b, c;
    int fitted, lines;
    CHECK(!GdipMeasureString(g, L"Hello world", -1, font, &all, format, &a, &fitted, &lines) && fitted == 11 && lines == 1);
    CHECK(!GdipMeasureString(g, L"Hello world", 11, half, &all, format, &b, 0, 0) && b.w < a.w && b.h < a.h);
    CHECK(!GdipMeasureString(g, L"Hello world", 11, font, &all, tight, &b, 0, 0) && b.w < a.w && b.h == a.h);
    RectF narrow = {0, 0, a.w * 0.7f, 0}, flat = {0, 0, a.w * 0.7f, a.h};
    CHECK(!GdipMeasureString(g, L"Hello world", 11, font, &narrow, format, &c, &fitted, &lines) && lines == 2 && fitted == 11);
    CHECK(c.h > a.h && c.w < a.w);
    CHECK(!GdipMeasureString(g, L"Hello world", 11, font, &flat, format, &c, &fitted, &lines) && lines == 1 && fitted < 11 && fitted >= 5);
    // Where some of the characters are, also across two lines.
    const int ranges[3][2] = {{0, 5}, {6, 5}, {0, 11}};
    void *regions[3];
    for (int i = 0; i < 3; ++i) CHECK(!GdipCreateRegion(regions + i));
    CHECK(GdipSetStringFormatMeasurableCharacterRanges(format, 33, ranges) == 11);
    CHECK(!GdipSetStringFormatMeasurableCharacterRanges(format, 3, ranges));
    CHECK(!GdipGetStringFormatMeasurableCharacterRangeCount(format, &lines) && lines == 3);
    CHECK(GdipMeasureCharacterRanges(g, L"Hello world", 11, font, &page, format, 2, regions) == 2);
    CHECK(!GdipMeasureCharacterRanges(g, L"Hello world", 11, font, &page, format, 3, regions));
    CHECK(!GdipGetRegionBounds(regions[0], g, &b) && !GdipGetRegionBounds(regions[1], g, &c));
    CHECK(b.x > 0 && b.w > 10 && b.y == 0 && b.h == a.h && c.x > b.x + b.w && c.x + c.w < a.w);
    CHECK(!GdipMeasureCharacterRanges(g, L"Hello world", 11, font, &narrow, format, 3, regions));
    CHECK(!GdipGetRegionBounds(regions[1], g, &c) && c.y == a.h && c.x == b.x);
    CHECK(!GdipGetRegionBounds(regions[2], g, &c) && c.y == 0 && c.h == 2 * a.h);
    for (int i = 0; i < 3; ++i) CHECK(!GdipDeleteRegion(regions[i]));
    CHECK(GdipSetStringFormatAlign(format, 3) == 2 && !GdipSetStringFormatAlign(format, 2));
    CHECK(!GdipGetStringFormatAlign(format, &align) && align == 2);

    CHECK(!GdipCreateSolidFill(0xffff0000, &brush));
    CHECK(!GdipDrawString(g, L"Hi", 2, font, &page, tight, brush) && GdiFlush());
    CHECK(inked(bits, 0, 40) > 10 && !inked(bits, 40, W));
    CHECK(!GdipDrawString(g, L"Hi", 2, font, &page, format, brush) && GdiFlush());
    CHECK(inked(bits, W - 40, W) > 10 && !inked(bits, 40, W - 40));
    CHECK(!GdipDeleteStringFormat(format) && !GdipDeleteStringFormat(tight) && !GdipDeleteFontFamily(family));
    CHECK(!GdipDeleteGraphics(g));
    ExitProcess(0);
}
