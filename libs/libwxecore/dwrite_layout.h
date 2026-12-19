// SPDX-License-Identifier: MIT
// Map UTF-16 line measurement to the same native font service as DrawTextW.
IMPORT int WxeDrawTextMask(Handle, const uint16_t *, int, void *);
typedef struct {
    unsigned flags, size, width, height, top, rows;
    uintptr_t mask;
    unsigned measured, extent, bottom;
} DwRequest;
typedef struct { unsigned length, spaces, newline; float height, baseline; int trimmed; } DwLine;
typedef struct {
    float left, top, width, trailing_width, height, layout_width, layout_height;
    unsigned depth, lines;
} DwMetrics;

static const uint16_t *dw_string(DwFormat *f) { return f->names + f->family_len + f->locale_len + 2; }
static Hr dw_gdi_layout(Object *factory, const uint16_t *text, unsigned n, DwFormat *f,
                        float width, float height, float scale, const Matrix *matrix,
                        int natural, DwFormat **out) {
    (void)factory; (void)natural;
    if (!out) return POINTER;
    *out = NULL;
    if (!f || (!text && n) || !(width >= 0 && height >= 0 && scale > 0 && scale <= 256))
        return BAD_ARG;
    if (n > 4096 || (f->base.methods != dw_format && f->base.methods != dw_layout) ||
        (matrix && (matrix->a != 1 || matrix->b || matrix->c || matrix->d != 1)))
        return dw_unsupported();
    unsigned base = f->family_len + f->locale_len + 2;
    DwFormat *l = create(NULL, dw_layout, sizeof *l + (base + n + 1) * sizeof(uint16_t));
    if (!l) return NO_MEMORY;
    for (unsigned i = sizeof(Object); i < sizeof *l; ++i) ((uint8_t *)l)[i] = ((uint8_t *)f)[i];
    for (unsigned i = 0; i < base; ++i) l->names[i] = f->names[i];
    for (unsigned i = 0; i < n; ++i) l->names[base + i] = text[i];
    l->width = width;
    l->height = height;
    l->length = n;
    l->scale = scale;
    *out = l;
    return 0;
}
static Hr dw_create_layout(Object *factory, const uint16_t *text, unsigned n, DwFormat *f,
                           float w, float h, DwFormat **out) {
    return dw_gdi_layout(factory, text, n, f, w, h, 1, NULL, 0, out);
}
static Hr dw_width(DwFormat *l, float w) {
    if (!(w >= 0)) return BAD_ARG;
    l->width = w;
    return 0;
}
static Hr dw_height(DwFormat *l, float h) {
    if (!(h >= 0)) return BAD_ARG;
    l->height = h;
    return 0;
}
static float dw_get_width(DwFormat *l) { return l->width; }
static float dw_get_height(DwFormat *l) { return l->height; }
static unsigned dw_size(float v) { return (unsigned)upper(1, lower(v + .5f, 256)); }
static unsigned dw_limit(float v) { return (unsigned)upper(1, lower(v + .5f, 8192)); }
static Hr dw_measure(DwFormat *l, const uint16_t *s, unsigned n, unsigned width, DwRequest *out) {
    static const uint16_t space = 32;
    DwRequest r = { .flags = 0xc00 | (width ? 0x10 : 0x20), .size = dw_size(l->size * l->scale),
                    .width = width, .height = 8192 };
    Handle dc = GetDC(0);
    if (!dc || dc == UINT32_MAX || !WxeDrawTextMask(dc, n ? s : &space, n ? n : 1, &r))
        return 0x80004005;
    if (!n) r.measured = 0;
    *out = r;
    return 0;
}
static Hr dw_min_width(DwFormat *l, float *out) {
    if (!out) return POINTER;
    const uint16_t *s = dw_string(l);
    unsigned max = 0;
    for (unsigned i = 0; i < l->length;) {
        unsigned start = i;
        while (i < l->length && s[i] != '\n' && s[i] != '\r' &&
               (l->wrap == 1 || (s[i] != ' ' && s[i] != '\t'))) ++i;
        if (i > start) {
            DwRequest r;
            Hr hr = dw_measure(l, s + start, i - start, 0, &r);
            if (hr) return hr;
            if (max < r.measured) max = r.measured;
        }
        ++i;
    }
    *out = max / l->scale;
    return 0;
}
static Hr dw_metrics(DwFormat *l, DwMetrics *out) {
    if (!out) return POINTER;
    DwRequest r, step;
    Hr hr = dw_measure(l, NULL, 0, 0, &step);
    if (hr) return hr;
    hr = dw_measure(l, dw_string(l), l->length, l->wrap == 1 ? 0 : dw_limit(l->width * l->scale), &r);
    if (hr) return hr;
    float w = r.measured / l->scale, h = r.extent / l->scale;
    float x = l->align == 1 ? l->width - w : l->align == 2 ? (l->width - w) / 2 : 0;
    float y = l->paragraph == 1 ? l->height - h : l->paragraph == 2 ? (l->height - h) / 2 : 0;
    *out = (DwMetrics){x,y,w,w,h,l->width,l->height,1,step.extent ? r.extent / step.extent : 1};
    return 0;
}
static Hr dw_lines(DwFormat *l, DwLine *lines, unsigned cap, unsigned *count) {
    if (!count) return POINTER;
    DwMetrics m;
    Hr hr = dw_metrics(l, &m);
    if (hr) return hr;
    *count = m.lines;
    if (cap < *count) return 0x8007007a;
    if (!lines) return POINTER;
    if (m.lines != 1) return dw_unsupported();
    unsigned spaces = 0;
    const uint16_t *s = dw_string(l);
    while (spaces < l->length && (s[l->length - spaces - 1] == ' ' || s[l->length - spaces - 1] == '\t')) ++spaces;
    lines[0] = (DwLine){l->length, spaces, 0, m.height, m.height * .8f, 0};
    return 0;
}
#define DW_X dw_unsupported
static const void *const dw_layout[] = {
    DW_FORMAT_METHODS, dw_width, dw_height,
    DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X,
    dw_get_width, dw_get_height,
    DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X,
    DW_X, dw_lines, dw_metrics, DW_X, DW_X, dw_min_width, DW_X, DW_X, DW_X
};
#undef DW_X
