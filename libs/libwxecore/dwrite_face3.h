// SPDX-License-Identifier: MIT
// IDWriteFontFace1 to 3 for the installed font and for faces of client files.
static Hr dw_new_reference(Object *file, unsigned index, unsigned simulations, Object **out);
static unsigned dw_face_type(Object *o) {
    DwSfnt *f = dw_sfnt(o);
    return f && f->collection ? 2 : 1; // TRUETYPE_COLLECTION or TRUETYPE
}
static unsigned dw_face_number(Object *o) { DwSfnt *f = dw_sfnt(o); return f ? f->index : 0; }
static unsigned dw_face_simulations(Object *o) { DwSfnt *f = dw_sfnt(o); return f ? f->simulations : 0; }
static int dw_face_symbol(Object *o) { DwSfnt *f = dw_sfnt(o); return f && f->symbol; }
// A big-endian value of a font table, zero if the table ends before it.
static int dw_field(Object *o, uint32_t tag, unsigned at) {
    DwSfnt *f = dw_sfnt(o);
    if (f) return sf_i16(f, sf_table(f, tag), at);
    uint8_t v[2];
    return wxe_font_data(tag, at, v, 2) == 2 ? (int16_t)(v[0] << 8 | v[1]) : 0;
}
#define DW_OS2 SF_TAG('O','S','/','2')
#define DW_HEAD SF_TAG('h','e','a','d')
#define DW_HHEA SF_TAG('h','h','e','a')
typedef struct { int16_t base[10], left, top, right, bottom, scripts[8]; int typographic; } DwMetrics1;
_Static_assert(sizeof(DwMetrics1) == 48, "DWRITE_FONT_METRICS1 ABI");
static void dw_metrics1(Object *o, DwMetrics1 *m) {
    if (!m) return;
    dw_font_metrics(o, m->base);
    m->left = dw_field(o, DW_HEAD, 36);
    m->bottom = dw_field(o, DW_HEAD, 38);
    m->right = dw_field(o, DW_HEAD, 40);
    m->top = dw_field(o, DW_HEAD, 42);
    // Position before size, OS/2 stores them the other way round.
    static const uint8_t at[] = {14, 16, 10, 12, 22, 24, 18, 20};
    for (unsigned i = 0; i < 8; ++i) m->scripts[i] = dw_field(o, DW_OS2, at[i]);
    m->scripts[1] = -m->scripts[1];
    m->typographic = (dw_field(o, DW_OS2, 62) & 128) != 0;
}
static Hr dw_gdi_metrics1(Object *o, float em, float dpi_x, float dpi_y, const Matrix *m, DwMetrics1 *out) {
    if (!out) return BAD_ARG;
    float x, y;
    Hr hr = dw_grid(em, dpi_x, m, &x, &y);
    if (!hr) hr = dw_gdi_metrics(o, em, dpi_y, m, out->base);
    if (hr) return hr;
    int16_t snapped[10];
    __builtin_memcpy(snapped, out->base, sizeof snapped);
    dw_metrics1(o, out);
    __builtin_memcpy(out->base, snapped, sizeof snapped);
    return 0;
}
static void dw_caret(Object *o, int16_t *out) {
    if (out) for (unsigned i = 0; i < 3; ++i) out[i] = dw_field(o, DW_HHEA, 18 + i * 2);
}
static Hr dw_unicode_ranges(Object *o, unsigned cap, unsigned *out, unsigned *actual) {
    if (!actual || (cap && !out)) return BAD_ARG;
    unsigned n = 0, start = 0, inside = 0;
    for (unsigned cp = 0; cp <= 0x110000; ++cp) {
        unsigned has = cp < 0x110000 && dw_index(o, cp) != 0;
        if (has && !inside) start = cp;
        if (!has && inside) {
            if (n < cap) { out[2 * n] = start; out[2 * n + 1] = cp - 1; }
            ++n;
        }
        inside = has;
    }
    *actual = n;
    return n > cap ? 0x8007007a : 0;
}
static int dw_monospaced(Object *o) {
    return dw_field(o, SF_TAG('p','o','s','t'), 12) || dw_field(o, SF_TAG('p','o','s','t'), 14);
}
static Hr dw_advances1(Object *o, unsigned n, const uint16_t *ids, int *out, int sideways) {
    if (n && (!ids || !out)) return BAD_ARG;
    for (unsigned i = 0; i < n; ++i) {
        DwGlyphMetrics g;
        Hr hr = dw_design_metrics(o, ids + i, 1, &g, sideways);
        if (hr) return hr;
        out[i] = g.advance;
    }
    return 0;
}
static Hr dw_gdi_advances(Object *o, float em, float dpi, const Matrix *m, int natural, int sideways,
                          unsigned n, const uint16_t *ids, int *out) {
    if (n && (!ids || !out)) return BAD_ARG;
    for (unsigned i = 0; i < n; ++i) {
        DwGlyphMetrics g;
        Hr hr = dw_gdi_glyphs(o, em, dpi, m, natural, ids + i, 1, &g, sideways);
        if (hr) return hr;
        out[i] = g.advance;
    }
    return 0;
}
// These methods only concern the old kern table, not GPOS.
static int dw_has_kerning(Object *o) { return dw_field(o, SF_TAG('k','e','r','n'), 2) != 0; }
static Hr dw_kerning(Object *o, unsigned n, const uint16_t *ids, int *out) {
    if (n && (!ids || !out)) return BAD_ARG;
    if (dw_has_kerning(o)) return dw_unsupported();
    for (unsigned i = 0; i < n; ++i) out[i] = 0;
    return 0;
}
static Hr dw_vertical_variants(Object *o, unsigned n, const uint16_t *ids, uint16_t *out) {
    (void)o;
    if (n && (!ids || !out)) return BAD_ARG;
    for (unsigned i = 0; i < n; ++i) out[i] = ids[i];
    return 1; // S_FALSE: no vertical variants
}
// Outlines for large text, otherwise the mode that belongs to the measuring.
static Hr dw_render_mode(float pixels, unsigned measuring, Object *params, unsigned *mode) {
    if (!mode || measuring > 2 || !(pixels > 0)) return BAD_ARG;
    *mode = params ? ((unsigned (*)(Object *))params->methods[7])(params) : 0;
    if (!*mode) *mode = pixels >= 100 ? 6 : measuring ? measuring + 1 : pixels > 16 ? 5 : 4;
    return 0;
}
static Hr dw_recommended(Object *o, float em, float dpi, unsigned measuring, Object *params, unsigned *mode) {
    (void)o;
    return dw_render_mode(em * dpi, measuring, params, mode);
}
static float dw_pixels(float em, float dpi, const Matrix *m) {
    return em * dpi / 96 * (m ? __builtin_sqrtf(m->c * m->c + m->d * m->d) : 1);
}
static Hr dw_recommended1(Object *o, float em, float dpi_x, float dpi_y, const Matrix *m, int sideways,
                          unsigned threshold, unsigned measuring, unsigned *mode) {
    (void)o; (void)dpi_x; (void)sideways; (void)threshold;
    return dw_render_mode(dw_pixels(em, dpi_y, m), measuring, NULL, mode);
}
static Hr dw_recommended2(Object *o, float em, float dpi_x, float dpi_y, const Matrix *m, int sideways,
                          unsigned threshold, unsigned measuring, Object *params, unsigned *mode, unsigned *fit) {
    (void)o; (void)dpi_x; (void)sideways; (void)threshold;
    if (!fit) return BAD_ARG;
    *fit = 1; // glyphs are not hinted
    return dw_render_mode(dw_pixels(em, dpi_y, m), measuring, params, mode);
}
static Hr dw_palette(Object *o, unsigned palette, unsigned first, unsigned n, void *out) {
    (void)o; (void)palette; (void)first; (void)n; (void)out;
    return 0x8898500c; // DWRITE_E_NOCOLOR
}
static Hr dw_face_reference(Object *o, Object **out) {
    DwSfnt *f = dw_sfnt(o);
    return dw_new_reference(f ? f->file : &dw_file, dw_face_number(o), dw_face_simulations(o), out);
}
static void dw_panose(Object *o, uint8_t *out) {
    for (unsigned i = 0; out && i < 10; i += 2) {
        unsigned v = dw_field(o, DW_OS2, 32 + i);
        out[i] = v >> 8;
        out[i + 1] = v;
    }
}
static unsigned dw_face_weight(Object *o) {
    int v = dw_field(o, DW_OS2, 4);
    return v >= 1 && v <= 999 ? v : 400;
}
static unsigned dw_face_stretch(Object *o) {
    int v = dw_field(o, DW_OS2, 6);
    return v >= 1 && v <= 9 ? v : 5;
}
static unsigned dw_face_style(Object *o) {
    int v = dw_field(o, DW_OS2, 62);
    return v & 512 || dw_face_simulations(o) & 2 ? 1 : v & 1 ? 2 : 0; // oblique, italic, normal
}
static Hr dw_empty_name(void **out) {
    DwName *s = create(NULL, dw_name_methods, sizeof *s + 2);
    if (!s) return NO_MEMORY;
    *out = s;
    return 0;
}
// The typographic names replace the four-style family names if present.
static Hr dw_face_name(Object *o, unsigned preferred, unsigned basic, void **out) {
    DwSfnt *f = dw_sfnt(o);
    if (!f) return basic == 1 ? dw_font_names(o, out) : dw_style_names(o, out);
    Hr hr = sf_name(f, preferred, out);
    if (!hr && !*out) hr = sf_name(f, basic, out);
    return hr || *out ? hr : dw_empty_name(out);
}
static Hr dw_face_family(Object *o, void **out) { return dw_face_name(o, 16, 1, out); }
static Hr dw_face_names(Object *o, void **out) { return dw_face_name(o, 17, 2, out); }
static Hr dw_face_info(Object *o, unsigned what, void **out, int *exists) {
    static const uint8_t ids[] = {255,0,5,7,8,9,12,10,11,13,14,1,2,16,17,19,4,6,20,21,22};
    DwSfnt *f = dw_sfnt(o);
    if (!f) return dw_font_info(o, what, out, exists);
    if (!out || !exists) return POINTER;
    *out = NULL;
    *exists = 0;
    if (!what || what >= sizeof ids) return 0;
    Hr hr = sf_name(f, ids[what], out);
    *exists = *out != NULL;
    return hr;
}
static int dw_has_char(Object *o, uint32_t cp) { return dw_index(o, cp) != 0; }
static int dw_local_glyph(Object *o, uint16_t id) { return id < dw_glyph_count(o); }
static Hr dw_all_local(Object *o, const void *items, unsigned n, int enqueue, int *local) {
    (void)o; (void)enqueue;
    if (!local || (n && !items)) return BAD_ARG;
    *local = 1; // every font is a complete local file
    return 0;
}
static const void *const dw_face_methods[] = {
    dw_face_query, retain, release, dw_face_type, dw_face_files, dw_face_number, dw_face_simulations,
    dw_face_symbol, dw_font_metrics, dw_glyph_count, dw_design_metrics, dw_indices, dw_font_table,
    dw_release_table, dw_outline, dw_recommended, dw_gdi_metrics, dw_gdi_glyphs,
    // IDWriteFontFace1
    dw_metrics1, dw_gdi_metrics1, dw_caret, dw_unicode_ranges, dw_monospaced, dw_advances1, dw_gdi_advances,
    dw_kerning, dw_has_kerning, dw_recommended1, dw_vertical_variants, dw_zero,
    // IDWriteFontFace2
    dw_zero, dw_zero, dw_zero, dw_palette, dw_recommended2,
    // IDWriteFontFace3
    dw_face_reference, dw_panose, dw_face_weight, dw_face_stretch, dw_face_style, dw_face_family,
    dw_face_names, dw_face_info, dw_has_char, dw_recommended2, dw_has_char, dw_local_glyph,
    dw_all_local, dw_all_local
};
