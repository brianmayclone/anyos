// SPDX-License-Identifier: MIT
// A program delivers fonts through its own loaders, as Chromium does with the
// fonts of web pages. The bytes are those of the installed fixed-width font.
// The exit code is the line of the failed check. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static const void *font_bytes;
static UINT64 font_size;
static int files; // of the next collection

static HRESULT WINAPI query(IUnknown *o, REFIID iid, void **out) { (void)iid; *out = o; return S_OK; }
static ULONG WINAPI hold(void *o) { (void)o; return 2; }

static HRESULT WINAPI fragment(IDWriteFontFileStream *o, const void **at, UINT64 from, UINT64 n, void **context) {
    (void)o;
    *context = NULL;
    if (from > font_size || n > font_size - from) return E_FAIL;
    *at = (const BYTE *)font_bytes + from;
    return S_OK;
}
static void WINAPI fragment_done(IDWriteFontFileStream *o, void *context) { (void)o; (void)context; }
static HRESULT WINAPI stream_size(IDWriteFontFileStream *o, UINT64 *n) { (void)o; *n = font_size; return S_OK; }
static HRESULT WINAPI stream_time(IDWriteFontFileStream *o, UINT64 *t) { (void)o; *t = 0; return E_NOTIMPL; }
static IDWriteFontFileStreamVtbl stream_methods = {
    (void *)query, (void *)hold, (void *)hold, fragment, fragment_done, stream_size, stream_time };
static IDWriteFontFileStream stream = {&stream_methods};

static HRESULT WINAPI open_stream(IDWriteFontFileLoader *o, const void *key, UINT32 n, IDWriteFontFileStream **out) {
    (void)o;
    CHECK(n == 4 && *(const UINT32 *)key == 7);
    *out = &stream;
    return S_OK;
}
static IDWriteFontFileLoaderVtbl loader_methods = {(void *)query, (void *)hold, (void *)hold, open_stream};
static IDWriteFontFileLoader loader = {&loader_methods}, many[40];

typedef struct { IDWriteFontFileEnumerator base; IDWriteFactory *factory; int at; } Files;
static HRESULT WINAPI next_file(IDWriteFontFileEnumerator *o, BOOL *more) {
    *more = ((Files *)o)->at++ < files;
    return S_OK;
}
static HRESULT WINAPI this_file(IDWriteFontFileEnumerator *o, IDWriteFontFile **out) {
    static const UINT32 key = 7;
    return IDWriteFactory_CreateCustomFontFileReference(((Files *)o)->factory, &key, sizeof key, &loader, out);
}
static IDWriteFontFileEnumeratorVtbl files_methods = {
    (void *)query, (void *)hold, (void *)hold, next_file, this_file };
static Files walk = {{&files_methods}, NULL, 0};
static HRESULT WINAPI open_files(IDWriteFontCollectionLoader *o, IDWriteFactory *factory, const void *key, UINT32 n,
                                 IDWriteFontFileEnumerator **out) {
    (void)o;
    CHECK(!key && !n);
    walk.factory = factory;
    walk.at = 0;
    *out = &walk.base;
    return S_OK;
}
static IDWriteFontCollectionLoaderVtbl collection_methods = {(void *)query, (void *)hold, (void *)hold, open_files};
static IDWriteFontCollectionLoader collector = {&collection_methods};

static void name_of(IDWriteLocalizedStrings *names, WCHAR out[64]) {
    CHECK(IDWriteLocalizedStrings_GetCount(names) == 1);
    CHECK(!IDWriteLocalizedStrings_GetString(names, 0, out, 64) && out[0]);
    IDWriteLocalizedStrings_Release(names);
}
static UINT32 advance(IDWriteFontFace *face, UINT32 letter) {
    DWRITE_GLYPH_METRICS glyph;
    UINT16 id = 0;
    CHECK(!IDWriteFontFace_GetGlyphIndices(face, &letter, 1, &id) && id);
    CHECK(!IDWriteFontFace_GetDesignGlyphMetrics(face, &id, 1, &glyph, FALSE));
    return glyph.advanceWidth;
}

