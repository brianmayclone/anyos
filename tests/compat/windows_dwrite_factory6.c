// SPDX-License-Identifier: MIT
// IDWriteFactory4 to 6 as Qt 6 uses them: the collection for the typographic
// family model, its families, their fonts and a face. Every method that does
// nothing yet has to say so and leave the stack alone. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ABSENT(x) CHECK((x) == E_NOTIMPL)

static void families(IDWriteFactory6 *f, DWRITE_FONT_FAMILY_MODEL model) {
    IDWriteFontCollection2 *c = NULL;
    IDWriteFontFamily2 *family = NULL;
    CHECK(!IDWriteFactory6_GetSystemFontCollection(f, FALSE, model, &c) && c);
    CHECK(IDWriteFontCollection2_GetFontFamilyModel(c) == model && IDWriteFontCollection2_GetFontFamilyCount(c));
    CHECK(!IDWriteFontCollection2_GetFontFamily(c, 0, &family) && family);
    void *same;
    CHECK(!IDWriteFontCollection2_QueryInterface(c, &IID_IDWriteFontCollection2, &same) && same == c);
    IDWriteFontCollection2_Release((IDWriteFontCollection2 *)same);
    IDWriteLocalizedStrings *names;
    WCHAR name[64], found[64];
    UINT32 index, length;
    BOOL exists;
    CHECK(!IDWriteFontFamily2_GetFamilyNames(family, &names) && !IDWriteLocalizedStrings_GetString(names, 0, name, 64) && name[0]);
    IDWriteLocalizedStrings_Release(names);
    CHECK(!IDWriteFontCollection2_FindFamilyName(c, name, &index, &exists) && exists && !index);

    IDWriteFontList *list;
    IDWriteFont *font;
    IDWriteFont3 *font3;
    IDWriteFontFace *face;
    CHECK(IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)family, 0, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &list) == E_INVALIDARG && !list);
    CHECK(!IDWriteFontFamily_GetMatchingFonts((IDWriteFontFamily *)family, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, &list) && list);
    CHECK(IDWriteFontList_GetFontCount(list) == IDWriteFontFamily2_GetFontCount(family));
    CHECK(!IDWriteFontList_GetFont(list, 0, &font) && !IDWriteFont_QueryInterface(font, &IID_IDWriteFont2, (void **)&font3));
    IDWriteFont3_Release(font3);
    CHECK(!IDWriteFontFamily1_GetFont((IDWriteFontFamily1 *)family, 0, &font3) && IDWriteFont3_GetWeight(font3) == DWRITE_FONT_WEIGHT_REGULAR);
    CHECK(!IDWriteFont_GetInformationalStrings(font, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES, &names, &exists) && exists);
    CHECK(!IDWriteLocalizedStrings_GetStringLength(names, 0, &length) && length && length < 64);
    CHECK(!IDWriteLocalizedStrings_GetString(names, 0, found, 64) && found[length] == 0 && found[0] == name[0]);
    CHECK(!IDWriteFont_CreateFontFace(font, &face) && face);
    UINT32 letter = 'A';
    UINT16 glyph = 0;
    CHECK(!IDWriteFontFace_GetGlyphIndices(face, &letter, 1, &glyph) && glyph);

    IDWriteFontList2 *list2;
    IDWriteFontSet1 *set;
    DWRITE_FONT_AXIS_VALUE axis = {0, 400};
    ABSENT(IDWriteFontCollection2_GetMatchingFonts(c, name, &axis, 1, &list2));
    ABSENT(IDWriteFontCollection2_GetFontSet(c, &set));
    ABSENT(IDWriteFontFamily2_GetMatchingFonts(family, &axis, 1, &list2));
    ABSENT(IDWriteFontFamily2_GetFontSet(family, &set));
    IDWriteFontFace_Release(face);
    IDWriteFont_Release(font);
    IDWriteFontList_Release(list);
    IDWriteLocalizedStrings_Release(names);
    IDWriteFont3_Release(font3);
    IDWriteFontFamily2_Release(family);
    IDWriteFontCollection2_Release(c);
}
static void container(IDWriteFactory6 *f) {
    CHECK(IDWriteFactory6_AnalyzeContainerType(f, "wOFF", 4) == DWRITE_CONTAINER_TYPE_WOFF);
    CHECK(IDWriteFactory6_AnalyzeContainerType(f, "wOF2", 4) == DWRITE_CONTAINER_TYPE_WOFF2);
    CHECK(IDWriteFactory6_AnalyzeContainerType(f, "\0\1\0\0", 4) == DWRITE_CONTAINER_TYPE_UNKNOWN);
    CHECK(IDWriteFactory6_AnalyzeContainerType(f, "wOF", 3) == DWRITE_CONTAINER_TYPE_UNKNOWN);
}
static void absent(IDWriteFactory6 *f) {
    void *out;
    D2D1_POINT_2F at = {0, 0}, origin;
    DWRITE_GLYPH_RUN run = {0};
    DWRITE_FONT_AXIS_VALUE axis = {0, 400};
    ABSENT(IDWriteFactory4_ComputeGlyphOrigins_((IDWriteFactory4 *)f, &run, at, &origin));
    ABSENT(IDWriteFactory4_ComputeGlyphOrigins((IDWriteFactory4 *)f, &run, DWRITE_MEASURING_MODE_NATURAL, at, NULL, &origin));
    ABSENT(IDWriteFactory5_CreateFontSetBuilder((IDWriteFactory5 *)f, (IDWriteFontSetBuilder1 **)&out));
    ABSENT(IDWriteFactory5_CreateInMemoryFontFileLoader((IDWriteFactory5 *)f, (IDWriteInMemoryFontFileLoader **)&out));
    ABSENT(IDWriteFactory5_CreateHttpFontFileLoader((IDWriteFactory5 *)f, NULL, NULL, (IDWriteRemoteFontFileLoader **)&out));
    ABSENT(IDWriteFactory5_UnpackFontFile((IDWriteFactory5 *)f, DWRITE_CONTAINER_TYPE_WOFF, "wOFF", 4, (IDWriteFontFileStream **)&out));
    ABSENT(IDWriteFactory6_CreateFontFaceReference(f, NULL, 0, DWRITE_FONT_SIMULATIONS_NONE, &axis, 1, (IDWriteFontFaceReference1 **)&out));
    ABSENT(IDWriteFactory6_CreateFontResource(f, NULL, 0, (IDWriteFontResource **)&out));
    ABSENT(IDWriteFactory6_GetSystemFontSet(f, FALSE, (IDWriteFontSet1 **)&out));
    ABSENT(IDWriteFactory6_CreateFontSetBuilder(f, (IDWriteFontSetBuilder2 **)&out));
    ABSENT(IDWriteFactory6_CreateTextFormat(f, L"Inter", NULL, &axis, 1, 12, L"en-us", (IDWriteTextFormat3 **)&out));
}
void start(void) {
    const IID *versions[] = {&IID_IDWriteFactory4, &IID_IDWriteFactory5, &IID_IDWriteFactory6};
    IUnknown *any;
    IDWriteFactory6 *f;
    for (int i = 0; i < 3; ++i) {
        CHECK(!DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, versions[i], &any) && any);
        CHECK(!IUnknown_QueryInterface(any, &IID_IDWriteFactory6, (void **)&f) && f);
        IUnknown_Release(any);
        IDWriteFactory6_Release(f);
    }
    CHECK(!DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory6, (IUnknown **)&f) && f);
    families(f, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC);
    families(f, DWRITE_FONT_FAMILY_MODEL_WEIGHT_STRETCH_STYLE);
    IDWriteFontCollection2 *none = (void *)f;
    CHECK(IDWriteFactory6_GetSystemFontCollection(f, FALSE, (DWRITE_FONT_FAMILY_MODEL)2, &none) == E_INVALIDARG && !none);
    IDWriteFontSet *set;
    CHECK(!IDWriteFactory3_GetSystemFontSet((IDWriteFactory3 *)f, &set) && set);
    CHECK(!IDWriteFactory6_CreateFontCollectionFromFontSet(f, set, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC, &none) && none);
    IDWriteFontCollection2_Release(none);
    IDWriteFontSet_Release(set);
    container(f);
    absent(f);
    IDWriteFactory6_Release(f);
    ExitProcess(0);
}
