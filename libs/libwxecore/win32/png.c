// SPDX-License-Identifier: MIT
// Noninterlaced PNGs embedded in RT_ICON and GDI+ image streams. Keep
// decoding and allocations in the PE process alongside the FDI inflater.
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#endif
#define Z_SOLO
#include "../../../third_party/libgit2/deps/zlib/zlib.h"
void *malloc(size_t);
void free(void *);

static void *alloc_bytes(void *unused, unsigned n, unsigned width) {
    (void)unused;
    return width && n <= UINT32_MAX / width ? malloc(n * width) : NULL;
}
static void free_bytes(void *unused, void *data) {
    (void)unused;
    free(data);
}
static u32 be(const u8 *p) { return ((u32)p[0] << 24) | (p[1] << 16) | (p[2] << 8) | p[3]; }
static int magnitude(int n) { return n < 0 ? -n : n; }
static u8 paeth(int x, int y, int corner) {
    int a = magnitude(y - corner), b = magnitude(x - corner), c = magnitude(x + y - 2 * corner);
    return a <= b && a <= c ? x : b <= c ? y : corner;
}
static int unfilter(u8 *row, const u8 *prev, u32 width, u32 step) {
    u32 filter = *row++;
    if (filter > 4)
        return 0;
    for (u32 j = 0; filter && j < width; ++j) {
        u8 left = j < step ? 0 : row[j - step], above = prev ? prev[j] : 0;
        u8 corner = prev && j >= step ? prev[j - step] : 0;
        row[j] += filter == 1   ? left
                  : filter == 2 ? above
                  : filter == 3 ? (left + above) / 2
                                : paeth(left, above, corner);
    }
    return 1;
}

