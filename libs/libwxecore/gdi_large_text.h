// SPDX-License-Identifier: MIT
// Text above the 256 pixels per em that the window host draws. Programs select
// such fonts to measure without rounding, often at the 2048 units of the font.
// This side answers the same request as the host, from the outlines it has.
// It also draws for threads without a window, which have no host: games often
// prepare their labels in a thread of its own.
#pragma once
enum { LARGE_FIXED = 0x08000000 }; // TEXT_FIXED in fixed_font.h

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
// One line from *at. Returns its width and moves *at behind the line. With a
// limit, a line ends before the word that no longer fits, as in the host: a
// single long word stays whole, and *from skips blanks that fill a line alone.
static int large_layout(const uint16_t *s, int n, int *at, int *from, unsigned flags, unsigned size, int limit,
                        Object *sink, Point pen) {
    int width = 0, next = 0, before = 0, blank = 0; // the last blanks, and the width in front of them
    if (from) *from = *at;
    while (*at < n) {
        if (!(flags & 0x20) && (s[*at] == '\r' || s[*at] == '\n')) { // not DT_SINGLELINE
            *at += s[*at] == '\r' && *at + 1 < n && s[*at + 1] == '\n' ? 2 : 1;
            break;
        }
        if (!(flags & 0x800) && s[*at] == '&' && *at + 1 < n) ++*at; // mnemonic mark
        int space = s[*at] == ' ' || s[*at] == '\t';
        unsigned id = large_glyph(s, n, at);
        if (sink) dw_emit_glyph(sink, id, size / 2048.f, (Point){pen.x + width, pen.y});
        if (space && !blank) before = width;
        width += glyph_pixels(dw_glyphs[id].width, size);
        if (space) next = *at;
        else if (limit && next && width > limit) {
            *at = next;
            if (before) return before;
            if (from) *from = next;
            width = next = 0;
        }
        blank = space;
        if (width > 1 << 24) break;
    }
    return width;
}

int wxe_large_text(const uint16_t *s, int n, void *request) {
    LargeRequest *r = request;
    if (!s || n < 1 || n > 4096 || !r->size || r->size > 65535) return 0;
    // The outlines here are those of the proportional font.
    if (r->flags & LARGE_FIXED && r->size <= 256) return 0;
    // Match libfont's line_height_internal for the built-in face (zero line gap).
    // Round each side of the baseline before adding them, even without a window.
    int ascent = glyph_pixels(1984, r->size);
    int step = ascent + glyph_pixels(494, r->size), lines = 0, widest = 0;
    int limit = (r->flags & 0x30) == 0x10 && r->width < 1u << 24 ? (int)r->width : 0; // DT_WORDBREAK
    for (int at = 0; at < n; ++lines) {
        int w = large_layout(s, n, &at, NULL, r->flags, r->size, limit, NULL, (Point){0, 0});
        if (w > widest) widest = w;
    }
    if (lines > 1 && limit > widest) widest = limit;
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
        int start, top = offset + line * step - (int)r->top;
        int w = large_layout(s, n, &at, &start, r->flags, r->size, limit, NULL, (Point){0, 0});
        if (top >= (int)r->rows) break;
        if (top + step <= 0) continue;
        int extra = (int)r->width - w, x = r->flags & 2 ? extra : r->flags & 1 ? extra / 2 : 0;
        DwCollector sink = {.base.methods = dw_collector, .map = {1, 0, 0, 1, 0, 0}};
        large_layout(s, at, &start, NULL, r->flags, r->size, 0, &sink.base, (Point){x, top + ascent});
        ok = !sink.failed;
        int y0 = top > 0 ? top : 0, y1 = top + step < (int)r->rows ? top + step : (int)r->rows;
        ok = ok && edge_coverage(sink.edges, sizeof *sink.edges, sink.count, r->width, y0, y1 - y0, r->width,
                                 mask + y0 * r->width, 1);
        if (sink.edges) HeapFree(GetProcessHeap(), 0, sink.edges);
        // 0 leaves a pixel alone, 1 is the background of the line.
        int left = x > 0 ? x : 0, right = x + w < (int)r->width ? x + w : (int)r->width;
        for (int y = y0; ok && y < y1; ++y)
            for (int q = left; q < right; ++q)
                if (!mask[y * r->width + q]) mask[y * r->width + q] = 1;
    }
    return ok;
}
