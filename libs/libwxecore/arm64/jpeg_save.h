// SPDX-License-Identifier: MIT
// Baseline JFIF, 4:4:4, one uniform quantizer per image. Stream complete chunks to
// IStream without reserving another copy of the input bitmap.
#pragma once

typedef struct {
    void *stream;
    u8 bytes[1024];
    u32 used, bits, count;
    int status;
    u8 quant;
} JpegWriter;

static void jpeg_flush(JpegWriter *w) {
    if (!w->status && w->used) w->status = wxe_write_image(w->stream, w->bytes, w->used);
    w->used = 0;
}
static void jpeg_byte(JpegWriter *w, u8 value) {
    w->bytes[w->used++] = value;
    if (w->used == sizeof w->bytes) jpeg_flush(w);
}
static void jpeg_word(JpegWriter *w, unsigned value) {
    jpeg_byte(w, value >> 8);
    jpeg_byte(w, value);
}
static void jpeg_bytes(JpegWriter *w, const u8 *p, unsigned n) {
    while (n--) jpeg_byte(w, *p++);
}
static void jpeg_bits(JpegWriter *w, unsigned value, unsigned n) {
    w->bits = (w->bits << n) | (value & ((1u << n) - 1));
    w->count += n;
    while (w->count >= 8) {
        w->count -= 8;
        u8 v = w->bits >> w->count;
        jpeg_byte(w, v);
        if (v == 255) jpeg_byte(w, 0);
    }
}

enum { JPEG_QUANT = 6 };
static void jpeg_header(JpegWriter *w, int width, int height) {
    static const u8 jfif[] = {255,216, 255,224,0,16, 'J','F','I','F',0, 1,1,1,0,96,0,96,0,0};
    static const u8 components[] = {3, 1,0x11,0, 2,0x11,0, 3,0x11,0};
    static const u8 scan[] = {255,218,0,12,3, 1,0,2,0,3,0, 0,63,0};
    jpeg_bytes(w, jfif, sizeof jfif);
    jpeg_word(w, 0xffdb);
    jpeg_word(w, 67);
    jpeg_byte(w, 0);
    for (int i = 0; i < 64; ++i) jpeg_byte(w, w->quant);
    jpeg_word(w, 0xffc0);
    jpeg_word(w, 17);
    jpeg_byte(w, 8);
    jpeg_word(w, height);
    jpeg_word(w, width);
    jpeg_bytes(w, components, sizeof components);

    // One pair of canonical Huffman tables. DC categories use four bits.
    // AC uses eight bits for EOB, ZRL, then 16 runs times ten categories.
    jpeg_word(w, 0xffc4);
    jpeg_word(w, 2 + 17 + 12 + 17 + 162);
    jpeg_byte(w, 0);
    for (int i = 1; i <= 16; ++i) jpeg_byte(w, i == 4 ? 12 : 0);
    for (int i = 0; i < 12; ++i) jpeg_byte(w, i);
    jpeg_byte(w, 16);
    for (int i = 1; i <= 16; ++i) jpeg_byte(w, i == 8 ? 162 : 0);
    jpeg_byte(w, 0);
    jpeg_byte(w, 0xf0);
    for (int run = 0; run < 16; ++run)
        for (int n = 1; n <= 10; ++n) jpeg_byte(w, run * 16 + n);
    jpeg_bytes(w, scan, sizeof scan);
}

static unsigned jpeg_category(int v) {
    unsigned n = 0;
    for (unsigned a = v < 0 ? -v : v; a; a >>= 1) ++n;
    return n;
}

// Orthonormal 8-point DCT in Q14, rows indexed by frequency.
static const short jpeg_basis[8][8] = {
    {5793, 5793, 5793, 5793, 5793, 5793, 5793, 5793},
    {8035, 6811, 4551, 1598, -1598, -4551, -6811, -8035},
    {7568, 3135, -3135, -7568, -7568, -3135, 3135, 7568},
    {6811, -1598, -8035, -4551, 4551, 8035, 1598, -6811},
    {5793, -5793, -5793, 5793, 5793, -5793, -5793, 5793},
    {4551, -8035, 1598, 6811, -6811, -1598, 8035, -4551},
    {3135, -7568, 7568, -3135, -3135, 7568, -7568, 3135},
    {1598, -4551, 6811, -8035, 8035, -6811, 4551, -1598},
};

