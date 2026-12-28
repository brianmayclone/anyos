// SPDX-License-Identifier: MIT
// GDI+ font families and fonts, over the fonts of GDI.
#include "dispatcher.h"
#include "gdiplus_font.h"

void *malloc(size_t);
void free(void *);
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
int __stdcall DeleteDC(uintptr_t);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall DeleteObject(uintptr_t);
uintptr_t __stdcall GetCurrentObject(uintptr_t, u32);
int __stdcall GetObjectW(uintptr_t, int, void *);
uintptr_t __stdcall CreateFontIndirectW(const LogicalFont *);
int __stdcall GetTextFaceW(uintptr_t, int, u16 *);
int __stdcall EnumFontFamiliesExW(uintptr_t, const LogicalFont *, void *, intptr_t, u32);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int __stdcall GdipGetDpiY(const Graphics *, float *);
enum { OBJ_FONT = 6 };

int gdip_round(float value) { return (int)(value < 0 ? value - 0.5f : value + 0.5f); }

// ---- Families
static int __stdcall found(const LogicalFont *font, const void *metrics, u32 type, intptr_t out) {
    (void)metrics, (void)type;
    __builtin_memcpy((u16 *)out, font->face, sizeof font->face);
    return 0;
}
// What the mapper of GDI chooses for a font.
static int describe(LogicalFont font, FontFamily *out) {
    font.height = -16;
    font.width = font.escapement = font.orientation = 0;
    uintptr_t dc = CreateCompatibleDC(0), gdi = dc ? CreateFontIndirectW(&font) : 0;
    uintptr_t old = gdi ? SelectObject(dc, gdi) : 0;
    int ok = old && GetTextFaceW(dc, 32, out->name) > 0;
    // The design of Inter, the one family of the font service. GDI rounds its
    // metrics to pixels and has no fonts of the size of a design.
    out->em = 2048;
    out->ascent = 1984;
    out->descent = 494;
    out->spacing = 2478;
    if (old) SelectObject(dc, old);
    if (gdi) DeleteObject(gdi);
    if (dc) DeleteDC(dc);
    return ok ? OK : NO_FAMILY;
}
static int family_new(const LogicalFont *font, FontFamily **out) {
    FontFamily family = {0};
    int status = describe(*font, &family);
    if (status) return status;
    if (!(*out = malloc(sizeof **out))) return NO_MEMORY;
    **out = family;
    return OK;
}
// Families that come with every Windows. Programs use them without a second
// choice and draw nothing if one is missing. The mapper chooses for them.
// Symbol fonts are not among them, their characters have other shapes.
static int ships_with_windows(const u16 *name) {
    static const char families[] =
        "arial\0calibri\0cambria\0candara\0comic sans ms\0consolas\0constantia\0corbel\0courier new\0"
        "franklin gothic medium\0georgia\0impact\0lucida console\0lucida sans unicode\0microsoft sans serif\0"
        "palatino linotype\0segoe ui\0sylfaen\0tahoma\0times new roman\0trebuchet ms\0verdana\0";
    for (const char *f = families; *f; ++f) {
        u32 n = 0;
        while (f[n] && (name[n] >= 'A' && name[n] <= 'Z' ? name[n] + 32 : name[n]) == (u8)f[n]) ++n;
        if (!f[n] && !name[n]) return 1;
        while (f[n]) ++n;
        f += n;
    }
    return 0;
}
int WIN(GdipCreateFontFamilyFromName, 12)
GdipCreateFontFamilyFromName(const u16 *name, const void *collection, FontFamily **out) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!name || !out) return INVALID;
    *out = NULL;
    if (collection) return NO_FAMILY; // private collections stay empty
    LogicalFont font = {.weight = 400, .charset = 1};
    u32 n = 0;
    for (; n < 31 && name[n]; ++n) font.face[n] = name[n];
    if (!n || name[n]) return NO_FAMILY;
    u16 real[32] = {0};
    uintptr_t dc = CreateCompatibleDC(0);
    if (!dc) return NO_MEMORY;
    EnumFontFamiliesExW(dc, &font, found, (intptr_t)real, 0);
    DeleteDC(dc);
    return real[0] || ships_with_windows(name) ? family_new(&font, out) : NO_FAMILY;
}
static int generic(FontFamily **out, uint8_t pitch) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!out) return INVALID;
    *out = NULL;
    return family_new(&(LogicalFont){.weight = 400, .charset = 1, .pitch = pitch}, out);
}
int WIN(GdipGetGenericFontFamilySansSerif, 4) GdipGetGenericFontFamilySansSerif(FontFamily **out) { return generic(out, 0x22); }
int WIN(GdipGetGenericFontFamilySerif, 4) GdipGetGenericFontFamilySerif(FontFamily **out) { return generic(out, 0x12); }
int WIN(GdipGetGenericFontFamilyMonospace, 4) GdipGetGenericFontFamilyMonospace(FontFamily **out) { return generic(out, 0x31); }
int WIN(GdipCloneFontFamily, 8) GdipCloneFontFamily(const FontFamily *family, FontFamily **out) {
    if (!family || !out) return INVALID;
    if (!(*out = malloc(sizeof **out))) return NO_MEMORY;
    **out = *family;
    return OK;
}
int WIN(GdipDeleteFontFamily, 4) GdipDeleteFontFamily(FontFamily *family) {
    if (!family) return INVALID;
    free(family);
    return OK;
}
int WIN(GdipGetFamilyName, 12) GdipGetFamilyName(const FontFamily *family, u16 *name, u16 language) {
    (void)language; // the names are the same in every language
    if (!family) return INVALID;
    if (name) __builtin_memcpy(name, family->name, sizeof family->name);
    return OK;
}
int WIN(GdipIsStyleAvailable, 12) GdipIsStyleAvailable(const FontFamily *family, int style, int *out) {
    if (!family || !out) return INVALID;
    *out = !(style & ~15); // GDI makes the styles that a family lacks
    return OK;
}
#define DESIGN_VALUE(name, field)                                                                                      \
    int WIN(name, 12) name(const FontFamily *family, int style, u16 *out) {                                           \
        (void)style;                                                                                                   \
        if (!family || !out) return INVALID;                                                                           \
        *out = (u16)family->field;                                                                                     \
        return OK;                                                                                                     \
    }