// Every file exposes the same bytes but owns a distinct face. Matching must
// preserve the family order even when the index no longer fits in ten bits.
static void equal_ranks(IDWriteFactory *factory) {
    IDWriteFontCollection *own;
    IDWriteFontFamily *family;
    IDWriteFontList *list;
    enum { COUNT = 1025 };
    files = COUNT;
    CHECK(!IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own));
    CHECK(IDWriteFontCollection_GetFontFamilyCount(own) == 1);
    CHECK(!IDWriteFontCollection_GetFontFamily(own, 0, &family));
    CHECK(IDWriteFontFamily_GetFontCount(family) == COUNT);
    CHECK(!IDWriteFontFamily_GetMatchingFonts(family, 400, 5, DWRITE_FONT_STYLE_NORMAL, &list));
    CHECK(IDWriteFontList_GetFontCount(list) == COUNT);
    IDWriteFontFace *first = NULL;
    for (UINT32 i = 0; i < COUNT; ++i) {
        IDWriteFont *original, *matched;
        IDWriteFontFace *expected, *actual;
        CHECK(!IDWriteFontFamily_GetFont(family, i, &original));
        CHECK(!IDWriteFontList_GetFont(list, i, &matched));
        CHECK(!IDWriteFont_CreateFontFace(original, &expected));
        CHECK(!IDWriteFont_CreateFontFace(matched, &actual));
        CHECK(actual == expected);
        IDWriteFontFace_Release(actual);
        if (!i) first = expected;
        else {
            CHECK(expected != first);
            IDWriteFontFace_Release(expected);
        }
        IDWriteFont_Release(matched);
        IDWriteFont_Release(original);
    }
    IDWriteFontFace_Release(first);
    IDWriteFontList_Release(list);
    IDWriteFontFamily_Release(family);
    IDWriteFontCollection_Release(own);
}