static void jpeg_block(JpegWriter *w, const int samples[64], int *previous) {
    static const u8 order[64] = {
         0, 1, 8,16, 9, 2, 3,10, 17,24,32,25,18,11, 4, 5,
        12,19,26,33,40,48,41,34, 27,20,13, 6, 7,14,21,28,
        35,42,49,56,57,50,43,36, 29,22,15,23,30,37,44,51,
        58,59,52,45,38,31,39,46, 53,60,61,54,47,55,62,63
    };
    int rows[8][8];
    for (int y = 0; y < 8; ++y)
        for (int u = 0; u < 8; ++u) {
            int sum = 0;
            for (int x = 0; x < 8; ++x) sum += samples[8*y+x] * jpeg_basis[u][x];
            rows[y][u] = sum;
        }
    unsigned zeros = 0;
    for (int k = 0; k < 64; ++k) {
        int u = order[k] % 8, v = order[k] / 8;
        long long sum = 0;
        for (int y = 0; y < 8; ++y) sum += (long long)rows[y][u] * jpeg_basis[v][y];
        const long long step = w->quant * (1LL << 28);
        int value = (int)((sum + (sum < 0 ? -step/2 : step/2)) / step);
        if (k == 0) {
            int dc = value;
            value -= *previous;
            *previous = dc;
            jpeg_bits(w, jpeg_category(value), 4);
        } else {
            if (!value) { ++zeros; continue; }
            while (zeros >= 16) { jpeg_bits(w, 1, 8); zeros -= 16; }
            jpeg_bits(w, 2 + zeros * 10 + jpeg_category(value) - 1, 8);
            zeros = 0;
        }
        jpeg_bits(w, value < 0 ? value - 1 : value, jpeg_category(value));
    }
    if (zeros) jpeg_bits(w, 0, 8);
}

static int save_jpeg_quant(void *stream, const Bitmap *b, u8 quant) {
    if (b->width < 1 || b->height < 1 || b->width > MAX_SIDE || b->height > MAX_SIDE) return INVALID;
    JpegWriter w = {.stream = stream, .quant = quant};
    jpeg_header(&w, b->width, b->height);
    int dc[3] = {0};
    for (int by = 0; by < b->height; by += 8)
        for (int bx = 0; bx < b->width; bx += 8) {
            int samples[3][64];
            for (int i = 0; i < 64; ++i) {
                int y = by + i / 8, x = bx + i % 8;
                if (y >= b->height) y = b->height - 1;
                if (x >= b->width) x = b->width - 1;
                u32 pixel = b->pixels[(size_t)y * b->pitch + x];
                int r = pixel >> 16 & 255, g = pixel >> 8 & 255, blue = pixel & 255;
                samples[0][i] = ((19595*r + 38470*g + 7471*blue + 32768) >> 16) - 128;
                samples[1][i] = (-11059*r - 21709*g + 32768*blue + 32767) >> 16;
                samples[2][i] = (32768*r - 27439*g - 5329*blue + 32767) >> 16;
            }
            for (int c = 0; c < 3; ++c) jpeg_block(&w, samples[c], &dc[c]);
            if (w.status) return w.status;
        }
    if (w.count) jpeg_bits(&w, 255, 8 - w.count);
    jpeg_word(&w, 0xffd9);
    jpeg_flush(&w);
    return w.status;
}

static int save_jpeg(void *stream, const Bitmap *b) {
    return save_jpeg_quant(stream, b, JPEG_QUANT);
}

// Win64 EncoderParameters aligns the first EncoderParameter at offset 8.
static int jpeg_quality(const u32 *params, u8 *quant) {
    static const u32 quality_guid[4] = {0x1d5be4b5, 0x452dfa4a, 0xb35ddd9c, 0xebe70551};
    if (*params != 1) return UNSUPPORTED;
    for (int i = 0; i < 4; ++i)
        if (params[2+i] != quality_guid[i]) return UNSUPPORTED;
    if (params[6] != 1 || params[7] != 4) return INVALID; // one ULONG
    const u32 *value;
    __builtin_memcpy(&value, params + 8, sizeof value);
    if (!value) return INVALID;
    u32 quality;
    __builtin_memcpy(&quality, value, sizeof quality);
    if (quality > 100) return INVALID;
    // Inverse scaling below 50, linear above. Preserve step 6 at 75.
    u32 step = quality < 50 ? 600 / (quality ? quality : 1) : (12 * (100 - quality) + 25) / 50;
    *quant = step > 255 ? 255 : step ? step : 1;
    return OK;
}
