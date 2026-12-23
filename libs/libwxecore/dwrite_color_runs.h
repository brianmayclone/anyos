// SPDX-License-Identifier: MIT
// IDWriteFactory2::TranslateColorGlyphRun and its enumerator. A program
// draws the returned runs from bottom to top.
typedef struct {
    DwGlyphRun run;
    const void *description;
    float x, y;
    Color color;
    uint16_t entry;
} DwColorRun;
_Static_assert(sizeof(DwColorRun) == (sizeof(void *) == 8 ? 88 : 64), "DWRITE_COLOR_GLYPH_RUN ABI");
typedef struct {
    Object base;
    Object *face;
    unsigned count, palette, at, layer;
    float x, y;
    DwColorRun current;
    int valid;
    uint16_t glyph;
    // Followed by the offsets, the advances and the glyphs of the whole run.
    Point *offsets;
    float *advances;
    uint16_t *ids;
} DwColorRuns;
static const Guid dw_color_runs_id = {0xd31fbe17,0xf157,0x41a2,{0x8d,0x24,0xcb,0x77,0x9e,0x05,0x60,0xe8}};

static Hr dw_colors_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    return same(iid, &unknown) || same(iid, &dw_color_runs_id) ? dw_return_object(o, out) : NO_INTERFACE;
}
// Moves the baseline over the glyphs that are done.
static void dw_colors_skip(DwColorRuns *r, unsigned n) {
    float sign = r->current.run.level & 1 ? -1 : 1;
    for (; n; --n) r->x += sign * r->advances[r->at++];
}
// One run for each layer of a color glyph, and one for all neighboring
// glyphs without layers.
static Hr dw_colors_next(DwColorRuns *r, int *more) {
    if (!more) return POINTER;
    DwSfnt *f = dw_sfnt(r->face);
    SfTable colr = sf_table(f, SF_COLR);
    DwColorRun *c = &r->current;
    unsigned at = 0, layers = 0;
    if (r->valid) {
        if (r->layer && r->layer < sf_layers(f, colr, r->ids[r->at], &at)) layers = 1;
        else dw_colors_skip(r, c->run.count);
    }
    r->valid = *more = r->at < r->count;
    if (!r->valid) return 0;
    if (!layers) {
        r->layer = 0;
        layers = sf_layers(f, colr, r->ids[r->at], &at);
    }
    c->x = r->x;
    c->y = r->y;
    c->run.advances = r->advances + r->at;
    c->run.offsets = r->offsets ? r->offsets + r->at : NULL;
    c->run.count = 1;
    if (layers) {
        unsigned row = at + r->layer++ * 4;
        r->glyph = sf_u16(f, colr, row);
        c->entry = sf_u16(f, colr, row + 2);
        c->run.ids = &r->glyph;
    } else {
        while (r->at + c->run.count < r->count && !sf_layers(f, colr, r->ids[r->at + c->run.count], &at))
            ++c->run.count;
        c->entry = DW_FOREGROUND;
        c->run.ids = r->ids + r->at;
    }
    c->color = (Color){0};
    if (c->entry != DW_FOREGROUND && sf_palette(f, r->palette, c->entry, 1, &c->color)) c->color = (Color){0};
    return 0;
}
static Hr dw_colors_current(DwColorRuns *r, const DwColorRun **out) {
    if (!out) return POINTER;
    *out = r->valid ? &r->current : NULL;
    return r->valid ? 0 : 0x8000ffff; // E_UNEXPECTED
}
static const void *const dw_color_methods[] = {
    dw_colors_query, retain, release, dw_colors_next, dw_colors_current
};
static void dw_colors_close(Object *o) {
    if (o->methods == dw_color_methods) dw_drop(((DwColorRuns *)o)->face);
}
static Hr dw_translate(Object *factory, float x, float y, const DwGlyphRun *run, const void *description,
                       unsigned measuring, const Matrix *world, unsigned palette, Object **out) {
    (void)factory; (void)description; (void)world;
    if (!out) return POINTER;
    *out = NULL;
    if (!run || !run->face || measuring > 2 || (run->count && !run->ids) || !(run->size > 0)) return BAD_ARG;
    DwSfnt *f = dw_sfnt(run->face);
    if (!f || !sf_colored(f)) return DW_NO_COLOR;
    if (palette >= sf_palettes(f, sf_table(f, SF_CPAL))) return DW_NO_COLOR;
    SfTable colr = sf_table(f, SF_COLR);
    unsigned found = 0, at;
    for (unsigned i = 0; i < run->count && !found; ++i) found = sf_layers(f, colr, run->ids[i], &at);
    if (!found) return DW_NO_COLOR;
    size_t n = run->count;
    DwColorRuns *r = create(NULL, dw_color_methods,
                            sizeof *r + n * (sizeof(Point) + sizeof(float) + sizeof(uint16_t)));
    if (!r) return NO_MEMORY;
    Point *offsets = (Point *)(r + 1);
    r->advances = (float *)(offsets + n);
    r->ids = (uint16_t *)(r->advances + n);
    if (run->offsets) {
        r->offsets = offsets;
        __builtin_memcpy(offsets, run->offsets, n * sizeof *offsets);
    }
    __builtin_memcpy(r->ids, run->ids, n * sizeof *r->ids);
    for (unsigned i = 0; i < n; ++i)
        r->advances[i] = run->advances ? run->advances[i] : sf_metrics(f, r->ids[i]).width * run->size / f->em;
    dw_add(run->face);
    r->face = run->face;
    r->count = run->count;
    r->palette = palette;
    r->x = x;
    r->y = y;
    r->current.run = *run;
    *out = &r->base;
    return 0;
}
