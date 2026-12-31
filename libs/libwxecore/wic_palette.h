// SPDX-License-Identifier: MIT
// IWICPalette with colours of the program and the fixed grey ones. Images of
// this component have no palette, but programs create one to ask for it.
enum { PALETTE_CUSTOM = 0, PALETTE_BLACK_WHITE = 2, PALETTE_GRAY_4 = 10, PALETTE_GRAY_16, PALETTE_GRAY_256 };
typedef struct {
    Object base;
    unsigned type, count, colors[256];
} Palette;
static const void *const palette_methods[13];
static Hr palette_query(Object *o, const Guid *id, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    if (!same(id, &unknown) && !wic_id(id, 0x40)) return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static Hr palette_create(Object *factory, Palette **out) {
    (void)factory;
    if (!out) return POINTER;
    GFX_COUNT(GS_WIC_PALETTE);
    *out = create(palette_methods, sizeof **out);
    return *out ? 0 : MEMORY;
}
static Hr palette_predefined(Palette *p, unsigned type, int transparent) {
    unsigned count = type == PALETTE_BLACK_WHITE ? 2 : type == PALETTE_GRAY_4 ? 4 : type == PALETTE_GRAY_16 ? 16 :
        type == PALETTE_GRAY_256 ? 256 : 0;
    if (!type || type > PALETTE_GRAY_256) return INVALID;
    if (!count) return unsupported(); // colours for halftones
    for (unsigned i = 0; i < count; ++i) p->colors[i] = 0xff000000u | i * (255 / (count - 1)) * 0x010101u;
    if (transparent && count < 256) p->colors[count++] = 0;
    p->type = type, p->count = count;
    return 0;
}
static Hr palette_custom(Palette *p, const unsigned *colors, unsigned count) {
    if (!colors || !count || count > 256) return INVALID;
    for (unsigned i = 0; i < count; ++i) p->colors[i] = colors[i];
    p->type = PALETTE_CUSTOM, p->count = count;
    return 0;
}
static Hr palette_colors(Palette *p, unsigned cap, unsigned *out, unsigned *actual) {
    if (!out || !actual) return INVALID;
    if (!p->count) return NOT_READY;
    *actual = cap < p->count ? cap : p->count;
    for (unsigned i = 0; i < *actual; ++i) out[i] = p->colors[i];
    return 0;
}
// The other palette may be an object of the program.
static Hr palette_from(Palette *p, Object *source) {
    unsigned colors[256], count, type;
    if (!source) return INVALID;
    Hr hr = CALL(source,7,unsigned *)(source, &type);
    if (!hr) hr = CALL(source,9,unsigned,unsigned *,unsigned *)(source, 256, colors, &count);
    if (!hr) hr = palette_custom(p, colors, count);
    if (!hr) p->type = type;
    return hr;
}
static Hr palette_type(Palette *p, unsigned *out) {
    if (!out) return INVALID;
    *out = p->type;
    return 0;
}
static Hr palette_count(Palette *p, unsigned *out) {
    if (!out) return INVALID;
    *out = p->count;
    return 0;
}
static Hr palette_black_white(Palette *p, int *out) {
    if (!out) return INVALID;
    *out = p->type == PALETTE_BLACK_WHITE;
    return 0;
}
static Hr palette_gray(Palette *p, int *out) {
    if (!out) return INVALID;
    *out = p->type >= PALETTE_GRAY_4 && p->type <= PALETTE_GRAY_256;
    return 0;
}
static Hr palette_alpha(Palette *p, int *out) {
    if (!out) return INVALID;
    *out = 0;
    for (unsigned i = 0; i < p->count; ++i) *out |= p->colors[i] < 0xff000000u;
    return 0;
}
static const void *const palette_methods[] = {
    palette_query, retain, release, palette_predefined, palette_custom, NO(4), palette_from,
    palette_type, palette_count, palette_colors, palette_black_white, palette_gray, palette_alpha
};