// GDI+ status codes. Only publish pixels after validating every row.
static int decode_png(const u8 *p, u32 size, u32 max_side, u32 *width, u32 *height, u32 **pixels, int stream) {
    enum { OOM = 3, BAD = 13 };
    *pixels = NULL;
    if (size < 45 || size > 32 * 1024 * 1024 || be(p) != 0x89504e47 || be(p + 4) != 0x0d0a1a0a ||
        be(p + 8) != 13 || be(p + 12) != 0x49484452 || p[26] || p[27] || p[28])
        return BAD;
    u32 w = be(p + 16), h = be(p + 20), depth = p[24], kind = p[25];
    if (!w || !h || w > max_side || h > max_side || w > 8192 || h > 8192 || w * h > 16777216)
        return BAD;
    u32 step = kind == 6 ? 4 : kind == 2 ? 3 : kind == 4 ? 2 : 1;
    if ((kind != 0 && kind != 2 && kind != 3 && kind != 4 && kind != 6) ||
        (depth != 8 && !(kind == 3 && (depth == 1 || depth == 2 || depth == 4))))
        return BAD;
    u32 stride = (w * step * depth + 7) / 8;
    u32 raw_size = (stride + 1) * h;
    u8 *packed = malloc(size), *raw = NULL;
    u32 *argb = NULL, used = 0, colors = 0, alphas = 0;
    const u8 *palette = NULL, *alpha = NULL;
    int ended = 0, after_data = 0, have_data = 0, result = BAD;
    if (!packed)
        return OOM;
    for (u32 off = 8; off <= size - 12;) {
        u32 n = be(p + off), type = be(p + off + 4);
        const u8 *chunk = p + off + 8;
        if (n > size - off - 12 || crc32(0, chunk - 4, n + 4) != be(chunk + n))
            goto done;
        if (type == 0x49444154) { // IDAT
            if (after_data || (kind == 3 && !colors))
                goto done;
            have_data = 1;
            __builtin_memcpy(packed + used, chunk, n);
            used += n;
        } else {
            if (have_data)
                after_data = 1;
            if (type == 0x504c5445) { // PLTE
                if (palette || have_data || alpha || !n || n % 3 || n > 768 || kind == 0 || kind == 4 ||
                    (kind == 3 && n / 3 > (1u << depth)))
                    goto done;
                palette = chunk;
                colors = n / 3;
            } else if (type == 0x74524e53) { // tRNS
                if (alpha || have_data || !n ||
                    (kind == 0   ? n != 2
                     : kind == 2 ? n != 6
                                 : kind != 3 || n > colors))
                    goto done;
                alpha = chunk;
                alphas = n;
            } else if (type == 0x49454e44) {
                if (n || !used || (!stream && off + 12 != size))
                    goto done;
                ended = 1;
                break;
            } else if (off != 8 && !(chunk[-4] & 32))
                goto done; // unknown critical chunk
        }
        off += n + 12;
    }
    if (!ended)
        goto done;
    raw = malloc(raw_size);
    if (!raw) {
        result = OOM;
        goto done;
    }
    z_stream z = {0};
    z.zalloc = alloc_bytes;
    z.zfree = free_bytes;
    if (inflateInit(&z) != Z_OK) {
        result = OOM;
        goto done;
    }
    z.next_in = packed;
    z.avail_in = used;
    z.next_out = raw;
    z.avail_out = raw_size;
    int ok = inflate(&z, Z_FINISH) == Z_STREAM_END && !z.avail_in && !z.avail_out;
    inflateEnd(&z);
    if (!ok)
        goto done;
    argb = malloc(w * h * 4);
    if (!argb) {
        result = OOM;
        goto done;
    }
    const u8 *prev = NULL;
    for (u32 y = 0; y < h; ++y) {
        u8 *row = raw + y * (stride + 1);
        if (!unfilter(row, prev, stride, step))
            goto done;
        prev = ++row;
        for (u32 x = 0; x < w; ++x) {
            u32 a = 255, r, g, b;
            if (kind == 3) {
                u32 bit = x * depth;
                u32 i = (row[bit / 8] >> (8 - depth - (bit & 7))) & ((1u << depth) - 1);
                if (i >= colors)
                    goto done;
                r = palette[3 * i];
                g = palette[3 * i + 1];
                b = palette[3 * i + 2];
                if (i < alphas)
                    a = alpha[i];
            } else {
                const u8 *src = row + x * step;
                r = src[0];
                g = step < 3 ? r : src[1];
                b = step < 3 ? r : src[2];
                if (kind == 4 || kind == 6)
                    a = src[step - 1];
                else if (alpha && !alpha[0] && alpha[1] == r &&
                         (kind == 0 || (!alpha[2] && alpha[3] == g && !alpha[4] && alpha[5] == b)))
                    a = 0;
            }
            argb[y * w + x] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    *width = w;
    *height = h;
    *pixels = argb;
    argb = NULL;
    result = 0;
done:
    free(packed);
    if (raw)
        free(raw);
    if (argb)
        free(argb);
    return result;
}

int wxe_png(const u8 *p, u32 size, u32 max_side, u32 *width, u32 *height, u32 **pixels) {
    return decode_png(p, size, max_side, width, height, pixels, 0);
}

// A GDI+ stream may extend past the image. Stop at the first validated
// IEND, keeping the exact length requirement for icon resources.
int wxe_png_stream(const u8 *p, u32 size, u32 max_side, u32 *width, u32 *height, u32 **pixels) {
    return decode_png(p, size, max_side, width, height, pixels, 1);
}

static void put_be(u8 *p, u32 value) {
    p[0] = value >> 24;
    p[1] = value >> 16;
    p[2] = value >> 8;
    p[3] = value;
}
static void png_chunk(u8 *p, u32 kind, u32 size) {
    put_be(p, size);
    put_be(p + 4, kind);
    put_be(p + 8 + size, crc32(0, p + 4, size + 4));
}

// Emit RGBA rows directly into zlib so only one extra scan line is needed.
// Keep encoded streams within the decoder's existing 32 MiB limit.
int wxe_write_image(void *, const u8 *, u32);
// A resolution in dots per inch other than zero goes into the file.
int wxe_save_png_at(void *stream, const u32 *pixels, int width, int height, int pitch, int rgb, double dpi_x,
                    double dpi_y) {
    enum { LIMIT = 32 * 1024 * 1024, PHYSICAL = 21, TRAILER = 4 + 12 };
    const u32 HEADER = 8 + 25 + 8 + (dpi_x > 0 && dpi_y > 0 ? PHYSICAL : 0);
    if (width < 1 || height < 1 || width > 16384 || height > 16384)
        return 2;
    u32 stride = 1 + width * 4;
    z_stream z = {0};
    z.zalloc = alloc_bytes;
    z.zfree = free_bytes;
    if (deflateInit(&z, Z_BEST_SPEED) != Z_OK)
        return 3;
    u32 bound = deflateBound(&z, stride * height);
    if (bound > LIMIT - HEADER - TRAILER)
        bound = LIMIT - HEADER - TRAILER;
    u8 *data = malloc(HEADER + bound + TRAILER), *row = malloc(stride);
    int status = 3;
    if (!data || !row)
        goto done;
    put_be(data, 0x89504e47);
    put_be(data + 4, 0x0d0a1a0a);
    put_be(data + 16, width);
    put_be(data + 20, height);
    data[24] = 8;
    data[25] = 6;
    data[26] = data[27] = data[28] = 0;
    png_chunk(data + 8, 0x49484452, 13);
    if (dpi_x > 0 && dpi_y > 0) {
        put_be(data + 41, (u32)(dpi_x / .0254 + .5)); // dots per meter
        put_be(data + 45, (u32)(dpi_y / .0254 + .5));
        data[49] = 1;
        png_chunk(data + 33, 0x70485973, 9);
    }
    z.next_out = data + HEADER;
    z.avail_out = bound;
    row[0] = 0;
    for (int y = 0; y < height; y++) {
        const u32 *src = pixels + y * pitch;
        for (int x = 0; x < width; x++) {
            u32 pixel = src[x];
            row[1 + x * 4] = pixel >> 16;
            row[2 + x * 4] = pixel >> 8;
            row[3 + x * 4] = pixel;
            row[4 + x * 4] = rgb ? 255 : pixel >> 24;
        }
        z.next_in = row;
        z.avail_in = stride;
        if (deflate(&z, Z_NO_FLUSH) != Z_OK || z.avail_in)
            goto done;
    }
    if (deflate(&z, Z_FINISH) != Z_STREAM_END)
        goto done;
    png_chunk(data + HEADER - 8, 0x49444154, z.total_out);
    png_chunk(data + HEADER + z.total_out + 4, 0x49454e44, 0);
    status = wxe_write_image(stream, data, HEADER + z.total_out + TRAILER);
done:
    deflateEnd(&z);
    free(row);
    free(data);
    return status;
}
int wxe_save_png(void *stream, const u32 *pixels, int width, int height, int pitch, int rgb) {
    return wxe_save_png_at(stream, pixels, width, height, pitch, rgb, 0, 0);
}
