// SPDX-License-Identifier: MIT
// Pixels of UpdateLayeredWindow, for both pointer sizes.
#pragma once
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
// COLORREF to 0xRRGGBB
static inline uint32_t layer_key(uint32_t color) {
    return (color & 0xff00) | (color & 255) << 16 | (color >> 16 & 255);
}
