// SPDX-License-Identifier: MIT
// Immutable IDWriteFontFace for the single installed WXE TrueType font.
typedef struct { uint32_t first, last, glyph; } DwGlyphRange;
typedef struct { uint16_t width; int16_t left, xmin, ymin, xmax, ymax; } DwGlyph;
#include "font_metrics.inc"
Handle GetCurrentObject(Handle, unsigned);
unsigned wxe_font_data(uint32_t, uint32_t, void *, unsigned);
static const Guid dw_face_id = {0x5f49804d,0x7024,0x4d43,{0xbf,0xa9,0xd2,0x59,0x84,0xf5,0x38,0x49}};
static Hr dw_face_query(Object *o, const Guid *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    if (!same(id, &unknown) && !same(id, &dw_face_id)) return NO_INTERFACE;
    return dw_return_object(o, out);
}
static uint16_t dw_glyph_index(uint32_t cp) {
    unsigned lo = 0, hi = sizeof dw_map / sizeof *dw_map;
    while (lo < hi) {
        unsigned mid = lo + (hi - lo) / 2;
        const DwGlyphRange *r = dw_map + mid;
        if (cp < r->first) hi = mid;
        else if (cp > r->last) lo = mid + 1;
        else return (uint16_t)(r->glyph + cp - r->first);
    }
    return 0;
}
static Hr dw_has_character(Object *o, uint32_t cp, int *out) {
    (void)o;
    if (!out) return POINTER;
    *out = dw_glyph_index(cp) != 0;
    return 0;
}
static uint16_t dw_glyph_count(Object *o) {
    (void)o;
    return sizeof dw_glyphs / sizeof *dw_glyphs;
}
static Hr dw_indices(Object *o, const uint32_t *chars, unsigned n, uint16_t *out) {
    (void)o;
    if (n && (!chars || !out)) return BAD_ARG;
    for (unsigned i = 0; i < n; ++i) out[i] = dw_glyph_index(chars[i]);
    return 0;
}
typedef struct { int left, advance, right, top, height, bottom, origin; } DwGlyphMetrics;
static Hr dw_design_metrics(Object *o, const uint16_t *ids, unsigned n, DwGlyphMetrics *out,
                            int sideways) {
    if (n && (!ids || !out)) return BAD_ARG;
    if (sideways) return dw_unsupported();
    for (unsigned i = 0; i < n; ++i) {
        if (ids[i] >= dw_glyph_count(o)) return BAD_ARG;
        const DwGlyph *g = dw_glyphs + ids[i];
        // The default face has no vmtx. Use the same ascent and descent
        // as GetMetrics for synthesized vertical bearings.
        out[i] = (DwGlyphMetrics){g->left, g->width, g->width - g->left - (g->xmax - g->xmin),
                                 1950 - g->ymax, 2444, 494 + g->ymin, 1950};
    }
    return 0;
}
static Hr dw_font_table(Object *o, uint32_t tag, const void **data, unsigned *length,
                        void **ctx, int *exists) {
    (void)o;
    if (!data || !length || !ctx || !exists) return BAD_ARG;
    *data = NULL;
    *ctx = NULL;
    *length = *exists = 0;
    if (!tag) return 0;
    unsigned n = wxe_font_data(tag, 0, NULL, 0);
    if (!n || n == UINT32_MAX) return 0;
    void *copy = HeapAlloc(GetProcessHeap(), 0, n);
    if (!copy) return NO_MEMORY;
    if (wxe_font_data(tag, 0, copy, n) != n) {
        HeapFree(GetProcessHeap(), 0, copy);
        return 0x88985000; // DWRITE_E_FILEFORMAT
    }
    *data = *ctx = copy;
    *length = n;
    *exists = 1;
    return 0;
}
static void dw_release_table(Object *o, void *ctx) {
    (void)o;
    if (ctx) HeapFree(GetProcessHeap(), 0, ctx);
}
static const void *const dw_face_methods[18] = {
    dw_face_query, retain, release, dw_one, dw_unsupported, dw_zero, dw_zero, dw_zero,
    dw_font_metrics, dw_glyph_count, dw_design_metrics, dw_indices, dw_font_table, dw_release_table,
    dw_unsupported, dw_unsupported, dw_unsupported, dw_unsupported
};
static Object dw_face = {dw_face_methods, 1, NULL};
static Hr dw_create_face(Object *o, void **out) {
    (void)o;
    return dw_return_object(&dw_face, out);
}
static Hr dw_face_from_dc(Object *o, Handle dc, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!GetCurrentObject(dc, 6)) return BAD_ARG;
    return dw_create_face(o, out);
}
static Hr dw_font_from_face(Object *o, Object *face, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    return face == &dw_face ? dw_return_object(&dw_regular, out) : BAD_ARG;
}
