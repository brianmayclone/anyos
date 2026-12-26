// SPDX-License-Identifier: MIT
// cc -O2 -Wall -Wextra layer_pixels_host.c -o t && ./t
// The fast lines of UpdateLayeredWindow against one pixel after the other.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../../libs/libwxecore/layer_pixels.h"
int main(void) {
    enum { WIDTH = 37 };
    unsigned seed = 1, tests = 0;
    for (int round = 0; round < 40000; ++round) {
        uint32_t *in = malloc(WIDTH * 4), got[64], want[64];
        for (int i = 0; i < WIDTH; ++i) {
            seed = seed * 1103515245 + 12345;
            unsigned kind = seed >> 16 & 7, a = kind < 3 ? 255 : kind < 6 ? 0 : seed >> 20 & 255;
            in[i] = a << 24 | (seed >> 4 & 0xffffff);
            if (!(seed >> 24 & 7)) in[i] = a << 24 | 0x102030;
        }
        LayerMix mix = {0x102030, round & 1, round >> 1 & 1, round & 4 ? 255 : (unsigned)round % 256};
        int w = round % 60, sx = round / 60 % 100 - 50;
        memset(got, 0x55, sizeof got), memset(want, 0x55, sizeof want);
        for (int x = 0; x < w; ++x) {
            int at = x + sx;
            want[x] = layer_pixel(round % 11 == 0 || at < 0 || at >= WIDTH ? 0 : in[at], mix);
        }
        layer_line(got, w, round % 11 == 0 ? NULL : in, WIDTH, sx, mix);
        if (memcmp(got, want, sizeof got)) return printf("round %d differs\n", round), 1;
        free(in), ++tests;
    }
    printf("%u lines OK\n", tests);
}
