// SPDX-License-Identifier: MIT
// DirectWrite objects share the heap of their runtime. The 32-bit unit makes
// __stdcall the default convention of all functions here.
#ifndef DW_EXPORT
#define DW_EXPORT __declspec(dllexport)
#endif
static const Guid dw_factory_id = {0xb859ee5a,0xd838,0x4b5b,{0xa2,0xe8,0x1a,0xdc,0x7d,0x93,0xdb,0x48}};
static const Guid dw_format_id = {0x9c906818,0x31d7,0x4fd3,{0xa1,0x51,0x7c,0x5e,0x22,0x5d,0xb5,0x5a}};
static const Guid dw_layout_id = {0x53737037,0x6d14,0x410b,{0x9b,0xfe,0x0b,0x18,0x2b,0xb7,0x09,0x61}};
static const void *const dw_factory[55], *const dw_format[28], *const dw_layout[67];
typedef struct { float width, height, baseline; int sideways; } DwInlineMetrics;
typedef struct { unsigned first, length; } DwRange;
typedef struct { unsigned granularity, delimiter, count; } DwTrim;
typedef struct {
    Object base;
    unsigned weight, style, stretch;
    float size, tab;
    unsigned align, paragraph, wrap, reading, flow;
    DwTrim trim;
    Object *sign, *embedded;
    Object *collection; // of the application, NULL for the system collection
    DwInlineMetrics inline_metrics;
    DwRange span;
    struct DwStyled *styles; // typography of text ranges
    unsigned line_mode;
    float line, baseline;
    unsigned family_len, locale_len;
    float width, height, scale;
    unsigned length;
    uint16_t names[]; // family, locale, then layout text (all in the same allocation)
} DwFormat;
static Hr dw_unsupported(void) { return 0x80004001; }
// A method without implementation. On i386 it has to remove its arguments,
// so each slot names their number of words, including the object itself.
#ifdef _M_IX86
#define DW_ABSENT(n) \
    __attribute__((naked, unused)) static void dw_absent_##n(void) { \
        __asm__("movl $0x80004001, %eax\n ret $4*" #n); \
    }
DW_ABSENT(2) DW_ABSENT(3) DW_ABSENT(4) DW_ABSENT(5) DW_ABSENT(6) DW_ABSENT(7) DW_ABSENT(8)
#undef DW_ABSENT
#define DW_NO(n) dw_absent_##n
#else
#define DW_NO(n) dw_unsupported
#endif
#include "dwrite_fonts.h"
#include "dwrite_custom.h"
static int dw_factory_interface(const Guid *iid) {
    static const Guid versions[] = { // 1 to 6
        {0x30572f99,0xdac6,0x41db,{0xa1,0x6e,0x04,0x86,0x30,0x7e,0x60,0x6a}},
        {0x0439fc60,0xca44,0x4994,{0x8d,0xee,0x3a,0x9a,0xf7,0xb7,0x32,0xec}},
        {0x9a1b41c3,0xd3bb,0x466a,{0x87,0xfc,0xfe,0x67,0x55,0x6a,0x3b,0x65}},
        {0x4b0b5bd3,0x0797,0x4549,{0x8a,0xc5,0xfe,0x91,0x5c,0xc5,0x38,0x56}},
        {0x958db99a,0xbe2a,0x4f09,{0xaf,0x7d,0x65,0x18,0x98,0x03,0xd1,0xd3}},
        {0xf3744d80,0x21f7,0x42eb,{0xb3,0x5d,0x99,0x5b,0xc7,0x2f,0xc2,0x23}}
    };
    for (unsigned i = 0; i < sizeof versions / sizeof *versions; ++i)
        if (same(iid, versions + i)) return 1;
    return same(iid, &dw_factory_id);
}
static Hr dw_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !(o->methods == dw_layout && same(iid, &dw_layout_id)) &&
        !(o->methods == dw_factory ? dw_factory_interface(iid) : same(iid, &dw_format_id)))
        return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static unsigned dw_len(const uint16_t *s) {
    unsigned n = 0;
    while (n < 32768 && s[n]) ++n;
    return n;
}
// Any collection is valid, also one implemented by the program. Text layouts
// draw a family that the system does not have with the system face.
static Hr dw_create_format(Object *factory, const uint16_t *family, Object *collection, unsigned weight,
                           unsigned style, unsigned stretch, float size, const uint16_t *locale, DwFormat **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (!family || !locale || !*family || weight < 1 || weight > 999 || style > 2 || stretch > 9 ||
        !(size > 0 && size <= 16384)) return BAD_ARG;
    unsigned n = dw_len(family), m = dw_len(locale);
    if (n == 32768 || m == 32768) return BAD_ARG;
    DwFormat *f = create(NULL, dw_format, sizeof *f + (n + m + 2) * sizeof(uint16_t));
    if (!f) return NO_MEMORY;
    f->weight = weight;
    f->style = style;
    f->stretch = stretch;
    f->size = size;
    f->tab = size * 4;
    f->family_len = n;
    f->locale_len = m;
    if (collection) dw_add(collection);
    f->collection = collection;
    for (unsigned i = 0; i <= n; ++i) f->names[i] = family[i];
    for (unsigned i = 0; i <= m; ++i) f->names[n + 1 + i] = locale[i];
    *out = f;
    return 0;
}
#define DW_GET(type, field) static type dw_get_##field(DwFormat *f) { return f->field; }
#define DW_ENUM(field, max) \
    DW_GET(unsigned, field) \
    static Hr dw_set_##field(DwFormat *f, unsigned v) { \
        if (v > max) return BAD_ARG; \
        f->field = v; \
        return 0; \
    }
