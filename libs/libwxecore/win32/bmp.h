// SPDX-License-Identifier: MIT
// Decode uncompressed bitmap files with 1, 4, 8, 16, 24 or 32 bits per pixel.
// The result is a top-down array of opaque 0xffRRGGBB pixels.
#pragma once
static u32 bmp_u32(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static int bmp_decode(const u8 *p, u32 size, u32 max_side, u32 *width, u32 *height, u32 **pixels) {
    enum { FORMAT = 13, MEMORY = 3 }; // UnknownImageFormat, OutOfMemory
    if (size < 54 || p[0] != 'B' || p[1] != 'M') return FORMAT;
    u32 data = bmp_u32(p + 10), header = bmp_u32(p + 14), w = bmp_u32(p + 18), rows = bmp_u32(p + 22);
    u32 bits = p[28] | p[29] << 8, compression = bmp_u32(p + 30), used = bmp_u32(p + 46);
    int top_down = (int)rows < 0;
    u32 h = top_down ? 0 - rows : rows;
    if (header < 40 || header > size - 14 || !w || !h || w > max_side || h > max_side) return FORMAT;
    if (bits != 1 && bits != 4 && bits != 8 && bits != 16 && bits != 24 && bits != 32) return FORMAT;
    const u8 *palette = p + 14 + header;
    if (compression == 3) { // BI_BITFIELDS is accepted for the plain layouts only.
        if (size < 66 || (bits != 32 && bits != 16)) return FORMAT;
        u32 red = bmp_u32(p + 54), green = bmp_u32(p + 58), blue = bmp_u32(p + 62);
        if (bits == 32 ? red != 0xff0000 || green != 0xff00 || blue != 0xff
                       : red != 0x7c00 || green != 0x3e0 || blue != 0x1f) return FORMAT;
    } else if (compression) {
        return FORMAT;
    }
    u32 colors = bits <= 8 ? 1u << bits : 0;
    if (used && used < colors) colors = used;
    u32 stride = (w * bits + 31) / 32 * 4; // At most 32 KB with sides up to 8192.
    if (data > size || (uint64_t)stride * h > size - data || colors * 4 > size - 14 - header) return FORMAT;
    u32 *out = malloc((size_t)w * h * 4);
    if (!out) return MEMORY;
    for (u32 y = 0; y < h; ++y) {
        const u8 *row = p + data + (size_t)stride * (top_down ? y : h - 1 - y);
        for (u32 x = 0; x < w; ++x) {
            u32 v;
            if (bits <= 8) {
                u32 index = row[x * bits / 8] >> (8 - bits - x * bits % 8) & ((1u << bits) - 1);
                v = index < colors ? bmp_u32(palette + index * 4) : 0;
            } else if (bits == 16) {
                u32 c = row[x * 2] | row[x * 2 + 1] << 8, r = c >> 10 & 31, g = c >> 5 & 31, b = c & 31;
                v = (r << 3 | r >> 2) << 16 | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2);
            } else {
                const u8 *q = row + x * bits / 8;
                v = q[0] | q[1] << 8 | q[2] << 16;
            }
            out[(size_t)y * w + x] = v | 0xff000000u;
        }
    }
    *width = w;
    *height = h;
    *pixels = out;
    return 0;
}
