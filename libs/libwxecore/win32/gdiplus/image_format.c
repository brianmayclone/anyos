// SPDX-License-Identifier: MIT
// Pixel formats of programs. Bitmaps keep their pixels as ARGB32 or RGB32.
#include "image.h"

enum { INDEXED1 = 0x30101, INDEXED4 = 0x30402, INDEXED8 = 0x30803, RGB555 = 0x21005, RGB565 = 0x21006, RGB24 = 0x21808, PARGB32 = 0xe200b };

int gp_format_bits(int format) {
    switch (format) {
    case INDEXED1: case INDEXED4: case INDEXED8: case RGB555: case RGB565: case RGB24: case RGB32: case ARGB32: case PARGB32:
        return format >> 8 & 255;
    }
    return 0;
}
int gp_read_row(int format, const u8 *row, int first, int count, const u32 *palette, u32 *out) {
    int bits = gp_format_bits(format);
    if (!bits || (bits <= 8 && !palette)) return 0;
    for (int i = 0, x = first; i < count; ++i, ++x) {
        if (bits <= 8) {
            int shift = 8 - bits - x * bits % 8;
            out[i] = palette[row[x * bits / 8] >> shift & ((1 << bits) - 1)];
        } else if (bits == 16) {
            u32 v = row[2 * x] | (u32)row[2 * x + 1] << 8, b = v & 31, g = format == RGB565 ? v >> 5 & 63 : v >> 5 & 31;
            u32 r = format == RGB565 ? v >> 11 : v >> 10 & 31;
            g = format == RGB565 ? g << 2 | g >> 4 : g << 3 | g >> 2;
            out[i] = 0xff000000u | (r << 3 | r >> 2) << 16 | g << 8 | (b << 3 | b >> 2);
        } else if (bits == 24) out[i] = 0xff000000u | (u32)row[3 * x + 2] << 16 | (u32)row[3 * x + 1] << 8 | row[3 * x];
        else {
            u32 v = row[4 * x] | (u32)row[4 * x + 1] << 8 | (u32)row[4 * x + 2] << 16 | (u32)row[4 * x + 3] << 24, a = v >> 24;
            if (format == RGB32) v |= 0xff000000u;
            if (format == PARGB32 && a < 255) {
                u32 plain = a << 24;
                for (int s = 0; s < 24 && a; s += 8) {
                    u32 c = ((v >> s & 255) * 255 + a / 2) / a;
                    plain |= (c > 255 ? 255 : c) << s;
                }
                v = plain;
            }
            out[i] = v;
        }
    }
    return 1;
}
static void write_row(int format, const u32 *in, int count, const u32 *palette, u8 *row) {
    int bits = gp_format_bits(format);
    if (bits <= 8) {
        u32 last = 0, number = 0;
        __builtin_memset(row, 0, (size_t)(count * bits + 7) / 8);
        for (int i = 0; i < count; ++i) {
            if (!i || in[i] != last) number = gp_nearest(palette + 2, palette[1], last = in[i]);
            row[i * bits / 8] |= (u8)(number << (8 - bits - i * bits % 8));
        }
        return;
    }
    for (int i = 0; i < count; ++i) {
        u32 v = in[i], r = v >> 16 & 255, g = v >> 8 & 255, b = v & 255, a = v >> 24;
        if (bits == 16) {
            v = format == RGB565 ? r >> 3 << 11 | g >> 2 << 5 | b >> 3 : r >> 3 << 10 | g >> 3 << 5 | b >> 3;
            row[2 * i] = (u8)v, row[2 * i + 1] = (u8)(v >> 8);
        } else if (bits == 24) row[3 * i] = (u8)b, row[3 * i + 1] = (u8)g, row[3 * i + 2] = (u8)r;
        else {
            if (format == PARGB32) r = (r * a + 127) / 255, g = (g * a + 127) / 255, b = (b * a + 127) / 255;
            row[4 * i] = (u8)b, row[4 * i + 1] = (u8)g, row[4 * i + 2] = (u8)r, row[4 * i + 3] = (u8)a;
        }
    }
}
static int has_no_alpha(int format) { return format != ARGB32 && format != PARGB32; }
static u32 *row_of(const Bitmap *b, int x, int y) { return b->pixels + (ptrdiff_t)y * b->pitch + x; }
int gp_lock_converted(Bitmap *b, int x, int y, int w, int h, unsigned flags, int format, BitmapData *out) {
    int bits = gp_format_bits(format);
    const u32 *palette = bits && bits <= 8 && format == b->format ? gp_palette(b) : NULL;
    if (bits <= 8 && !palette) return bits ? GP_UNSUPPORTED : GP_INVALID;
    // With flag 4 the program brings the memory along.
    int own = !!(flags & 4), stride = own ? out->stride : (w * bits + 31) / 32 * 4;
    if (own && !out->pixels) return GP_INVALID;
    u8 *rows = malloc(own ? 1 : (size_t)stride * (size_t)h);
    if (!rows) return GP_NO_MEMORY;
    u8 *data = own ? (u8 *)out->pixels : rows;
    // Keep the place in the bitmap for the way back, and whether to go it.
    *out = (BitmapData){(unsigned)w, (unsigned)h, stride, format, (u32 *)(void *)data, (uintptr_t)(row_of(b, x, y) - b->pixels) << 1 | !!(flags & 2)};
    b->converted = rows;
    for (int k = 0; k < h; ++k) {
        const u32 *from = row_of(b, x, y + k);
        u8 *to = data + (ptrdiff_t)k * stride;
        write_row(format, from, w, palette, to);
        for (int i = 3; i < 4 * w && b->rgb && bits == 32; i += 4) to[i] = 255;
    }
    return GP_OK;
}
void gp_unlock_converted(Bitmap *b, const BitmapData *data) {
    u32 *to = b->pixels + ((ptrdiff_t)data->reserved >> 1);
    const u32 *palette = data->format == b->format ? gp_palette(b) : NULL;
    if (data->reserved & 1)
        for (int k = 0; k < (int)data->height; ++k)
            gp_read_row(data->format, (const u8 *)data->pixels + (ptrdiff_t)k * data->stride, 0, (int)data->width, palette ? palette + 2 : NULL, to + (ptrdiff_t)k * b->pitch);
    free(b->converted);
    b->converted = NULL;
}
// Without memory of the caller the bitmap only remembers the format. Pixels
// that are there already are copied, a later change of them is not seen.
int gp_bitmap_convert(int w, int h, int stride, int format, const void *bits, Bitmap **out) {
    int size = gp_format_bits(format);
    if (!size) return GP_INVALID;
    u32 grays[256];
    int most = size <= 8 ? (1 << size) - 1 : 0;
    for (int i = 0; i <= most && most; ++i) grays[i] = 0xff000000u | (u32)(i * 255 / most) * 0x10101u;
    if (bits && (stride < 0 ? -stride : stride) < (w * size + 7) / 8) return GP_INVALID;
    int status = GdipCreateBitmapFromScan0(w, h, 0, has_no_alpha(format) ? RGB32 : ARGB32, NULL, out);
    if (status) return status;
    (*out)->format = format;
    for (int y = 0; y < h && bits; ++y) gp_read_row(format, (const u8 *)bits + (ptrdiff_t)y * stride, 0, w, grays, row_of(*out, 0, y));
    return GP_OK;
}
