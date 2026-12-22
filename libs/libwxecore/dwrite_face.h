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
// GDI and DirectWrite expose the same installed face. Keep its cmap and
// design metrics in this translation unit instead of duplicating the tables.
int wxe_font_height(Handle);
__declspec(dllexport) unsigned GetGlyphIndicesW(Handle dc, const uint16_t *text,
                                                int count, uint16_t *out, unsigned flags) {
    if (!GetCurrentObject(dc, 6) || !text || !out || count < 0 || (flags & ~1u))
        return UINT32_MAX;
    for (int i = 0; i < count; ++i) {
        uint16_t id = dw_glyph_index(text[i]);
        out[i] = !id && flags ? 0xffff : id;
    }
    return count;
}
typedef struct { int a; unsigned b; int c; } GdiABC;
static int glyph_pixels(int units, int em) {
    int64_t n = (int64_t)units * em;
    return (int)((n + (n < 0 ? -1024 : 1024)) / 2048);
}
static int glyph_widths(Handle dc, unsigned first, unsigned count, const uint16_t *ids,
                        GdiABC *out, int characters) {
    Handle font = GetCurrentObject(dc, 6);
    if (!font || !out || !count) return 0;
    int em = wxe_font_height(font);
    if (em <= 0) return 0;
    unsigned limit = dw_glyph_count(NULL);
    if (!characters && !ids && (first >= limit || count > limit - first)) return 0;
    for (unsigned i = 0; i < count; ++i) {
        unsigned id = characters ? dw_glyph_index(first + i) : ids ? ids[i] : first + i;
        if (id >= limit) return 0;
        const DwGlyph *g = dw_glyphs + id;
        int left = glyph_pixels(g->left, em);
        int width = glyph_pixels(g->xmax - g->xmin, em);
        // Round the full advance just once so repeated glyphs do not drift.
        out[i] = (GdiABC){left, width, glyph_pixels(g->width, em) - left - width};
    }
    return 1;
}
__declspec(dllexport) int GetCharABCWidthsW(Handle dc, unsigned first, unsigned last, GdiABC *out) {
    if (last > 0xffff || first > last) return 0;
    return glyph_widths(dc, first, last - first + 1, NULL, out, 1);
}
__declspec(dllexport) int GetCharABCWidthsI(Handle dc, unsigned first, unsigned count,
                                            const uint16_t *ids, GdiABC *out) {
    return glyph_widths(dc, first, count, ids, out, 0);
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
                                 1984 - g->ymax, 2478, 494 + g->ymin, 1984};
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
// DirectWrite reports these metrics in design units. Fit to the transformed
// device grid first, then convert back using the same em and DPI factors.
static Hr dw_grid(float em, float dpi, const Matrix *m, float *x, float *y) {
    if (!(em > 0 && dpi > 0)) return BAD_ARG;
    float sx = 1, sy = 1;
    if (m) {
        if (m->b || m->c) return UNSUPPORTED;
        sx = __builtin_fabsf(m->a);
        sy = __builtin_fabsf(m->d);
    }
    *x = sx * em * dpi;
    *y = sy * em * dpi;
    if (!(*x >= 1 && *x <= 65536 && *y >= 1 && *y <= 65536)) return BAD_ARG;
    return 0;
}
static int dw_snap(int value, float pixels) {
    float dev = value * pixels / 2048;
    int integral = (int)(dev + (dev < 0 ? -.5f : .5f));
    float units = integral * 2048.f / pixels;
    return (int)(units + (units < 0 ? -.5f : .5f));
}
static Hr dw_gdi_metrics(Object *o, float em, float dpi, const Matrix *m, int16_t *out) {
    if (!out) return BAD_ARG;
    float x, y;
    Hr hr = dw_grid(em, dpi, m, &x, &y);
    if (hr) return hr;
    dw_font_metrics(o, out);
    for (unsigned i = 1; i < 10; ++i) {
        int value = dw_snap(out[i], y);
        if (!value && (i == 7 || i == 9)) value = (int)(2048.f / y + .5f);
        out[i] = value;
    }
    return 0;
}
static Hr dw_gdi_glyphs(Object *o, float em, float dpi, const Matrix *m, int natural,
                        const uint16_t *ids, unsigned n, DwGlyphMetrics *out, int sideways) {
    float x, y;
    Hr hr = dw_grid(em, dpi, m, &x, &y);
    if (hr) return hr;
    hr = dw_design_metrics(o, ids, n, out, sideways);
    if (hr) return hr;
    for (unsigned i = 0; i < n; ++i) {
        DwGlyphMetrics *g = out + i;
        if (!natural) {
            int edge = dw_snap(g->advance - g->right, x);
            g->advance = dw_snap(g->advance, x);
            g->left = dw_snap(g->left, x);
            g->right = g->advance - edge;
        }
        int ascent = dw_snap(g->origin, y), descent = dw_snap(g->height - g->origin, y);
        g->top = ascent - dw_snap(g->origin - g->top, y);
        g->bottom = descent - dw_snap(g->height - g->origin - g->bottom, y);
        g->height = ascent + descent;
        g->origin = ascent;
    }
    return 0;
}
#include "dwrite_file.h"
#include "dwrite_outline.h"
static const void *const dw_face_methods[18] = {
    dw_face_query, retain, release, dw_one, dw_face_files, dw_zero, dw_zero, dw_zero,
    dw_font_metrics, dw_glyph_count, dw_design_metrics, dw_indices, dw_font_table, dw_release_table,
    dw_outline, dw_unsupported, dw_gdi_metrics, dw_gdi_glyphs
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