DESIGN_VALUE(GdipGetEmHeight, em)
DESIGN_VALUE(GdipGetCellAscent, ascent)
DESIGN_VALUE(GdipGetCellDescent, descent)
DESIGN_VALUE(GdipGetLineSpacing, spacing)

// ---- Fonts
static int font_new(const Font *font, Font **out) {
    if (!(*out = malloc(sizeof **out))) return NO_MEMORY;
    **out = *font;
    return OK;
}
int WIN(GdipCreateFont, 20) GdipCreateFont(const FontFamily *family, float size, int style, int unit, Font **out) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!family || !out || !(size > 0) || style & ~15 || unit < WORLD || unit > MILLIMETER || unit == DISPLAY) return INVALID;
    return font_new(&(Font){*family, size, style, unit, 1}, out);
}
int WIN(GdipCreateFontFromLogfontW, 12) GdipCreateFontFromLogfontW(uintptr_t dc, const LogicalFont *from, Font **out) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!dc || !from || !out) return INVALID;
    *out = NULL;
    Font font = {.unit = WORLD, .charset = from->charset};
    int status = describe(*from, &font.family);
    if (status) return status;
    // A positive height is that of the cell, a negative one that of the em.
    font.size = from->height < 0 ? -(float)from->height
              : (float)(from->height ? from->height : 16) * (float)font.family.em /
                    (float)(font.family.ascent + font.family.descent);
    font.style = (from->weight >= 600 ? BOLD : 0) | (from->italic ? ITALIC : 0) | (from->underline ? UNDERLINE : 0) |
                 (from->strikeout ? STRIKEOUT : 0);
    return font_new(&font, out);
}
int WIN(GdipCreateFontFromLogfontA, 12) GdipCreateFontFromLogfontA(uintptr_t dc, const void *from, Font **out) {
    if (!from) return INVALID;
    LogicalFont font = {0};
    const u32 fixed = offsetof(LogicalFont, face);
    char face[33] = {0};
    __builtin_memcpy(&font, from, fixed);
    __builtin_memcpy(face, (const char *)from + fixed, 32);
    MultiByteToWideChar(0, 0, face, -1, font.face, 31);
    return GdipCreateFontFromLogfontW(dc, &font, out);
}
int WIN(GdipCreateFontFromDC, 8) GdipCreateFontFromDC(uintptr_t dc, Font **out) {
    LogicalFont font;
    if (!dc || !out) return INVALID;
    return GetObjectW(GetCurrentObject(dc, OBJ_FONT), sizeof font, &font) ? GdipCreateFontFromLogfontW(dc, &font, out) : INVALID;
}
int WIN(GdipCloneFont, 8) GdipCloneFont(const Font *font, Font **out) { return font && out ? font_new(font, out) : INVALID; }
int WIN(GdipDeleteFont, 4) GdipDeleteFont(Font *font) {
    if (!font) return INVALID;
    free(font);
    return OK;
}
int WIN(GdipGetFamily, 8) GdipGetFamily(const Font *font, FontFamily **out) {
    return font ? GdipCloneFontFamily(&font->family, out) : INVALID;
}
#define FONT_VALUE(name, type, field)                                                                                  \
    int WIN(name, 8) name(const Font *font, type *out) {                                                              \
        if (!font || !out) return INVALID;                                                                             \
        *out = font->field;                                                                                            \
        return OK;                                                                                                     \
    }
