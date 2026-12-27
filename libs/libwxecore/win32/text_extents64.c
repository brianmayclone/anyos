// SPDX-License-Identifier: MIT
// Sizes and places of single characters for PE32+, as terminals ask for them.
#include "dispatcher.h"
void *malloc(size_t);
void free(void *);
typedef struct { int x, y; } Point;
typedef struct { int left; u32 width; int right; } Abc;
typedef struct { float left, width, right; } AbcFloat;
typedef struct {
    u32 bytes;
    void *text;
    u32 *order;
    int *dx, *caret;
    char *classes;
    u16 *glyphs;
    u32 count;
    int fit;
} Placement;
_Static_assert(sizeof(Placement) == 64, "GCP_RESULTSW");
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int GetTextExtentPoint32W(uintptr_t, const u16 *, int, Point *);
int GetTextExtentExPointW(uintptr_t, const u16 *, int, int, int *, int *, Point *);
u32 GetGlyphIndicesW(uintptr_t, const u16 *, int, u16 *, u32);
int GetCharWidth32W(uintptr_t, u32, u32, int *);
int GetCharABCWidthsW(uintptr_t, u32, u32, Abc *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
int WIN(GetCharABCWidthsFloatW, 16) GetCharABCWidthsFloatW(uintptr_t dc, u32 first, u32 last, AbcFloat *out) {
    if (!out || first > last || last > 0xffff) return fail(87);
    for (u32 c = first; c <= last; ++c) {
        Abc one;
        int advance;
        if (!GetCharWidth32W(dc, c, c, &advance) || !GetCharABCWidthsW(dc, c, c, &one)) return 0;
        // The three make up the advance of the selected font. The outline
        // comes from the installed face, which may be wider.
        int ink = advance - one.left - one.right;
        if (ink < 1) one.left = one.right = 0, ink = advance;
        out[c - first] = (AbcFloat){(float)one.left, (float)ink, (float)one.right};
    }
    return 1;
}
int WIN(GetCharABCWidthsFloatA, 16) GetCharABCWidthsFloatA(uintptr_t dc, u32 first, u32 last, AbcFloat *out) {
    if (!out || first > last || last > 0xff) return fail(87);
    for (u32 c = first; c <= last; ++c) {
        char byte = (char)c;
        u16 unit;
        if (MultiByteToWideChar(0, 0, &byte, 1, &unit, 1) != 1) unit = '?';
        if (!GetCharABCWidthsFloatW(dc, unit, unit, out + (c - first))) return 0;
    }
    return 1;
}
// Counts in FIT and EXTENTS are characters of the text, which are bytes here
// except in code pages with two bytes for one character.
int WIN(GetTextExtentExPointA, 28)
GetTextExtentExPointA(uintptr_t dc, const char *s, int count, int most, int *fit, int *extents, Point *size) {
    if ((!s && count) || count < 0 || count > 65536 || !size) return fail(87);
    if (!count) return GetTextExtentExPointW(dc, L"", 0, most, fit, extents, size);
    u16 *text = malloc((size_t)count * sizeof *text);
    if (!text) return fail(8);
    int units = MultiByteToWideChar(0, 0, s, count, text, count);
    int ok = units == count || (units > 0 && !fit && !extents) ? GetTextExtentExPointW(dc, text, units, most, fit, extents, size)
                                                               : fail(50);
    free(text);
    return ok;
}
u32 WIN(GetCharacterPlacementW, 24)
GetCharacterPlacementW(uintptr_t dc, const u16 *s, int n, int most, Placement *p, u32 flags) {
    if (!s || n < 0 || !p || p->bytes < sizeof *p) return (u32)fail(87);
    int count = n < (int)p->count ? n : (int)p->count, x = 0, i = 0;
    Point size;
    if (!GetTextExtentPoint32W(dc, L"x", 1, &size)) return 0;
    int height = size.y;
    for (; i < count; ++i) {
        if (!GetTextExtentPoint32W(dc, s + i, 1, &size)) return 0;
        if (flags & 0x100000 && x + size.x > most) break; // GCP_MAXEXTENT
        if (p->text) ((u16 *)p->text)[i] = s[i];
        if (p->order) p->order[i] = (u32)i;
        if (p->dx) p->dx[i] = size.x;
        if (p->caret) p->caret[i] = x;
        if (p->classes) p->classes[i] = 1; // GCPCLASS_LATIN
        x += size.x;
    }
    // For ExtTextOut with ETO_GLYPH_INDEX
    if (p->glyphs && GetGlyphIndicesW(dc, s, i, p->glyphs, 0) != (u32)i) return 0;
    p->count = (u32)i, p->fit = i;
    return (u32)height << 16 | (x & 0xffff);
}
