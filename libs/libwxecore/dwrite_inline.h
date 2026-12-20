// SPDX-License-Identifier: MIT
// Base DirectWrite inline object for the single installed face. Snapshot
// metrics at creation, since a trimming sign can outlive the text format.
typedef struct { float width, height, baseline; int sideways; } DwInlineMetrics;
typedef struct { Object base; DwInlineMetrics metrics; float size; uint16_t glyph; } DwEllipsis;
static const Guid dw_inline_id = {0x8339fde3,0x106f,0x47ab,{0x83,0x73,0x1c,0x62,0x95,0xeb,0x10,0xb3}};
static Hr dw_inline_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &dw_inline_id)) return NO_INTERFACE;
    return dw_return_object(o, out);
}
static Hr dw_inline_metrics(DwEllipsis *sign, DwInlineMetrics *result) {
    if (!result) return POINTER;
    *result = sign->metrics;
    return 0;
}
static Hr dw_inline_overhang(DwEllipsis *sign, Box *box) {
    if (!box) return POINTER;
    const DwGlyph *g = dw_glyphs + sign->glyph;
    float scale = sign->size / 2048;
    *box = (Box){-g->xmin * scale, g->ymax * scale - sign->metrics.baseline,
                 (g->xmax - g->width) * scale,
                 sign->metrics.baseline - g->ymin * scale - sign->metrics.height};
    return 0;
}
static Hr dw_inline_breaks(DwEllipsis *sign, unsigned *before, unsigned *after) {
    (void)sign;
    if (!before || !after) return POINTER;
    *before = *after = 0;
    return 0;
}
static Hr dw_inline_draw(DwEllipsis *sign, void *client, Object *renderer, float x, float y,
                         int sideways, int rtl, Object *effect) {
    if (!renderer) return BAD_ARG;
    Point zero = {0,0};
    DwGlyphRun run = {&dw_face, sign->size, 1, &sign->glyph, &sign->metrics.width,
                      &zero, !!sideways, !!rtl};
    typedef Hr (*Draw)(Object *, void *, float, float, unsigned, DwGlyphRun *, void *, Object *);
    return ((Draw)renderer->methods[6])(renderer, client, x, y + sign->metrics.baseline,
                                        0, &run, NULL, effect);
}
static const void *const dw_inline_methods[] = {
    dw_inline_query, retain, release, dw_inline_draw, dw_inline_metrics, dw_inline_overhang, dw_inline_breaks
};
static Hr dw_ellipsis(Object *factory, DwFormat *format, DwEllipsis **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    if (!format || (format->base.methods != dw_format && format->base.methods != dw_layout))
        return BAD_ARG;
    uint16_t id = dw_glyph_index(0x2026);
    if (!id) return UNSUPPORTED;
    DwEllipsis *sign = create(NULL, dw_inline_methods, sizeof *sign);
    if (!sign) return NO_MEMORY;
    int16_t fm[10];
    dw_font_metrics(&dw_regular, fm);
    float scale = format->size / fm[0];
    sign->metrics = (DwInlineMetrics){dw_glyphs[id].width * scale,
        (fm[1] + fm[2] + fm[3]) * scale, fm[1] * scale, 0};
    sign->size = format->size;
    sign->glyph = id;
    *out = sign;
    return 0;
}