FONT_VALUE(GdipGetFontSize, float, size)
FONT_VALUE(GdipGetFontStyle, int, style)
FONT_VALUE(GdipGetFontUnit, int, unit)

float gdip_font_pixels(const Font *font, float dpi) {
    switch (font->unit) {
    case POINT: return font->size * dpi / 72;
    case INCH: return font->size * dpi;
    case DOCUMENT: return font->size * dpi / 300;
    case MILLIMETER: return font->size * dpi / 25.4f;
    }
    return font->size;
}
int WIN(GdipGetFontHeightGivenDPI, 12) GdipGetFontHeightGivenDPI(const Font *font, float dpi, float *out) {
    if (!font || !out) return INVALID;
    *out = gdip_font_pixels(font, dpi) * (float)font->family.spacing / (float)font->family.em;
    return OK;
}
static float resolution(const Graphics *g) {
    float dpi = 96;
    if (g) GdipGetDpiY(g, &dpi);
    return dpi;
}
// In the unit of the graphics object, or of the font without one.
int WIN(GdipGetFontHeight, 12) GdipGetFontHeight(const Font *font, const Graphics *g, float *out) {
    if (!font || !out) return INVALID;
    if (g) return GdipGetFontHeightGivenDPI(font, resolution(g), out);
    *out = font->size * (float)font->family.spacing / (float)font->family.em;
    return OK;
}
int WIN(GdipGetLogFontW, 12) GdipGetLogFontW(const Font *font, const Graphics *g, LogicalFont *out) {
    if (!font || !g || !out) return INVALID;
    *out = (LogicalFont){.height = -gdip_round(gdip_font_pixels(font, resolution(g))),
                         .weight = font->style & BOLD ? 700 : 400,
                         .italic = !!(font->style & ITALIC),
                         .underline = !!(font->style & UNDERLINE),
                         .strikeout = !!(font->style & STRIKEOUT),
                         .charset = font->charset};
    __builtin_memcpy(out->face, font->family.name, sizeof out->face);
    return OK;
}
int WIN(GdipGetLogFontA, 12) GdipGetLogFontA(const Font *font, const Graphics *g, void *out) {
    LogicalFont wide;
    if (!out) return INVALID;
    int status = GdipGetLogFontW(font, g, &wide);
    if (status) return status;
    const u32 fixed = offsetof(LogicalFont, face);
    __builtin_memset(out, 0, fixed + 32);
    __builtin_memcpy(out, &wide, fixed);
    WideCharToMultiByte(0, 0, wide.face, -1, (char *)out + fixed, 32, NULL, NULL);
    return OK;
}
uintptr_t gdip_gdi_font(const Font *font, const Graphics *g) {
    LogicalFont logical;
    static const Graphics screen;
    return GdipGetLogFontW(font, g ? g : &screen, &logical) ? 0 : CreateFontIndirectW(&logical);
}

// ---- Collections with fonts of the program. Fonts come only from the system.
enum { NOT_IMPLEMENTED = 6 }; // of GDI+
int WIN(GdipNewPrivateFontCollection, 4) GdipNewPrivateFontCollection(void **out) {
    if (!out) return INVALID;
    *out = NULL;
    return NOT_IMPLEMENTED;
}
int WIN(GdipDeletePrivateFontCollection, 4) GdipDeletePrivateFontCollection(void **collection) {
    (void)collection; // there is none
    return INVALID;
}
int WIN(GdipPrivateAddFontFile, 8) GdipPrivateAddFontFile(void *collection, const u16 *file) {
    (void)collection, (void)file;
    return INVALID;
}
int WIN(GdipPrivateAddMemoryFont, 12) GdipPrivateAddMemoryFont(void *collection, const void *data, int bytes) {
    (void)collection, (void)data, (void)bytes;
    return INVALID;
}
int WIN(GdipGetFontCollectionFamilyCount, 8) GdipGetFontCollectionFamilyCount(void *collection, int *count) {
    (void)collection;
    if (count) *count = 0;
    return INVALID;
}
int WIN(GdipGetFontCollectionFamilyList, 16)
GdipGetFontCollectionFamilyList(void *collection, int room, FontFamily **list, int *count) {
    (void)collection, (void)room, (void)list;
    if (count) *count = 0;
    return INVALID;
}