DW_ENUM(align, 3)
DW_ENUM(paragraph, 2)
DW_ENUM(wrap, 4)
DW_ENUM(reading, 3)
DW_ENUM(flow, 3)
DW_GET(float, tab)
DW_GET(unsigned, family_len)
DW_GET(unsigned, locale_len)
DW_GET(unsigned, weight)
DW_GET(unsigned, stretch)
DW_GET(unsigned, style)
DW_GET(float, size)
#undef DW_ENUM
#undef DW_GET
static Hr dw_set_tab(DwFormat *f, float v) {
    if (!(v > 0 && v <= 1e9f)) return BAD_ARG;
    f->tab = v;
    return 0;
}
#include "dwrite_typography.h"
static unsigned dw_format_release(DwFormat *f) {
    unsigned left = __atomic_sub_fetch(&f->base.refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    if (f->embedded) ((unsigned (*)(Object *))f->embedded->methods[2])(f->embedded);
    if (f->sign) ((unsigned (*)(Object *))f->sign->methods[2])(f->sign);
    if (f->collection) dw_drop(f->collection);
    dw_free_styles(f->styles);
    HeapFree(GetProcessHeap(), 0, f);
    return 0;
}
static Hr dw_set_trim(DwFormat *f, const DwTrim *t, Object *sign) {
    if (!t || t->granularity > 2) return BAD_ARG;
    if (sign) ((unsigned (*)(Object *))sign->methods[1])(sign);
    Object *previous = f->sign;
    f->sign = sign;
    if (previous) ((unsigned (*)(Object *))previous->methods[2])(previous);
    f->trim = *t;
    return 0;
}
static Hr dw_get_trim(DwFormat *f, DwTrim *t, void **sign) {
    if (!t || !sign) return POINTER;
    *t = f->trim;
    if (f->sign) ((unsigned (*)(Object *))f->sign->methods[1])(f->sign);
    *sign = f->sign;
    return 0;
}
static Hr dw_set_line(DwFormat *f, unsigned mode, float line, float baseline) {
    // Proportional spacing requires IDWriteTextLayout3, not this interface.
    if (mode > 1 || !(line >= 0) || !__builtin_isfinite(line) || !__builtin_isfinite(baseline))
        return BAD_ARG;
    f->line_mode = mode;
    f->line = line;
    f->baseline = baseline;
    return 0;
}
static Hr dw_get_line(DwFormat *f, unsigned *mode, float *line, float *baseline) {
    if (!mode || !line || !baseline) return POINTER;
    *mode = f->line_mode;
    *line = f->line;
    *baseline = f->baseline;
    return 0;
}
static Hr dw_name(const uint16_t *src, unsigned len, uint16_t *out, unsigned cap) {
    if (!out) return POINTER;
    if (cap <= len) return 0x8007007a;
    for (unsigned i = 0; i <= len; ++i) out[i] = src[i];
    return 0;
}
static Hr dw_family(DwFormat *f, uint16_t *out, unsigned cap) {
    return dw_name(f->names, f->family_len, out, cap);
}
static Hr dw_locale(DwFormat *f, uint16_t *out, unsigned cap) {
    return dw_name(f->names + f->family_len + 1, f->locale_len, out, cap);
}
static Hr dw_format_fonts(DwFormat *f, Object **out) {
    if (!out) return POINTER;
    *out = f->collection ? f->collection : &dw_fonts;
    dw_add(*out);
    return 0;
}
#define DW_FORMAT_METHODS \
    dw_query, retain, dw_format_release, dw_set_align, dw_set_paragraph, dw_set_wrap, dw_set_reading, \
    dw_set_flow, dw_set_tab, dw_set_trim, dw_set_line, dw_get_align, dw_get_paragraph, dw_get_wrap, \
    dw_get_reading, dw_get_flow, dw_get_tab, dw_get_trim, dw_get_line, dw_format_fonts, \
    dw_get_family_len, dw_family, dw_get_weight, dw_get_style, dw_get_stretch, dw_get_size, \
    dw_get_locale_len, dw_locale
static const void *const dw_format[] = { DW_FORMAT_METHODS };
#include "dwrite_layout.h"
#undef DW_FORMAT_METHODS
typedef struct {
    Object base;
    float gamma, contrast, level;
    unsigned geometry, mode;
    float gray_contrast;
    unsigned grid_fit;
} DwParams;
// IDWriteRenderingParams1 to 3 append one method each to the base interface.
static const Guid dw_params_id = {0x2f0da53a,0x2add,0x47cd,{0x82,0xee,0xd9,0xec,0x34,0x68,0x8e,0x75}};
static const Guid dw_params_ids[] = {
    {0x94413cf4,0xa6fc,0x4248,{0x8b,0x50,0x66,0x74,0x34,0x8f,0xca,0xd3}},
    {0xf9d711c3,0x9777,0x40ae,{0x87,0xe8,0x3e,0x5a,0xf9,0xbf,0x09,0x48}},
    {0xb7924baa,0x391b,0x412a,{0x8c,0x5c,0xe4,0x4c,0xc2,0xd8,0x67,0xdc}}
};
static Hr params_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &dw_params_id) && !same(iid, &dw_params_ids[0]) &&
        !same(iid, &dw_params_ids[1]) && !same(iid, &dw_params_ids[2])) return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static float params_gamma(DwParams *p) { return p->gamma; }
