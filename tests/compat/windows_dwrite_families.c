// SPDX-License-Identifier: MIT
// The system font collection has the families that programs look for on every
// Windows. GTK programs only use fonts of this list, by walking it and turning
// each font into a LOGFONT and back. The exit code is the line of the failed
// check. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

#define NO_FAMILY 0xffffffffu
static IDWriteFactory *factory;
static IDWriteGdiInterop *gdi;
static IDWriteFontCollection *list;

static void name_of(IDWriteLocalizedStrings *names, WCHAR out[64]) {
    UINT32 length = 0;
    CHECK(!IDWriteLocalizedStrings_GetStringLength(names, 0, &length) && length && length < 32);
    CHECK(IDWriteLocalizedStrings_GetString(names, 0, out, length) != S_OK);
    CHECK(!IDWriteLocalizedStrings_GetString(names, 0, out, length + 1) && !out[length]);
    IDWriteLocalizedStrings_Release(names);
}
static UINT32 advance(IDWriteFontFace *face, UINT32 letter, UINT16 *em) {
    DWRITE_FONT_METRICS font;
    DWRITE_GLYPH_METRICS glyph;
    UINT16 id = 0;
    IDWriteFontFace_GetMetrics(face, &font);
    CHECK(!IDWriteFontFace_GetGlyphIndices(face, &letter, 1, &id) && id);
    CHECK(!IDWriteFontFace_GetDesignGlyphMetrics(face, &id, 1, &glyph, FALSE));
    *em = font.designUnitsPerEm;
    return glyph.advanceWidth;
}
#ifdef _WIN64
#include <usp10.h>
typedef struct { UINT32 seen; int stop; } Families;
static int CALLBACK inspect(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM data) {
    Families *state = (Families *)data;
    const NEWTEXTMETRICEXW *m = (const NEWTEXTMETRICEXW *)tm;
    UINT32 index;
    BOOL found;
    CHECK(type == TRUETYPE_FONTTYPE && lf->lfCharSet == tm->tmCharSet);
    CHECK(!IDWriteFontCollection_FindFamilyName(list, lf->lfFaceName, &index, &found) && found);
    CHECK(index < 32 && !(state->seen & (1u << index)));
    state->seen |= 1u << index;
    if (lf->lfPitchAndFamily & FIXED_PITCH) {
        CHECK(!(tm->tmPitchAndFamily & TMPF_FIXED_PITCH) && m->ntmTm.ntmSizeEM == 1000);
        CHECK(tm->tmAveCharWidth == tm->tmMaxCharWidth && tm->tmAveCharWidth > 0);
    } else CHECK((tm->tmPitchAndFamily & TMPF_FIXED_PITCH) && m->ntmTm.ntmSizeEM == 2048);
    return state->stop ? 0 : 7;
}
static void enumerate(UINT32 count, UINT32 courier) {
    HDC dc = CreateCompatibleDC(NULL);
    LOGFONTW query = {.lfCharSet = DEFAULT_CHARSET};
    Families state = {0};
    CHECK(dc && count < 32);
    CHECK(EnumFontFamiliesExW(dc, &query, inspect, (LPARAM)&state, 0) == 7 && state.seen == (1u << count) - 1);
    state.seen = 0;
    CHECK(EnumFontFamiliesW(dc, NULL, inspect, (LPARAM)&state) == 7 && state.seen == (1u << count) - 1);
    state = (Families){.stop = 1};
    CHECK(!EnumFontFamiliesExW(dc, &query, inspect, (LPARAM)&state, 0) && state.seen && !(state.seen & (state.seen - 1)));
    LOGFONTW named = {.lfCharSet = ANSI_CHARSET, .lfFaceName = L"courier new"};
    state = (Families){0};
    CHECK(EnumFontFamiliesExW(dc, &named, inspect, (LPARAM)&state, 0) == 7 && state.seen == (1u << courier));
    state.seen = 0;
    CHECK(EnumFontFamiliesW(dc, named.lfFaceName, inspect, (LPARAM)&state) == 7 && state.seen == (1u << courier));
    CHECK(DeleteDC(dc));
}
// Compare all BMP ranges with the physical DirectWrite face, including gaps.
static void coverage(HDC dc, IDWriteFontFace *face) {
    static DWORD storage[4 + 0x8000 + 1];
    GLYPHSET *set = (GLYPHSET *)storage;
    DWORD size = GetFontUnicodeRanges(dc, NULL);
    CHECK(size >= 16 && size <= sizeof storage - 4 && !(size % 4));
    storage[size / 4] = 0x12345678;
    CHECK(GetFontUnicodeRanges(dc, set) == size && storage[size / 4] == 0x12345678);
    CHECK(set->cbThis == size && set->cRanges == (size - 16) / 4);
    unsigned total = 0, index = 0, end = 0;
    for (unsigned base = 0; base < 0x10000; base += 256) {
        UINT32 chars[256];
        UINT16 ids[256];
        for (unsigned j = 0; j < 256; ++j) chars[j] = base + j;
        CHECK(!IDWriteFontFace_GetGlyphIndices(face, chars, 256, ids));
        for (unsigned j = 0; j < 256; ++j) {
            if (index < set->cRanges && set->ranges[index].wcLow == chars[j]) {
                CHECK(chars[j] >= end && set->ranges[index].cGlyphs);
                end = chars[j] + set->ranges[index++].cGlyphs;
            }
            CHECK((chars[j] < end) == (ids[j] != 0));
            total += ids[j] != 0;
        }
    }
    CHECK(index == set->cRanges && end <= 0x10000 && total == set->cGlyphsSupported);
}
// The name in LOGFONT is a logical family. GDI must return the file and
// glyph numbers of the physical face selected for that family.
static void selected_face(LOGFONTW *lf, IDWriteFontFace *expected, UINT16 em) {
    lf->lfHeight = -20;
    HDC dc = CreateCompatibleDC(NULL);
    HFONT font = CreateFontIndirectW(lf);
    HGDIOBJ old = SelectObject(dc, font);
    CHECK(dc && font && old);
    coverage(dc, expected);
    unsigned char head[3] = {0, 0, 0xaa};
    CHECK(GetFontData(dc, 0x64616568, 18, head, 2) == 2 && head[2] == 0xaa);
    CHECK((head[0] << 8 | head[1]) == em);
    CHECK(GetFontData(dc, 0x64616568, 55, head, 1) == GDI_ERROR);
    CHECK(GetFontData(dc, 0x64616568, 54, head, 1) == 0);
    CHECK(GetFontData(dc, 0, 0, NULL, 0) > 54 && GetFontData(dc, 0, 0, NULL, 0) != GDI_ERROR);
    IDWriteFontFace *actual;
    CHECK(!IDWriteGdiInterop_CreateFontFaceFromHdc(gdi, dc, &actual) && actual == expected);
    IDWriteFontFace_Release(actual);
    WCHAR family[32];
    CHECK(GetTextFaceW(dc, 32, family) > 1);
    CHECK(!lstrcmpW(family, lf->lfPitchAndFamily & FIXED_PITCH ? L"JetBrains Mono NL" : L"Inter"));
    union { OUTLINETEXTMETRICW m; BYTE bytes[512]; } outline;
    DWORD length = GetOutlineTextMetricsW(dc, 0, NULL);
    CHECK(length <= sizeof outline && length >= sizeof outline.m);
    CHECK(GetOutlineTextMetricsW(dc, length, &outline.m) == length && outline.m.otmEMSquare == em);
    CHECK((ULONG_PTR)outline.m.otmpFamilyName < length);
    CHECK(!lstrcmpW((WCHAR *)(outline.bytes + (ULONG_PTR)outline.m.otmpFamilyName), family));
    const UINT32 cps[] = {'i', 'W', 0xe4, 0xdf};
    UINT16 ids[4], by_gdi[4], by_script[4];
    CHECK(!IDWriteFontFace_GetGlyphIndices(expected, cps, 4, ids));
    CHECK(GetGlyphIndicesW(dc, L"iWäß", 4, by_gdi, 1) == 4);
    SCRIPT_CACHE cache = NULL;
    CHECK(ScriptGetCMap(dc, &cache, L"iWäß", 4, 0, by_script) == S_OK);
    CHECK(SelectObject(dc, old) == font);
    CHECK(ScriptGetCMap(NULL, &cache, L"iWäß", 4, 0, by_script) == S_OK);
    for (unsigned i = 0; i < 4; ++i) CHECK(ids[i] && ids[i] == by_gdi[i] && ids[i] == by_script[i]);
    SCRIPT_ANALYSIS analysis = {0};
    SCRIPT_VISATTR attributes[4];
    WORD clusters[4];
    int count, widths[4];
    GOFFSET offsets[4];
    CHECK(ScriptShape(NULL, &cache, L"iWäß", 4, 4, &analysis, by_script, clusters, attributes, &count) == S_OK);
    CHECK(count == 4 && ScriptPlace(NULL, &cache, by_script, count, attributes, &analysis, widths, offsets, NULL) == S_OK);
    for (unsigned i = 0; i < 4; ++i) CHECK(ids[i] == by_script[i]);
    if (lf->lfPitchAndFamily & FIXED_PITCH) CHECK(widths[0] == 12 && widths[1] == 12);
    else CHECK(widths[0] < widths[1]);
    CHECK(ScriptFreeCache(&cache) == S_OK && DeleteObject(font) && DeleteDC(dc));
}
#endif
static void family_number(UINT32 i) {
    IDWriteFontFamily *family, *parent;
    IDWriteLocalizedStrings *names;
    IDWriteFont *font, *again;
    IDWriteFontFace *face;
    IDWriteFontCollection *owner;
    WCHAR name[64], other[64];
    UINT32 index = 99;
    BOOL yes = FALSE;
    LOGFONTW gdi_font;
    CHECK(!IDWriteFontCollection_GetFontFamily(list, i, &family) && IDWriteFontFamily_GetFontCount(family) == 1);
    CHECK(!IDWriteFontFamily_GetFontCollection(family, &owner) && owner == list);
    IDWriteFontCollection_Release(owner);
    CHECK(!IDWriteFontFamily_GetFamilyNames(family, &names));
    name_of(names, name);
    CHECK(!IDWriteFontCollection_FindFamilyName(list, name, &index, &yes) && yes && index == i);
    CHECK(!IDWriteFontFamily_GetFont(family, 0, &font));
    CHECK(!IDWriteFont_GetFontFamily(font, &parent) && parent == family);
    IDWriteFontFamily_Release(parent);
    CHECK(!IDWriteFont_GetInformationalStrings(font, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES, &names, &yes) && yes);
    name_of(names, other);
    CHECK(!lstrcmpW(name, other));
    CHECK(!IDWriteGdiInterop_ConvertFontToLOGFONT(gdi, font, &gdi_font, &yes) && yes && !lstrcmpW(gdi_font.lfFaceName, name));
    CHECK(!IDWriteGdiInterop_CreateFontFromLOGFONT(gdi, &gdi_font, &again) && again == font);
    IDWriteFont_Release(again);

    CHECK(!IDWriteFont_CreateFontFace(font, &face));
    UINT16 em;
    const UINT32 wide = advance(face, 'W', &em), narrow = advance(face, 'i', &em);
    if (gdi_font.lfPitchAndFamily & FIXED_PITCH) CHECK(wide == narrow && wide * 1000 == em * 600u); // as GDI draws it
    else CHECK(wide > narrow);
#ifdef _WIN64
    selected_face(&gdi_font, face, em);
#endif
    DWRITE_FONT_METRICS of_font, of_face;
    IDWriteFont_GetMetrics(font, &of_font);
    IDWriteFontFace_GetMetrics(face, &of_face);
    CHECK(of_font.designUnitsPerEm == em && of_font.ascent == of_face.ascent && of_font.descent == of_face.descent);
    CHECK(!IDWriteFont_HasCharacter(font, 0xdf, &yes) && yes);
    CHECK(!IDWriteFontCollection_GetFontFromFontFace(list, face, &again));
    IDWriteFont_Release(again);
    IDWriteFontFace_Release(face);
    IDWriteFont_Release(font);
    IDWriteFontFamily_Release(family);
}
static UINT32 find(const WCHAR *name) {
    UINT32 index = 99;
    BOOL yes = FALSE;
    CHECK(!IDWriteFontCollection_FindFamilyName(list, name, &index, &yes) && yes == (index != NO_FAMILY));
    return index;
}

void __stdcall start(void) {
    CHECK(!DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&factory));
    CHECK(!IDWriteFactory_GetGdiInterop(factory, &gdi));
    CHECK(!IDWriteFactory_GetSystemFontCollection(factory, &list, FALSE));
    const UINT32 count = IDWriteFontCollection_GetFontFamilyCount(list);
    for (UINT32 i = 0; i < count; ++i) family_number(i);
    IDWriteFontFamily *none;
    CHECK(IDWriteFontCollection_GetFontFamily(list, count, &none) != S_OK && !none);
    const UINT32 segoe = find(L"segoe ui"), tahoma = find(L"Tahoma"), courier = find(L"Courier New");
    CHECK(segoe < count);
    CHECK(tahoma < count);
    CHECK(courier < count);
#ifdef _WIN64
    enumerate(count, courier);
#endif
    CHECK(segoe != tahoma && tahoma != courier);
    CHECK(find(L"No such font") == NO_FAMILY);
    ExitProcess(0);
}
