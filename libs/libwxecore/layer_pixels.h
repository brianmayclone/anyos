// SPDX-License-Identifier: MIT
// Pixels of UpdateLayeredWindow, for both pointer sizes.
#pragma once
#include <emmintrin.h>
#include <stdint.h>
typedef struct {
    uint32_t key;           // 0xRRGGBB
    int keyed, own;         // compare with the key; use the opacity of each pixel
    unsigned opacity;       // of the whole picture, up to 255
} LayerMix;

// Program pixels carry premultiplied colors. The desktop keeps them apart.
static inline uint32_t layer_pixel(uint32_t c, LayerMix mix) {
    unsigned a = mix.own ? c >> 24 : 255;
    uint32_t rgb = c & 0xffffff;
    if (!a || (mix.keyed && rgb == mix.key)) return 0;
    if (a < 255) {
        rgb = 0;
        for (int i = 0; i < 24; i += 8) {
            unsigned v = ((c >> i & 255) * 255 + a / 2) / a;
            rgb |= (v > 255 ? 255u : v) << i;
        }
    }
    return rgb | (a * mix.opacity + 127) / 255 << 24;
}
// n pixels in a row. Most pictures are opaque or empty nearly everywhere, so
// four such pixels go in one step.
static inline void layer_row(uint32_t *out, const uint32_t *in, int n, LayerMix mix) {
    int x = 0;
    if (!mix.keyed && mix.opacity == 255) {
        __m128i full = _mm_set1_epi32((int)0xff000000u), none = _mm_setzero_si128();
        for (; x + 4 <= n; x += 4) {
            __m128i c = _mm_loadu_si128((const __m128i *)(in + x));
            if (!mix.own) c = _mm_or_si128(c, full);
            __m128i a = _mm_and_si128(c, full);
            if (_mm_movemask_epi8(_mm_cmpeq_epi32(a, full)) == 0xffff) _mm_storeu_si128((__m128i *)(out + x), c);
            else if (_mm_movemask_epi8(_mm_cmpeq_epi32(a, none)) == 0xffff) _mm_storeu_si128((__m128i *)(out + x), none);
            else for (int i = x; i < x + 4; ++i) out[i] = layer_pixel(in[i], mix);
        }
    }
    for (; x < n; ++x) out[x] = layer_pixel(in[x], mix);
}
// A line of w pixels from a line of the source, which starts at pixel sx.
// Outside of the source everything is black, or empty with its own opacity.
static inline void layer_line(uint32_t *out, int w, const uint32_t *line, int width, int64_t sx, LayerMix mix) {
    int64_t from = line && sx < 0 ? -sx : 0, to = line ? width - sx : 0;
    if (to > w) to = w;
    if (from > w) from = w;
    if (to < from) to = from;
    uint32_t outside = layer_pixel(0, mix);
    for (int64_t x = 0; x < from; ++x) out[x] = outside;
    if (to > from) layer_row(out + from, line + sx + from, (int)(to - from), mix);
    for (int64_t x = to; x < w; ++x) out[x] = outside;
}
// COLORREF to 0xRRGGBB
static inline uint32_t layer_key(uint32_t color) {
    return (color & 0xff00) | (color & 255) << 16 | (color >> 16 & 255);
}
