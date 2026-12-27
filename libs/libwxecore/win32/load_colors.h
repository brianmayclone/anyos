// SPDX-License-Identifier: MIT
// Color tables under LR_LOADMAP3DCOLORS and LR_LOADTRANSPARENT of LoadImage
#ifndef WXE_LOAD_COLORS_H
#define WXE_LOAD_COLORS_H
#include <stdint.h>
enum { LOAD_TRANSPARENT = 0x20, LOAD_MAP_3D = 0x1000 };

// The entries are RGBQUAD: blue, green, red. `key` is the entry of the first
// pixel. `color` returns a system color as COLORREF.
static inline void load_colors(uint8_t *table, unsigned count, unsigned key, unsigned flags,
                               uint32_t(__stdcall *color)(int)) {
    for (unsigned i = 0; i < count; ++i) {
        uint8_t *c = table + 4 * i;
        int system = -1;
        if ((flags & LOAD_MAP_3D) && c[0] == c[1] && c[1] == c[2])
            system = c[0] == 128 ? 16 : c[0] == 192 ? 15 : c[0] == 223 ? 22 : -1; // shadow, face, light
        if ((flags & LOAD_TRANSPARENT) && i == key) system = flags & LOAD_MAP_3D ? 15 : 5; // face, window
        if (system < 0) continue;
        const uint32_t rgb = color(system);
        c[0] = (uint8_t)(rgb >> 16), c[1] = (uint8_t)(rgb >> 8), c[2] = (uint8_t)rgb;
    }
}
#endif
