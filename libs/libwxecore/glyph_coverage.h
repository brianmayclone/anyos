// SPDX-License-Identifier: MIT
// Gray levels of the pixels that an outline covers.
#pragma once
enum { LARGE_TEXT = 256, LARGE_GLYPH = 1024 }; // pixels per em: of the window host, of one glyph here

// Coverage of rows [top, top + rows) of a closed path with nonzero winding.
// Eight samples per axis give the 64 gray levels required by GGO_GRAY8_BITMAP.
// The edges are records of `step` bytes that begin with two points.
static int edge_coverage(const void *edges, size_t step, unsigned count, unsigned width, unsigned top,
                         unsigned rows, unsigned stride, uint8_t *mask, unsigned base) {
    int *cross = HeapAlloc(GetProcessHeap(), 0, width * 8 * sizeof(int));
    if (!cross) return 0;
    for (unsigned y = 0; y < rows; ++y) {
        uint8_t *row = mask + y * stride;
        __builtin_memset(cross, 0, width * 8 * sizeof(int));
        for (unsigned j = 0; j < 8; ++j) {
            float scan = top + y + (j + .5f) / 8;
            unsigned used = 0;
            for (unsigned i = 0; i < count; ++i) {
                const Point *at = (const void *)((const char *)edges + i * step), a = at[0], b = at[1];
                if ((a.y > scan) == (b.y > scan)) continue;
                float first = (a.x + (scan - a.y) * (b.x - a.x) / (b.y - a.y)) * 8 - .5f;
                if (first >= width * 8) continue;
                unsigned k = first > 0 ? (unsigned)first : 0;
                if (k < first) ++k;
                if (k < width * 8) {
                    cross[k] += a.y < b.y ? 1 : -1;
                    used = 1;
                }
            }
            if (!used) continue;
            int winding = 0;
            for (unsigned x = 0; x < width * 8; ++x) {
                winding += cross[x];
                cross[x] = 0;
                // Counts reach 64 and stay below the base value's range.
                if (winding) row[x / 8] += 1;
            }
        }
        for (unsigned x = 0; x < width; ++x) {
            unsigned a = (row[x] * 255 + 32) / 64;
            row[x] = a > base ? a : 0;
        }
    }
    HeapFree(GetProcessHeap(), 0, cross);
    return 1;
}
