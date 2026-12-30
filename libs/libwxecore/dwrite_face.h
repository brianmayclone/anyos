// SPDX-License-Identifier: MIT
// Immutable IDWriteFontFace3. The installed font has compiled tables, faces
// of client files read their stream (dwrite_sfnt.h). All methods share the
// few accessors below.
typedef struct { uint32_t first, last, glyph; } DwGlyphRange;
#include "font_metrics.inc"
Handle GetCurrentObject(Handle, unsigned);
unsigned wxe_font_data(uint32_t, uint32_t, void *, unsigned);
static const Guid dw_face_id = {0x5f49804d,0x7024,0x4d43,{0xbf,0xa9,0xd2,0x59,0x84,0xf5,0x38,0x49}};
static const Guid dw_face_ids[] = {
    {0xa71efdb4,0x9fdb,0x4838,{0xad,0x90,0xcf,0xc3,0xbe,0x8c,0x3d,0xaf}},
    {0xd8b768ff,0x64bc,0x4e66,{0x98,0x2b,0xec,0x8e,0x87,0xf6,0x93,0xf7}},
    {0xd37d7598,0x09be,0x4222,{0xa2,0x36,0x20,0x81,0x34,0x1c,0xc1,0xf2}}
};
#include "dwrite_sfnt.h"
static int dw_file_metrics(Object *o, int16_t *out) {
    DwSfnt *f = dw_sfnt(o);
    if (f) sf_font_metrics(f, out);
    return f != NULL;
}
static Hr dw_face_query(Object *o, const Guid *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    if (!same(id, &unknown) && !same(id, &dw_face_id) && !same(id, dw_face_ids) &&
        !same(id, dw_face_ids + 1) && !same(id, dw_face_ids + 2)) return NO_INTERFACE;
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
static unsigned dw_index(Object *o, uint32_t cp) {
    DwSfnt *f = dw_sfnt(o);
    return f ? sf_glyph_index(f, cp) : dw_glyph_index(cp);
}
static Hr dw_has_character(Object *o, uint32_t cp, int *out) {
    if (!out) return POINTER;
    *out = dw_index(dw_face_of(o), cp) != 0;
    return 0;
}
static uint16_t dw_glyph_count(Object *o) {
    DwSfnt *f = dw_sfnt(o);
    return f ? f->count : sizeof dw_glyphs / sizeof *dw_glyphs;
}
static DwGlyph dw_glyph(Object *o, unsigned id) {
    DwSfnt *f = dw_sfnt(o);
    return f ? sf_metrics(f, id) : dw_glyphs[id];
}
static int glyph_scaled(int units, int em, int design) {
    int64_t n = (int64_t)units * em;
    return (int)((n + (n < 0 ? -design : design) / 2) / design);
}
static int glyph_pixels(int units, int em) { return glyph_scaled(units, em, 2048); }
#ifndef DW_NO_GDI
// GDI and DirectWrite expose the same installed face. Keep its cmap and
// design metrics in this translation unit instead of duplicating the tables.
int wxe_font_height(Handle);
int wxe_fixed_width(Handle); // 0 for other fonts
#include "gdi_selected.h"
__declspec(dllexport) unsigned GetGlyphIndicesW(Handle dc, const uint16_t *text,
                                                int count, uint16_t *out, unsigned flags) {
    if (!GetCurrentObject(dc, 6) || !text || !out || count < 0 || (flags & ~1u))
        return UINT32_MAX;
    Object *face = gdi_file_face(dc);
    for (int i = 0; i < count; ++i) {
        uint16_t id = dw_index(face, text[i]);
        out[i] = !id && flags ? 0xffff : id;
    }
    return count;
}
// A WCRANGE covers consecutive BMP characters, even across glyph ID gaps.
// Keep the compiled face on its sparse map. For a file face use the same
// cmap lookup as GetGlyphIndicesW, including missing-glyph handling.
static unsigned gdi_bmp_range(const DwSfnt *file, unsigned *cursor, unsigned *low) {
    unsigned i = *cursor;
    if (file) {
        while (i < 0x10000 && !sf_glyph_index(file, i)) ++i;
        *low = i;
        while (i < 0x10000 && i - *low < 0xffff && sf_glyph_index(file, i)) ++i;
        *cursor = i;
        return i - *low;
    }
    const unsigned count = sizeof dw_map / sizeof *dw_map;
    if (i == count || dw_map[i].first > 0xffff) return 0;
    *low = dw_map[i].first;
    unsigned last = dw_map[i++].last;
    while (i < count && dw_map[i].first == last + 1) last = dw_map[i++].last;
    *cursor = i;
    return (last > 0xffff ? 0xffff : last) - *low + 1;
}
// GLYPHSET: four numbers, then the first character and length of every range.
__declspec(dllexport) unsigned GetFontUnicodeRanges(Handle dc, unsigned *out) {
    if (!GetCurrentObject(dc, 6)) return 0;
    const DwSfnt *file = dw_sfnt(gdi_file_face(dc));
    unsigned n = 0, total = 0, cursor = 0, low, length;
    uint16_t *ranges = (uint16_t *)(out ? out + 4 : 0);
    while ((length = gdi_bmp_range(file, &cursor, &low))) {
        if (out) ranges[2 * n] = (uint16_t)low, ranges[2 * n + 1] = (uint16_t)length;
        total += length;
        ++n;
    }
    unsigned bytes = 16 + 4 * n;
    if (out) out[0] = bytes, out[1] = 0, out[2] = total, out[3] = n;
    return bytes;
}
typedef struct { int a; unsigned b; int c; } GdiABC;
static int glyph_widths(Handle dc, unsigned first, unsigned count, const uint16_t *ids,
                        GdiABC *out, int characters) {
    Handle font = GetCurrentObject(dc, 6);
    if (!font || !out || !count) return 0;
    int em = wxe_font_height(font);
    if (em <= 0) return 0;
    Object *face = gdi_file_face(dc);
    unsigned limit = dw_glyph_count(face);
    const int cell = wxe_fixed_width(dc);
    if (!characters && !ids && (first >= limit || count > limit - first)) return 0;
    for (unsigned i = 0; i < count; ++i) {
        unsigned id = characters ? dw_index(face, first + i) : ids ? ids[i] : first + i;
        if (id >= limit) return 0;
        // Character and glyph runs share the selected font's cell advance.
        if (cell) {
            out[i] = (GdiABC){0, (unsigned)cell, 0};
            continue;
        }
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
#endif
static Hr dw_indices(Object *o, const uint32_t *chars, unsigned n, uint16_t *out) {
    if (n && (!chars || !out)) return BAD_ARG;
    for (unsigned i = 0; i < n; ++i) out[i] = dw_index(o, chars[i]);
    return 0;
}
typedef struct { int left, advance, right, top, height, bottom, origin; } DwGlyphMetrics;
static Hr dw_design_metrics(Object *o, const uint16_t *ids, unsigned n, DwGlyphMetrics *out,
                            int sideways) {
    if (n && (!ids || !out)) return BAD_ARG;
    if (sideways) return dw_unsupported();
    int16_t m[10];
    dw_font_metrics(o, m);
    for (unsigned i = 0; i < n; ++i) {
        if (ids[i] >= dw_glyph_count(o)) return BAD_ARG;
        DwGlyph g = dw_glyph(o, ids[i]);
        // Without vmtx, use the same ascent and descent as GetMetrics for
        // synthesized vertical bearings.
        out[i] = (DwGlyphMetrics){g.left, g.width, g.width - g.left - (g.xmax - g.xmin),
                                 m[1] - g.ymax, m[1] + m[2], m[2] + g.ymin, m[1]};
    }
    return 0;
}
static Hr dw_font_table(Object *o, uint32_t tag, const void **data, unsigned *length,
                        void **ctx, int *exists) {
    if (!data || !length || !ctx || !exists) return BAD_ARG;
    *data = NULL;
    *ctx = NULL;
    *length = *exists = 0;
    if (!tag) return 0;
    DwSfnt *f = dw_sfnt(o);
    if (f) { // points into the stream, which the face keeps open
        SfTable t = sf_table(f, tag);
        *exists = t.size != 0;
        *length = t.size;
        *data = t.size ? f->data + t.at : NULL;
        return 0;
    }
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
    if (ctx && !dw_sfnt(o)) HeapFree(GetProcessHeap(), 0, ctx);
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
static int dw_snap(int value, float pixels, float em) {
    float dev = value * pixels / em;
    int integral = (int)(dev + (dev < 0 ? -.5f : .5f));
    float units = integral * em / pixels;
    return (int)(units + (units < 0 ? -.5f : .5f));
}
static Hr dw_gdi_metrics(Object *o, float em, float dpi, const Matrix *m, int16_t *out) {
    if (!out) return BAD_ARG;
    float x, y;
    Hr hr = dw_grid(em, dpi, m, &x, &y);
    if (hr) return hr;
    dw_font_metrics(o, out);
    for (unsigned i = 1; i < 10; ++i) {
        int value = dw_snap(out[i], y, out[0]);
        if (!value && (i == 7 || i == 9)) value = (int)(out[0] / y + .5f);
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
    int16_t m10[10];
    dw_font_metrics(o, m10);
    float em_units = m10[0];
    for (unsigned i = 0; i < n; ++i) {
        DwGlyphMetrics *g = out + i;
        if (!natural) {
            int edge = dw_snap(g->advance - g->right, x, em_units);
            g->advance = dw_snap(g->advance, x, em_units);
            g->left = dw_snap(g->left, x, em_units);
            g->right = g->advance - edge;
        }
        int ascent = dw_snap(g->origin, y, em_units), descent = dw_snap(g->height - g->origin, y, em_units);
        g->top = ascent - dw_snap(g->origin - g->top, y, em_units);
        g->bottom = descent - dw_snap(g->height - g->origin - g->bottom, y, em_units);
        g->height = ascent + descent;
        g->origin = ascent;
    }
    return 0;
}
#include "dwrite_file.h"
#include "dwrite_outline.h"
#include "dwrite_color.h"
#include "dwrite_face3.h"
static Object dw_face = {dw_face_methods, 1, NULL};
static Object *dw_collected_face(Object *);
static Object *dw_face_of(Object *o) {
    Object *collected = dw_collected_face(o);
    if (collected) return collected;
    if (!dw_is_installed(o)) return o;
    Object *fixed = dw_entry(o) < DW_FIXED ? NULL : dw_fixed_face();
    return fixed ? fixed : &dw_face;
}
static Hr dw_create_face(Object *o, void **out) {
    return dw_return_object(dw_face_of(o), out);
}
static Hr dw_face_from_dc(Object *o, Handle dc, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!GetCurrentObject(dc, 6)) return BAD_ARG;
    (void)o;
#ifndef DW_NO_GDI
    Object *face = gdi_file_face(dc);
    if (face) return dw_return_object(face, out);
#endif
    return dw_return_object(&dw_face, out);
}
static Hr dw_font_from_face(Object *o, Object *face, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (!face) return BAD_ARG;
    if (face == &dw_face) return dw_return_object(&dw_regular, out);
    if (dw_sfnt(face) && face == dw_fixed_face()) return dw_return_object(&dw_installed[DW_FIXED].font, out);
    return 0x88985002; // DWRITE_E_NOFONT
}
