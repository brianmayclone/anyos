// SPDX-License-Identifier: MIT
// Text above the 256 pixels per em that the window host draws. Programs select
// such fonts to measure without rounding, often at the 2048 units of the font.
// This side answers the same request as the host, from the outlines it has.
#pragma once
enum { LARGE_TEXT = 256, LARGE_GLYPH = 1024 };

// Coverage of rows [top, top + rows) of a closed path with nonzero winding.
// Eight samples per axis give the 64 gray levels required by GGO_GRAY8_BITMAP.
static int path_coverage(const Path *path, unsigned width, unsigned top, unsigned rows,
                         unsigned stride, uint8_t *mask, unsigned base) {
    int *cross = HeapAlloc(GetProcessHeap(), 0, width * 8 * sizeof(int));
    if (!cross) return 0;
    for (unsigned y = 0; y < rows; ++y) {
        uint8_t *row = mask + y * stride;
        __builtin_memset(cross, 0, width * 8 * sizeof(int));
        for (unsigned j = 0; j < 8; ++j) {
            float scan = top + y + (j + .5f) / 8;
            unsigned used = 0;
            for (unsigned i = 0; i < path->count; ++i) {
                Point a = path->edges[i].a, b = path->edges[i].b;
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

// The host's line height and baseline, for any size.
static int large_line(unsigned size) { return glyph_pixels(1984 + 494, size); }

// The parts of TextRequest in gdi_text.h that a caller fills in.
typedef struct {
    unsigned flags, size, width, height, top, rows;
    uintptr_t mask;
    unsigned measured, extent, bottom;
} LargeRequest;

static unsigned large_glyph(const uint16_t *s, int n, int *i) {
    unsigned cp = s[(*i)++];
    if (cp >= 0xd800 && cp <= 0xdbff && *i < n && s[*i] >= 0xdc00 && s[*i] <= 0xdfff)
        cp = 0x10000 + ((cp - 0xd800) << 10) + (s[(*i)++] - 0xdc00);
    return cp == '\r' || cp == '\n' ? dw_glyph_index(' ') : dw_glyph_index(cp);
}
// One line from *at. Returns its width and moves *at behind the line break.
static int large_layout(const uint16_t *s, int n, int *at, unsigned flags, unsigned size,
                        Object *sink, Point pen) {
    int width = 0;
    while (*at < n) {
        if (!(flags & 0x20) && (s[*at] == '\r' || s[*at] == '\n')) { // not DT_SINGLELINE
            *at += s[*at] == '\r' && *at + 1 < n && s[*at + 1] == '\n' ? 2 : 1;
            break;
        }
        if (!(flags & 0x800) && s[*at] == '&' && *at + 1 < n) ++*at; // mnemonic mark
        unsigned id = large_glyph(s, n, at);
        if (sink) dw_emit_glyph(sink, id, size / 2048.f, (Point){pen.x + width, pen.y});
        width += glyph_pixels(dw_glyphs[id].width, size);
        if (width > 1 << 24) break;
    }
    return width;
}

int wxe_large_text(const uint16_t *s, int n, void *request) {
    LargeRequest *r = request;
    if (!s || n < 1 || n > 4096 || r->size <= LARGE_TEXT || r->size > 65535) return 0;
    int step = large_line(r->size), lines = 0, widest = 0;
    for (int at = 0; at < n; ++lines) {
        int w = large_layout(s, n, &at, r->flags, r->size, NULL, (Point){0, 0});
        if (w > widest) widest = w;
    }
    int total = step * lines, offset = 0;
    if ((r->flags & 0x420) == 0x20) // a single line that is drawn
        offset = r->flags & 8 ? (int)r->height - total : r->flags & 4 ? ((int)r->height - total) / 2 : 0;
    r->measured = widest;
    r->extent = total;
    r->bottom = offset + total > 0 ? offset + total : 0;
    if (r->flags & 0x400) return 1; // DT_CALCRECT
    if (!r->mask || !r->width || !r->rows) return 0;
    uint8_t *mask = (uint8_t *)r->mask;
    __builtin_memset(mask, 0, (size_t)r->width * r->rows);
    int ok = 1, line = 0;
    for (int at = 0; at < n && ok; ++line) {
        int start = at, top = offset + line * step - (int)r->top;
        int w = large_layout(s, n, &at, r->flags, r->size, NULL, (Point){0, 0});
        if (top >= (int)r->rows) break;
        if (top + step <= 0) continue;
        int extra = (int)r->width - w, x = r->flags & 2 ? extra : r->flags & 1 ? extra / 2 : 0;
        Path path = {0};
        PathSink sink = {.base.methods = path_sink_methods, .path = &path};
        at = start;
        large_layout(s, n, &at, r->flags, r->size, &sink.base, (Point){x, top + step * 4 / 5});
        ok = !path_close(&sink);
        int y0 = top > 0 ? top : 0, y1 = top + step < (int)r->rows ? top + step : (int)r->rows;
        ok = ok && path_coverage(&path, r->width, y0, y1 - y0, r->width, mask + y0 * r->width, 1);
        if (path.edges) HeapFree(GetProcessHeap(), 0, path.edges);
        // 0 leaves a pixel alone, 1 is the background of the line.
        int left = x > 0 ? x : 0, right = x + w < (int)r->width ? x + w : (int)r->width;
        for (int y = y0; ok && y < y1; ++y)
            for (int q = left; q < right; ++q)
                if (!mask[y * r->width + q]) mask[y * r->width + q] = 1;
    }
    return ok;
}
