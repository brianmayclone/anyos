// SPDX-License-Identifier: MIT
#include "dib_mirror.h"
#include <stddef.h>

int wxe_dib_stride(int width, int depth) { return (width * (depth / 8) + 3) & ~3; }

static uint8_t *line(const DibMirror *m, int y) {
    return m->rows + (size_t)m->stride * (size_t)(m->bottom_up ? m->height - 1 - y : y);
}

void wxe_dib_load(DibMirror *m) {
    if (!m || !m->rows) return;
    if (m->drawing) {
        wxe_dib_store(m);
        return;
    }
    for (int y = 0; y < m->height; ++y) {
        const uint8_t *in = line(m, y);
        uint32_t *out = m->pixels + (size_t)y * (size_t)m->width;
        if (m->depth == 32) {
            __builtin_memcpy(out, in, (size_t)m->width * 4);
            continue;
        }
        for (int x = 0; x < m->width; ++x, in += 3)
            out[x] = in[0] | (uint32_t)in[1] << 8 | (uint32_t)in[2] << 16 | m->opaque;
    }
}

void wxe_dib_store(DibMirror *m) {
    if (!m || !m->rows) return;
    m->drawing = 0;
    for (int y = 0; y < m->height; ++y) {
        uint8_t *out = line(m, y);
        const uint32_t *in = m->pixels + (size_t)y * (size_t)m->width;
        if (m->depth == 32) {
            __builtin_memcpy(out, in, (size_t)m->width * 4);
            continue;
        }
        for (int x = 0; x < m->width; ++x, out += 3) {
            out[0] = (uint8_t)in[x];
            out[1] = (uint8_t)(in[x] >> 8);
            out[2] = (uint8_t)(in[x] >> 16);
        }
    }
}
