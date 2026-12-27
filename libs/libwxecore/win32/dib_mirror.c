// SPDX-License-Identifier: MIT
#include "dib_mirror.h"
#include <stddef.h>

int wxe_dib_stride(int width, int depth) { return (width * depth + 31) / 32 * 4; }

static uint8_t *line(const DibMirror *m, int y) {
    return m->rows + (size_t)m->stride * (size_t)(m->bottom_up ? m->height - 1 - y : y);
}

unsigned wxe_dib_index(const uint8_t *row, int x, int depth) {
    if (depth == 8) return row[x];
    int bit = x * depth;
    return (unsigned)(row[bit >> 3] >> (8 - depth - (bit & 7))) & ((1u << depth) - 1);
}
static void set_index(uint8_t *row, int x, int depth, unsigned value) {
    int bit = x * depth, shift = 8 - depth - (bit & 7);
    unsigned mask = ((1u << depth) - 1) << shift;
    row[bit >> 3] = (uint8_t)((row[bit >> 3] & ~mask) | value << shift);
}
static unsigned nearest(const DibMirror *m, uint32_t color) {
    unsigned best = 0;
    int least = INT32_MAX;
    for (unsigned i = 0; i < 1u << m->depth && least; ++i) {
        int away = 0;
        for (int shift = 0; shift < 24; shift += 8) {
            int d = (int)(color >> shift & 255) - (int)(m->colors[i] >> shift & 255);
            away += d * d;
        }
        if (away < least) least = away, best = i;
    }
    return best;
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
        if (m->depth <= 8) {
            for (int x = 0; x < m->width; ++x) out[x] = m->colors[wxe_dib_index(in, x, m->depth)] | m->opaque;
            continue;
        }
        for (int x = 0; x < m->width; ++x, in += 3)
            out[x] = in[0] | (uint32_t)in[1] << 8 | (uint32_t)in[2] << 16 | m->opaque;
    }
}

void wxe_dib_store(DibMirror *m) {
    if (!m || !m->rows) return;
    m->drawing = 0;
    uint32_t last = UINT32_MAX;
    unsigned found = 0;
    for (int y = 0; y < m->height; ++y) {
        uint8_t *out = line(m, y);
        const uint32_t *in = m->pixels + (size_t)y * (size_t)m->width;
        if (m->depth == 32) {
            __builtin_memcpy(out, in, (size_t)m->width * 4);
            continue;
        }
        if (m->depth <= 8) {
            // Several entries can have the same color. A pixel that nobody
            // drew on keeps its own.
            for (int x = 0; x < m->width; ++x) {
                uint32_t color = in[x] & 0xffffff;
                if (m->colors[wxe_dib_index(out, x, m->depth)] == color) continue;
                if (color != last) last = color, found = nearest(m, color);
                set_index(out, x, m->depth, found);
            }
            continue;
        }
        for (int x = 0; x < m->width; ++x, out += 3) {
            out[0] = (uint8_t)in[x];
            out[1] = (uint8_t)(in[x] >> 8);
            out[2] = (uint8_t)(in[x] >> 16);
        }
    }
}

unsigned wxe_dib_colors(DibMirror *m, unsigned first, unsigned count, uint32_t *out, const uint32_t *in) {
    unsigned all = m && m->rows && m->depth <= 8 ? 1u << m->depth : 0;
    if (first >= all) return 0;
    if (count > all - first) count = all - first;
    if (in && m->drawing) wxe_dib_store(m);
    for (unsigned i = 0; i < count; ++i) {
        if (in) m->colors[first + i] = in[i] & 0xffffff;
        else out[i] = m->colors[first + i];
    }
    return count;
}
