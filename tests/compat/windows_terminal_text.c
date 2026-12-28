// SPDX-License-Identifier: MIT
// What a terminal such as PuTTY asks for before it draws: widths and places
// of characters, palettes, glyph numbers, and settings of a serial port.
// For PE32+. Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct { int x, y; } Point;
typedef struct { float left, width, right; } Abc;
typedef struct { unsigned bytes; void *text; unsigned *order; int *dx, *caret; char *classes; uint16_t *glyphs; unsigned count; int fit; } Placement;
API(Handle) CreateCompatibleDC(Handle);
API(Handle) CreateCompatibleBitmap(Handle, int, int);
API(Handle) CreatePalette(const void *);
API(Handle) SelectObject(Handle, Handle);
API(Handle) CreateFontA(int, int, int, int, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, const char *);
API(Handle) CreateFileW(const wchar_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
typedef struct { unsigned width, height; Point origin; int16_t dx, dy; } GlyphMetrics;
API(unsigned) GetGlyphOutlineW(Handle, unsigned, unsigned, GlyphMetrics *, unsigned, void *, const int *);
API(int) GetCharWidthI(Handle, unsigned, unsigned, const uint16_t *, int *);
API(int) GetCharABCWidthsI(Handle, unsigned, unsigned, const uint16_t *, int (*)[3]);
API(int) GetTextExtentPointI(Handle, const uint16_t *, int, Point *);
API(int) GetCharWidthA(Handle, unsigned, unsigned, int *);
API(int) GetCharABCWidthsFloatA(Handle, unsigned, unsigned, Abc *);
API(int) GetTextExtentExPointA(Handle, const char *, int, int, int *, int *, Point *);
API(int) GetTextExtentPoint32A(Handle, const char *, int, Point *);
API(unsigned) GetCharacterPlacementW(Handle, const wchar_t *, int, int, Placement *, unsigned);
API(unsigned) GetGlyphIndicesW(Handle, const wchar_t *, int, uint16_t *, unsigned);
API(unsigned) SetPaletteEntries(Handle, unsigned, unsigned, const unsigned *);
API(unsigned) GetPaletteEntries(Handle, unsigned, unsigned, unsigned *);
API(int) UpdateColors(Handle);
API(int) GetCommState(Handle, void *);
API(int) SetCommBreak(Handle);
API(int) WaitNamedPipeA(const char *, unsigned);
API(int) CloseHandle(Handle);
API(unsigned) GetLastError(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
int _fltused;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static void check_outline(Handle dc) {
    const int identity[] = {65536, 0, 0, 65536};
    const wchar_t text[] = L"iW";
    uint16_t ids[2];
    int advances[2];
    CHECK(GetGlyphIndicesW(dc, text, 2, ids, 1) == 2 && GetCharWidthI(dc, 0, 2, ids, advances));
    for (int i = 0; i < 2; ++i) {
        GlyphMetrics m;
        CHECK(GetGlyphOutlineW(dc, text[i], 0, &m, 0, NULL, identity) == 0);
        CHECK(m.dx == advances[i] && !m.dy);
        CHECK(GetGlyphOutlineW(dc, ids[i], 0x80, &m, 0, NULL, identity) == 0);
        CHECK(m.dx == advances[i] && !m.dy);
    }
}

void mainCRTStartup(void) {
    int width[95], fit = -1, extents[5];
    static Abc abc[95];
    Point all, part;
    Handle dc = CreateCompatibleDC(0), bitmap = CreateCompatibleBitmap(dc, 100, 50);
    CHECK(dc && bitmap);
    SelectObject(dc, bitmap);
    SelectObject(dc, CreateFontA(16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 1, "Courier New"));
    CHECK(GetCharWidthA(dc, ' ', '~', width) && width['i' - ' '] > 0 && width['i' - ' '] == width['W' - ' ']);
    check_outline(dc);
    // A glyph run must advance by the same cells as the original characters.
    uint16_t ids[2];
    int indexed[2], bounds[2][3];
    CHECK(GetGlyphIndicesW(dc, L"iW", 2, ids, 1) == 2 && ids[0] != ids[1]);
    CHECK(GetCharWidthI(dc, 0, 2, ids, indexed));
    CHECK(indexed[0] == width['i' - ' '] && indexed[1] == indexed[0]);
    CHECK(GetCharABCWidthsI(dc, 0, 2, ids, bounds));
    for (int i = 0; i < 2; ++i)
        CHECK(bounds[i][0] + bounds[i][1] + bounds[i][2] == indexed[i]);
    CHECK(GetTextExtentPointI(dc, ids, 2, &part) && part.x == 2 * indexed[0]);
    ids[1] = 0xffff;
    CHECK(!GetCharABCWidthsI(dc, 0, 2, ids, bounds));
    CHECK(GetCharABCWidthsFloatA(dc, ' ', '~', abc));
    for (int i = 0; i < 95; ++i) {
        float sum = abc[i].left + abc[i].width + abc[i].right;
        CHECK(sum > width[i] - 1.5f && sum < width[i] + 1.5f);
    }
    CHECK(GetTextExtentPoint32A(dc, "Hallo", 5, &all));
    CHECK(GetTextExtentExPointA(dc, "Hallo", 5, all.x, &fit, extents, &part) && fit == 5 && part.x == all.x);
    CHECK(extents[0] > 0 && extents[4] == all.x);
    CHECK(GetTextExtentExPointA(dc, "Hallo", 5, extents[2], &fit, 0, &part) && fit == 3 && part.x == all.x);
    CHECK(GetTextExtentExPointA(dc, "", 0, 10, &fit, 0, &part) && fit == 0 && !part.x);

    wchar_t text[5];
    unsigned order[5];
    int dx[5], caret[5];
    char classes[5];
    uint16_t glyphs[5], same[5];
    Placement p = {sizeof p, text, order, dx, caret, classes, glyphs, 5, 0};
    unsigned size = GetCharacterPlacementW(dc, L"Hallo", 5, 0, &p, 0);
    CHECK((size & 0xffff) == (unsigned)all.x && size >> 16 == (unsigned)all.y && p.count == 5);
    CHECK(text[4] == 'o' && order[3] == 3 && !caret[0] && caret[1] == dx[0]);
    CHECK(GetGlyphIndicesW(dc, L"Hallo", 5, same, 0) == 5);
    for (int i = 0; i < 5; ++i) CHECK(glyphs[i] == same[i]);

    CHECK(SelectObject(dc, CreateFontA(16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Inter")));
    CHECK(GetGlyphIndicesW(dc, L"iW", 2, ids, 1) == 2);
    CHECK(GetCharWidthI(dc, 0, 2, ids, indexed) && indexed[0] > 0 && indexed[0] < indexed[1]);

    check_outline(dc);
    // GGO_METRICS above the display size limit skips the bitmap.
    CHECK(SelectObject(dc, CreateFontA(-500, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 1, "Courier New")));
    check_outline(dc);

    static const struct { uint16_t version, count; unsigned color[4]; } start = {0x300, 4, {1, 2, 3, 4}};
    static const unsigned change[] = {7, 8, 9};
    unsigned colors[4];
    Handle palette = CreatePalette(&start);
    CHECK(palette && SetPaletteEntries(palette, 2, 3, change) == 2 && !SetPaletteEntries(palette, 4, 1, change));
    CHECK(GetPaletteEntries(palette, 0, 4, colors) == 4 && colors[1] == 2 && colors[2] == 7 && colors[3] == 8);
    CHECK(!WaitNamedPipeA("\\\\.\\pipe\\wxe-no-such-pipe", 1) && GetLastError() == 2);
    static unsigned settings[7] = {28};
    CHECK(UpdateColors(dc));
    CHECK(CreateFileW(L"\\\\.\\COM1", 0xc0000000, 0, 0, 3, 0, 0) == (Handle)-1);
    Handle file = CreateFileW(L"C:\\wxe-port.tmp", 0xc0000000, 0, 0, 2, 0x04000000, 0); // deleted on close
    CHECK(file != (Handle)-1 && !GetCommState(file, settings) && GetLastError() == 1 && !SetCommBreak(file) && CloseHandle(file));
    ExitProcess(0);
}
