// SPDX-License-Identifier: MIT
// Palettes, formats with a palette, and how often every brightness occurs.
// Bitmaps keep colors; a palette gives each of them its number.
#include "image.h"

enum { HAS_ALPHA = 1, GRAY_SCALE = 2, HALFTONE = 4 };
static u32 *pixel_at(const Bitmap *b, int x, int y) { return b->pixels + (ptrdiff_t)y * b->pitch + x; }
static int distance(u32 a, u32 b) {
    int sum = 0;
    for (int s = 0; s < 32; s += 8) {
        int d = (int)(a >> s & 255) - (int)(b >> s & 255);
        sum += d * d;
    }
    return sum;
}
u32 gp_nearest(const u32 *entries, u32 count, u32 color) {
    u32 best = 0;
    int least = 0x7fffffff;
    for (u32 i = 0; i < count && least; ++i) {
        int d = distance(entries[i], color);
        if (d < least) least = d, best = i;
    }
    return best;
}
static void grays(u32 *palette, u32 count) {
    palette[0] = GRAY_SCALE, palette[1] = count;
    for (u32 i = 0; i < count; ++i) palette[2 + i] = 0xff000000u | i * 255 / (count - 1) * 0x10101u;
}
const u32 *gp_palette(Bitmap *b) {
    int bits = b->format ? gp_format_bits(b->format) : 32;
    if (bits > 8) return NULL;
    if (!b->palette && (b->palette = malloc((2 + 256) * 4))) grays(b->palette, 1u << bits);
    return b->palette;
}
int gp_palette_copy(const Bitmap *from, Bitmap *to) {
    if (!from->palette) return GP_OK;
    u32 *copy = malloc((2 + 256) * 4);
    if (!copy) return GP_NO_MEMORY;
    __builtin_memcpy(copy, from->palette, (2 + from->palette[1]) * 4);
    to->palette = copy;
    return GP_OK;
}
int WIN(GdipGetImagePaletteSize, 8) GdipGetImagePaletteSize(Bitmap *b, int *out) {
    if (!b || !out) return GP_INVALID;
    const u32 *p = gp_palette(b);
    *out = p ? (int)(8 + 4 * p[1]) : 12;
    return GP_OK;
}
int WIN(GdipGetImagePalette, 12) GdipGetImagePalette(Bitmap *b, u32 *out, int size) {
    if (!b || !out || size < 8) return GP_INVALID;
    const u32 *p = gp_palette(b);
    out[0] = out[1] = 0;
    if (!p) return GP_OK;
    if (size < (int)(8 + 4 * p[1])) return GP_INVALID;
    __builtin_memcpy(out, p, 8 + 4 * p[1]);
    return GP_OK;
}
// The numbers of the pixels stay, their colors change.
int WIN(GdipSetImagePalette, 8) GdipSetImagePalette(Bitmap *b, const u32 *palette) {
    if (!b || !palette || !palette[1] || palette[1] > 256) return GP_INVALID;
    const u32 *old = b->pixels ? gp_palette(b) : NULL;
    if (!old) return GP_OK;
    u32 fresh[2 + 256] = {0}, count = old[1];
    __builtin_memcpy(fresh, palette, 8 + 4 * palette[1]);
    fresh[1] = count;
    for (int y = 0; y < b->height; ++y)
        for (int x = 0; x < b->width; ++x) {
            u32 *p = pixel_at(b, x, y);
            *p = fresh[2 + gp_nearest(old + 2, count, *p)];
        }
    __builtin_memcpy(b->palette, fresh, 8 + 4 * count);
    return GP_OK;
}

