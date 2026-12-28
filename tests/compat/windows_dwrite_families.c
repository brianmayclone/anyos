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
    CHECK(segoe != tahoma && tahoma != courier);
    CHECK(find(L"No such font") == NO_FAMILY);
    ExitProcess(0);
}