static float params_contrast(DwParams *p) { return p->contrast; }
static float params_level(DwParams *p) { return p->level; }
static unsigned params_geometry(DwParams *p) { return p->geometry; }
static unsigned params_mode(DwParams *p) { return p->mode; }
static float params_gray_contrast(DwParams *p) { return p->gray_contrast; }
static unsigned params_grid_fit(DwParams *p) { return p->grid_fit; }
static const void *const dw_params[] = {
    params_query, retain, release, params_gamma, params_contrast, params_level, params_geometry, params_mode,
    params_gray_contrast, params_grid_fit, params_mode
};
// Mode 7 (outline downsampled) exists from IDWriteFactory3 on.
static Hr dw_new_params(Object *factory, float gamma, float contrast, float gray_contrast, float level,
                        unsigned geometry, unsigned mode, unsigned grid_fit, unsigned modes, DwParams **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (!(gamma > 0 && gamma <= 256) || !(contrast >= 0) || !__builtin_isfinite(contrast) ||
        !(gray_contrast >= 0) || !__builtin_isfinite(gray_contrast) ||
        !(level >= 0 && level <= 1) || geometry > 2 || mode > modes || grid_fit > 2) return BAD_ARG;
    DwParams *p = create(NULL, dw_params, sizeof *p);
    if (!p) return NO_MEMORY;
    p->gamma = gamma;
    p->contrast = contrast;
    p->level = level;
    p->geometry = geometry;
    p->mode = mode;
    p->gray_contrast = gray_contrast;
    p->grid_fit = grid_fit;
    *out = p;
    return 0;
}
static Hr dw_custom_params(Object *factory, float gamma, float contrast, float level,
                           unsigned geometry, unsigned mode, DwParams **out) {
    return dw_new_params(factory, gamma, contrast, contrast, level, geometry, mode, 0, 6, out);
}
static Hr dw_custom_params1(Object *factory, float gamma, float contrast, float gray, float level,
                            unsigned geometry, unsigned mode, DwParams **out) {
    return dw_new_params(factory, gamma, contrast, gray, level, geometry, mode, 0, 6, out);
}
static Hr dw_custom_params2(Object *factory, float gamma, float contrast, float gray, float level,
                            unsigned geometry, unsigned mode, unsigned grid_fit, DwParams **out) {
    return dw_new_params(factory, gamma, contrast, gray, level, geometry, mode, grid_fit, 6, out);
}
static Hr dw_custom_params3(Object *factory, float gamma, float contrast, float gray, float level,
                            unsigned geometry, unsigned mode, unsigned grid_fit, DwParams **out) {
    return dw_new_params(factory, gamma, contrast, gray, level, geometry, mode, grid_fit, 7, out);
}
static Hr dw_default_params(Object *factory, DwParams **out) {
    // The native mask service returns grayscale coverage on all displays.
    return dw_custom_params(factory, 2.2f, 0, 0, 0, 0, out);
}
static Hr dw_monitor_params(Object *factory, Handle monitor, DwParams **out) {
    (void)monitor;
    return dw_default_params(factory, out);
}
static int usp_space(uint16_t c) {
    return c == 32 || (c >= 9 && c <= 13) || (c >= 0x2000 && c <= 0x200a);
}
#ifndef DW_NO_GDI
#include "uniscribe.h"
#endif
#include "dwrite_analysis.h"
#include "dwrite_services.h"
#include "dwrite_inline.h"
#include "dwrite_raster.h"
#include "glyph_coverage.h"
#include "gdi_large_text.h"
#include "dwrite_color_runs.h"
#include "dwrite_factory6.h"
#define DW_U DW_NO(2)
static const void *const dw_factory[] = {
    dw_query, retain, release, dw_system_fonts, dw_collection, dw_add_collection, dw_remove_collection,
    dw_file_by_path, dw_reference, dw_font_face,
    dw_default_params, dw_monitor_params, dw_custom_params, dw_add_file, dw_remove_file,
    dw_create_format, dw_create_typography, dw_get_interop, dw_create_layout, dw_gdi_layout, dw_ellipsis, dw_create_analyzer, dw_create_numbers, dw_glyph_analysis,
    // Factory1, Factory2 and Factory3 append methods to the base ABI. Overloads
    // are in reverse order: the font face reference by file comes before the path.
    dw_eudc_fonts, dw_custom_params1,
    dw_system_fallback, dw_fallback_builder, dw_translate, dw_custom_params2, dw_glyph_analysis2,
    dw_glyph_analysis2, dw_custom_params3, dw_factory_reference, dw_reference_by_path, dw_get_set, DW_U, dw_from_set, dw_system_fonts1, DW_U,
    DW_FACTORY6
};
#undef DW_U
DW_EXPORT Hr DWriteCreateFactory(unsigned mode, const Guid *iid, void **out) {
    GFX_COUNT(GS_DWRITE_FACTORY);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || mode > 1) return BAD_ARG;
    if (!dw_factory_interface(iid) && !same(iid, &unknown)) return NO_INTERFACE;
    // Map the font now, the process may lose the right to open files.
    wxe_font_data(0, 0, NULL, 0);
    // Keep a single permanent process reference for the shared factory.
    static DwRegistry shared = { .base = { dw_factory, 1, NULL } };
    if (!mode) {
        retain(&shared.base);
        *out = &shared;
    } else {
        *out = create(NULL, dw_factory, sizeof(DwRegistry));
    }
    return *out ? 0 : NO_MEMORY;
}
