// SPDX-License-Identifier: MIT
// Color glyphs of the OpenType tables COLR version 0 and CPAL: a glyph is a
// stack of plain glyphs, each filled with an entry of a palette.
#define SF_COLR SF_TAG('C','O','L','R')
#define SF_CPAL SF_TAG('C','P','A','L')
enum { DW_NO_COLOR = 0x8898500c, DW_FOREGROUND = 0xffff };

static unsigned sf_palettes(const DwSfnt *f, SfTable cpal) {
    return cpal.size >= 12 ? sf_u16(f, cpal, 4) : 0;
}
static int sf_colored(const DwSfnt *f) {
    SfTable colr = sf_table(f, SF_COLR);
    return colr.size >= 14 && sf_u16(f, colr, 2) && sf_palettes(f, sf_table(f, SF_CPAL));
}
// The number of layers of a glyph and the position of the first one.
static unsigned sf_layers(const DwSfnt *f, SfTable colr, unsigned id, unsigned *at) {
    unsigned bases = sf_u32(f, colr, 4), lo = 0, hi = sf_u16(f, colr, 2), all = sf_u16(f, colr, 12);
    if (bases >= colr.size || sf_u32(f, colr, 8) >= colr.size) return 0;
    while (lo < hi) {
        unsigned mid = lo + (hi - lo) / 2, row = bases + mid * 6, glyph = sf_u16(f, colr, row);
        if (id < glyph) hi = mid;
        else if (id > glyph) lo = mid + 1;
        else {
            unsigned first = sf_u16(f, colr, row + 2), n = sf_u16(f, colr, row + 4);
            if (first >= all) return 0;
            *at = sf_u32(f, colr, 8) + first * 4;
            return n < all - first ? n : all - first;
        }
    }
    return 0;
}
static Hr sf_palette(const DwSfnt *f, unsigned palette, unsigned first, unsigned n, Color *out) {
    SfTable cpal = sf_table(f, SF_CPAL);
    unsigned entries = sf_u16(f, cpal, 2), colors = sf_u32(f, cpal, 8);
    if (palette >= sf_palettes(f, cpal)) return DW_NO_COLOR;
    if (first > entries || n > entries - first || (n && !out) || colors > cpal.size) return BAD_ARG;
    SfTable records = {cpal.at + colors, cpal.size - colors};
    unsigned start = sf_u16(f, cpal, 12 + palette * 2) + first;
    for (unsigned i = 0; i < n; ++i) {
        const uint8_t *p = sf_bytes(f, records, (start + i) * 4, 4); // BGRA
        out[i] = p ? (Color){p[2] / 255.f, p[1] / 255.f, p[0] / 255.f, p[3] / 255.f} : (Color){0};
    }
    return 0;
}
static int dw_is_color(Object *o) { DwSfnt *f = dw_sfnt(o); return f && sf_colored(f); }
static unsigned dw_palette_count(Object *o) {
    DwSfnt *f = dw_sfnt(o);
    return f && sf_colored(f) ? sf_palettes(f, sf_table(f, SF_CPAL)) : 0;
}
static unsigned dw_palette_size(Object *o) {
    DwSfnt *f = dw_sfnt(o);
    return f && sf_colored(f) ? sf_u16(f, sf_table(f, SF_CPAL), 2) : 0;
}
static Hr dw_palette(Object *o, unsigned palette, unsigned first, unsigned n, Color *out) {
    DwSfnt *f = dw_sfnt(o);
    return f && sf_colored(f) ? sf_palette(f, palette, first, n, out) : DW_NO_COLOR;
}