// The colors of the picture itself if there are few enough of them.
static u32 own_colors(const Bitmap *b, u32 most, u32 *out) {
    u32 n = 0, last = 0;
    for (int y = 0; y < b->height; ++y)
        for (int x = 0; x < b->width; ++x) {
            u32 c = *pixel_at(b, x, y) | (b->rgb ? 0xff000000u : 0), i = 0;
            if (n && c == last) continue;
            last = c;
            while (i < n && out[i] != c) ++i;
            if (i < n) continue;
            if (n == most) return 0;
            out[n++] = c;
        }
    return n;
}
static u32 cube(u32 *out, u32 side) {
    u32 n = 0;
    for (u32 r = 0; r < side; ++r)
        for (u32 g = 0; g < side; ++g)
            for (u32 b = 0; b < side; ++b)
                out[n++] = 0xff000000u | r * 255 / (side - 1) << 16 | g * 255 / (side - 1) << 8 | b * 255 / (side - 1);
    return n;
}
int WIN(GdipInitializePalette, 20) GdipInitializePalette(u32 *palette, int kind, int wanted, int clear, const Bitmap *b) {
    if (!palette || kind < 0 || kind > 9) return GP_INVALID;
    if (!kind) return GP_OK; // the program filled it in
    u32 room = palette[1], n = 0, *out = palette + 2, colors[256];
    if (kind == 1) {
        if (!b || !b->pixels || wanted < 2 || wanted > 256) return GP_INVALID;
        u32 most = (u32)wanted - !!clear;
        n = own_colors(b, most, colors);
        if (!n) for (u32 side = 6; side > 1 && !n; --side)
            if (side * side * side <= most) n = cube(colors, side);
        if (!n) colors[n++] = 0xff000000u, colors[n++] = 0xffffffffu;
    } else if (kind == 2) colors[n++] = 0xff000000u, colors[n++] = 0xffffffffu;
    else n = cube(colors, kind == 3 ? 2 : kind == 4 || kind == 5 ? 3 : kind == 6 ? 4 : kind == 7 ? 5 : 6);
    if (clear && n < 256) colors[n++] = 0;
    if (room < n) return GP_INVALID;
    __builtin_memcpy(out, colors, n * 4);
    palette[0] = kind == 1 ? 0 : HALFTONE;
    palette[0] |= clear ? HAS_ALPHA : 0;
    palette[1] = n;
    return GP_OK;
}
int WIN(GdipBitmapConvertFormat, 24)
    GdipBitmapConvertFormat(Bitmap *b, int format, int dither, int kind, const u32 *palette, float alpha) {
    int bits = gp_format_bits(format);
    if (!b || !b->pixels || !bits || dither < 0 || dither > 10) return GP_INVALID;
    if (b->busy) return 4;
    (void)kind;
    u32 *own = NULL;
    if (bits <= 8) {
        if (!palette || !palette[1] || palette[1] > 1u << bits) return GP_INVALID;
        if (!(own = malloc((2 + 256) * 4))) return GP_NO_MEMORY;
        __builtin_memcpy(own, palette, 8 + 4 * palette[1]);
    }
    u32 limit = alpha > 0 ? (u32)(alpha * 255 / 100) : 0;
    int solid = bits > 8 && !(format & 0x40000); // PixelFormatAlpha
    for (int y = 0; y < b->height; ++y) {
        u32 from = 0, to = 0;
        for (int x = 0; x < b->width; ++x) {
            u32 *p = pixel_at(b, x, y), c = *p | (b->rgb ? 0xff000000u : 0);
            if (own && x && c == from) { *p = to; continue; }
            from = c;
            if (own) c = c >> 24 < limit && own[0] & HAS_ALPHA ? 0 : own[2 + gp_nearest(own + 2, own[1], c)];
            else if (solid) c |= 0xff000000u;
            *p = to = c;
        }
    }
    if (b->palette) free(b->palette);
    b->palette = own, b->format = format, b->rgb = solid;
    return GP_OK;
}

int WIN(GdipBitmapGetHistogramSize, 8) GdipBitmapGetHistogramSize(int format, u32 *out) {
    if (!out || format < 0 || format > 7) return GP_INVALID;
    *out = 256;
    return GP_OK;
}
int WIN(GdipBitmapGetHistogram, 28)
    GdipBitmapGetHistogram(const Bitmap *b, int format, u32 entries, u32 *c0, u32 *c1, u32 *c2, u32 *c3) {
    // Shifts of the channels: ARGB, PARGB, RGB, gray (32), blue, green, red, alpha.
    static const signed char shifts[8][4] = {{24, 16, 8, 0}, {24, 16, 8, 0}, {16, 8, 0, -1}, {32, -1, -1, -1},
                                             {0, -1, -1, -1}, {8, -1, -1, -1}, {16, -1, -1, -1}, {24, -1, -1, -1}};
    u32 *out[4] = {c0, c1, c2, c3};
    if (!b || !b->pixels || format < 0 || format > 7 || entries != 256) return GP_INVALID;
    for (int i = 0; i < 4; ++i) {
        if ((shifts[format][i] >= 0) != (out[i] != NULL)) return GP_INVALID;
        if (out[i]) __builtin_memset(out[i], 0, 256 * 4);
    }
    for (int y = 0; y < b->height; ++y)
        for (int x = 0; x < b->width; ++x) {
            u32 c = *pixel_at(b, x, y) | (b->rgb ? 0xff000000u : 0), a = c >> 24;
            for (int i = 0; i < 4 && out[i]; ++i) {
                int s = shifts[format][i];
                u32 v = s == 32 ? ((c >> 16 & 255) * 299 + (c >> 8 & 255) * 587 + (c & 255) * 114 + 500) / 1000 : c >> s & 255;
                if (format == 1 && s != 24) v = (v * a + 127) / 255;
                ++out[i][v];
            }
        }
    return GP_OK;
}