void start(void) {
    IDWriteFactory *factory;
    IDWriteFontCollection *system, *own;
    IDWriteFontFamily *family;
    IDWriteFont *font, *same;
    IDWriteFontList *list;
    IDWriteFontFace *source, *face;
    IDWriteFontFile *file;
    IDWriteLocalizedStrings *names;
    WCHAR name[64], again[64];
    UINT32 index, n = 1;
    BOOL found;
    void *context, *inner;
    CHECK(!DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory, (IUnknown **)&factory));
    // The bytes of a font that is not the one of the user interface.
    CHECK(!IDWriteFactory_GetSystemFontCollection(factory, &system, FALSE));
    CHECK(!IDWriteFontCollection_FindFamilyName(system, L"Consolas", &index, &found) && found);
    CHECK(!IDWriteFontCollection_GetFontFamily(system, index, &family));
    CHECK(!IDWriteFontFamily_GetFont(family, 0, &font) && !IDWriteFont_CreateFontFace(font, &source));
    CHECK(!IDWriteFontFace_GetFiles(source, &n, &file) && n == 1);
    {
        IDWriteFontFileLoader *from;
        IDWriteFontFileStream *data;
        const void *key;
        CHECK(!IDWriteFontFile_GetReferenceKey(file, &key, &n) && !IDWriteFontFile_GetLoader(file, &from));
        CHECK(!IDWriteFontFileLoader_CreateStreamFromKey(from, key, n, &data));
        CHECK(!IDWriteFontFileStream_GetFileSize(data, &font_size) && font_size > 10000);
        CHECK(!IDWriteFontFileStream_ReadFileFragment(data, &font_bytes, 0, font_size, &context));
    }
    CHECK(IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own) && !own);
    CHECK(!IDWriteFactory_RegisterFontFileLoader(factory, &loader));
    CHECK(!IDWriteFactory_RegisterFontCollectionLoader(factory, &collector));
    CHECK(IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own) && !own);
    files = 1;
    CHECK(!IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own) && own != system);
    // A page keeps the loader of every font.
    for (index = 0; index < 40; ++index) {
        many[index].lpVtbl = &loader_methods;
        CHECK(!IDWriteFactory_RegisterFontFileLoader(factory, many + index));
    }

    CHECK(IDWriteFontCollection_GetFontFamilyCount(own) == 1);
    CHECK(IDWriteFontCollection_GetFontFamily(own, 1, &family) && !family);
    CHECK(!IDWriteFontCollection_GetFontFamily(own, 0, &family) && IDWriteFontFamily_GetFontCount(family) == 1);
    CHECK(!IDWriteFontFamily_GetFamilyNames(family, &names));
    name_of(names, name);
    CHECK(!IDWriteFontCollection_FindFamilyName(own, name, &index, &found) && found && !index);
    CHECK(!IDWriteFontCollection_FindFamilyName(own, L"Segoe UI", &index, &found) && !found);
    CHECK(IDWriteFontFamily_GetFont(family, 1, &font) && !font);
    CHECK(!IDWriteFontFamily_GetFont(family, 0, &font));
    CHECK(IDWriteFont_GetWeight(font) == 400 && IDWriteFont_GetStyle(font) == DWRITE_FONT_STYLE_NORMAL);
    CHECK(IDWriteFont_GetStretch(font) == DWRITE_FONT_STRETCH_NORMAL && !IDWriteFont_GetSimulations(font));
    CHECK(!IDWriteFont_CreateFontFace(font, &face) && !IDWriteFontFace_GetIndex(face));
    DWRITE_FONT_METRICS metrics, expected;
    IDWriteFont_GetMetrics(font, &metrics);
    IDWriteFontFace_GetMetrics(source, &expected);
    CHECK(metrics.designUnitsPerEm == expected.designUnitsPerEm && metrics.ascent == expected.ascent);
    CHECK(advance(face, 'i') == advance(source, 'i') && advance(face, 'W') == advance(face, 'i'));
    CHECK(!IDWriteFont_HasCharacter(font, 'A', &found) && found);
    CHECK(!IDWriteFontCollection_GetFontFromFontFace(own, face, &same));
    IDWriteFont_Release(same);
    CHECK(IDWriteFontCollection_GetFontFromFontFace(own, source, &same) == DWRITE_E_NOFONT);
    CHECK(!IDWriteFontFamily_GetFirstMatchingFont(family, 700, 5, DWRITE_FONT_STYLE_ITALIC, &same));
    CHECK(!IDWriteFont_GetInformationalStrings(same, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES, &names, &found) && found);
    name_of(names, again);
    IDWriteFont_Release(same);
    CHECK(!IDWriteFont_QueryInterface(font, &IID_IDWriteFont, &inner) && inner == font);
    IDWriteFont_Release(font);
    CHECK(IDWriteFontFamily_QueryInterface(family, &IID_IDWriteFont, &inner) == E_NOINTERFACE && !inner);
    // The parts keep what they belong to.
    IDWriteFontCollection_Release(own);
    CHECK(!IDWriteFontFamily_GetFont(family, 0, &same) && !IDWriteFont_GetFontFamily(same, &family));
    CHECK(IDWriteFontFamily_GetFontCount(family) == 1 && advance(face, 'x') == advance(source, 'x'));

    // Two files with the same family name make one family of two fonts.
    files = 2;
    CHECK(!IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own));
    CHECK(IDWriteFontCollection_GetFontFamilyCount(own) == 1);
    CHECK(!IDWriteFontCollection_GetFontFamily(own, 0, &family) && IDWriteFontFamily_GetFontCount(family) == 2);
    CHECK(!IDWriteFontFamily_GetMatchingFonts(family, 400, 5, DWRITE_FONT_STYLE_NORMAL, &list));
    CHECK(IDWriteFontList_GetFontCount(list) == 2 && !IDWriteFontList_GetFont(list, 1, &font));

    equal_ranks(factory);

    // Damaged and empty files are refused.
    files = 1;
    font_bytes = "no font, only text";
    font_size = 18;
    CHECK(IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own) && !own);
    CHECK(!IDWriteFactory_UnregisterFontCollectionLoader(factory, &collector));
    CHECK(IDWriteFactory_CreateCustomFontCollection(factory, &collector, NULL, 0, &own) == E_INVALIDARG);
    ExitProcess(0);
}
