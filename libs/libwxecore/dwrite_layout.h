// SPDX-License-Identifier: MIT
// Map UTF-16 line measurement to the same native font service as DrawTextW.
int wxe_text_request(Handle, const uint16_t *, int, void *);
typedef struct {
    unsigned flags, size, width, height, top, rows;
    uintptr_t mask;
    unsigned measured, extent, bottom;
} DwRequest;
typedef struct { unsigned length, spaces, newline; float height, baseline; int trimmed; } DwLine;
typedef struct {
    float left, top, width, trailing_width, height, layout_width, layout_height;
    unsigned depth, lines;
} DwMetrics;

static const uint16_t *dw_string(DwFormat *f) { return f->names + f->family_len + f->locale_len + 2; }
static Hr dw_gdi_layout(Object *factory, const uint16_t *text, unsigned n, DwFormat *f,
                        float width, float height, float scale, const Matrix *matrix,
                        int natural, DwFormat **out) {
    (void)factory; (void)natural;
    if (!out) return POINTER;
    *out = NULL;
    if (!f || (!text && n) || !(width >= 0 && height >= 0 && scale > 0 && scale <= 256))
        return BAD_ARG;
    if (n > 4096 || (f->base.methods != dw_format && f->base.methods != dw_layout) ||
        (matrix && (matrix->a != 1 || matrix->b || matrix->c || matrix->d != 1)))
        return dw_unsupported();
    unsigned base = f->family_len + f->locale_len + 2;
    DwFormat *l = create(NULL, dw_layout, sizeof *l + (base + n + 1) * sizeof(uint16_t));
    if (!l) return NO_MEMORY;
    for (unsigned i = sizeof(Object); i < sizeof *l; ++i) ((uint8_t *)l)[i] = ((uint8_t *)f)[i];
    for (unsigned i = 0; i < base; ++i) l->names[i] = f->names[i];
    for (unsigned i = 0; i < n; ++i) l->names[base + i] = text[i];
    if (l->sign) ((unsigned (*)(Object *))l->sign->methods[1])(l->sign);
    if (l->collection) dw_add(l->collection);
    l->embedded = NULL; // The source format does not supply text ranges.
    l->styles = NULL;
    l->width = width;
    l->height = height;
    l->length = n;
    // The mask service accepts at most 256 pixels per em. Use the same
    // effective scale for glyphs, wrap widths and conversion back to DIPs.
    l->scale = f->size * scale > 256.f ? 256.f / f->size : scale;
    *out = l;
    return 0;
}
static Hr dw_create_layout(Object *factory, const uint16_t *text, unsigned n, DwFormat *f,
                           float w, float h, DwFormat **out) {
    return dw_gdi_layout(factory, text, n, f, w, h, 1, NULL, 0, out);
}
static Hr dw_width(DwFormat *l, float w) {
    if (!(w >= 0)) return BAD_ARG;
    l->width = w;
    return 0;
}
static Hr dw_height(DwFormat *l, float h) {
    if (!(h >= 0)) return BAD_ARG;
    l->height = h;
    return 0;
}
static float dw_get_width(DwFormat *l) { return l->width; }
static float dw_get_height(DwFormat *l) { return l->height; }
static unsigned dw_size(float v) { return (unsigned)upper(1, lower(v + .5f, 256)); }
static unsigned dw_limit(float v) { return (unsigned)upper(1, lower(v + .5f, 8192)); }
static Hr dw_measure(DwFormat *l, const uint16_t *s, unsigned n, unsigned width, DwRequest *out) {
    GFX_COUNT(GS_DWRITE_MEASURE);
    static const uint16_t space = 32;
    DwRequest r = { .flags = 0xc00 | (width ? 0x10 : 0x20), .size = dw_size(l->size * l->scale),
                    .width = width, .height = 8192 };
    Handle dc = WxeGetSurface(0);
    if (!dc || dc == UINT32_MAX || !wxe_text_request(dc, n ? s : &space, n ? n : 1, &r))
        return 0x80004005;
    if (!n) r.measured = 0;
    *out = r;
    return 0;
}
static Hr dw_min_width(DwFormat *l, float *out) {
    if (!out) return POINTER;
    const uint16_t *s = dw_string(l);
    unsigned n = l->embedded ? l->span.first : l->length;
    float max = l->embedded ? l->inline_metrics.width : 0;
    for (unsigned i = 0; i < n;) {
        unsigned start = i;
        while (i < n && s[i] != '\n' && s[i] != '\r' &&
               (l->wrap == 1 || (s[i] != ' ' && s[i] != '\t'))) ++i;
        if (i > start) {
            DwRequest r;
            Hr hr = dw_measure(l, s + start, i - start, 0, &r);
            if (hr) return hr;
            float width = r.measured / l->scale;
            if (l->embedded && i == n && l->wrap == 1) width += l->inline_metrics.width;
            max = upper(max, width);
        }
        ++i;
    }
    *out = max;
    return 0;
}
static unsigned dw_prefix_length(const uint16_t *text, unsigned n) {
    if (n && text[n-1] == 10) --n;
    if (n && text[n-1] == 13) --n;
    return n;
}
static float dw_align_x(DwFormat *l, float width) {
    return l->align == 1 ? l->width - width : l->align == 2 ? (l->width - width)/2 : 0;
}
// Support one trailing inline object after a label or on its own line. A new range
// must not discard an existing independent object.
static Hr dw_set_inline(DwFormat *l, Object *obj, DwRange range) {
    if (range.first >= l->length || !range.length) return BAD_ARG;
    if (range.length < l->length - range.first || l->reading || l->flow) return dw_unsupported();
    if (l->embedded && range.first > l->span.first) return dw_unsupported();
    range.length = l->length - range.first;
    DwInlineMetrics m = {0};
    if (obj) {
        Hr hr = ((Hr (*)(Object *, DwInlineMetrics *))obj->methods[4])(obj, &m);
        if (hr) return hr;
        if (!(m.width >= 0 && m.width <= 1e9f && m.height >= 0 && m.height <= 1e9f &&
              __builtin_isfinite(m.baseline))) return BAD_ARG;
        ((unsigned (*)(Object *))obj->methods[1])(obj);
    }
    Object *old = l->embedded;
    l->embedded = obj;
    l->inline_metrics = m;
    l->span = range;
    if (old) ((unsigned (*)(Object *))old->methods[2])(old);
    return 0;
}
static Hr dw_get_inline(DwFormat *l, unsigned pos, Object **out, DwRange *range) {
    if (!out) return POINTER;
    *out = NULL;
    if (pos >= l->length) return BAD_ARG;
    if (l->embedded && pos >= l->span.first) {
        ((unsigned (*)(Object *))l->embedded->methods[1])(l->embedded);
        *out = l->embedded;
        if (range) *range = l->span;
    } else if (range) {
        *range = (DwRange){0, l->embedded ? l->span.first : l->length};
    }
    return 0;
}
static void dw_inline_line(DwFormat *l, float *height, float *baseline) {
    if (l->line_mode) return;
    float below = upper(*height - *baseline, l->inline_metrics.height - l->inline_metrics.baseline);
    *baseline = upper(*baseline, l->inline_metrics.baseline);
    *height = *baseline + below;
}
// Keep explicit line breaks distinct from the final replacement character.
// Width and alignment include the object only on its own line.
static unsigned dw_inline_end(DwFormat *l, unsigned begin) {
    const uint16_t *s = dw_string(l);
    unsigned end = begin;
    while (end < l->span.first) {
        uint16_t c = s[end++];
        if (c == 13 && end < l->span.first && s[end] == 10) ++end;
        if (c == 13 || c == 10) break;
    }
    return end;
}
static Hr dw_inline_width(DwFormat *l, unsigned begin, unsigned visible, float *width) {
    *width = visible == l->span.first ? l->inline_metrics.width : 0;
    if (visible == begin) return 0;
    DwRequest r;
    Hr hr = dw_measure(l, dw_string(l) + begin, visible - begin, 0, &r);
    if (!hr) *width += r.measured / l->scale;
    return hr;
}
static Hr dw_measure_layout(DwFormat *l, DwMetrics *out, unsigned *natural) {
    if (!out) return POINTER;
    DwRequest r, step;
    Hr hr = dw_measure(l, NULL, 0, 0, &step);
    if (hr) return hr;
    if (!step.extent) return 0x80004005;
    if (natural) *natural = step.extent;
    unsigned lines = 0;
    float w = 0, h;
    if (l->embedded) {
        unsigned begin = 0;
        for (;;) {
            unsigned end = dw_inline_end(l, begin);
            unsigned visible = begin + dw_prefix_length(dw_string(l) + begin, end - begin);
            float width;
            hr = dw_inline_width(l, begin, visible, &width);
            if (hr) return hr;
            w = upper(w, width);
            ++lines;
            if (visible == l->span.first) break;
            begin = end;
        }
        float line = l->line_mode ? l->line : step.extent / l->scale;
        float last = line, baseline = .8f * line;
        dw_inline_line(l, &last, &baseline);
        h = (lines - 1) * line + last;
    } else {
        hr = dw_measure(l, dw_string(l), l->length,
                        l->wrap == 1 ? 0 : dw_limit(l->width * l->scale), &r);
        if (hr) return hr;
        lines = r.extent / step.extent;
        w = r.measured / l->scale;
        h = l->line_mode ? lines * l->line : r.extent / l->scale;
    }
    if (!__builtin_isfinite(h)) return BAD_ARG;
    float x = dw_align_x(l, w);
    float y = l->paragraph == 1 ? l->height - h : l->paragraph == 2 ? (l->height - h) / 2 : 0;
    *out = (DwMetrics){x,y,w,w,h,l->width,l->height,1,lines};
    return 0;
}
// The presentation copy may replace a suffix by an ellipsis. Keep original
// text offsets for line metrics, cluster queries and subsequent reflow.
static const void *const dw_inline_methods[7];
static unsigned dw_cluster(const uint16_t *, unsigned, unsigned *);
static Hr dw_trim_line(DwFormat *l, DwFormat **copy) {
    *copy = NULL;
    if (l->embedded || l->wrap != 1 || !l->trim.granularity || !l->length || l->trim.delimiter ||
        !l->sign || l->sign->methods != dw_inline_methods) return 0;
    const uint16_t *text = dw_string(l);
    for (unsigned i = 0; i < l->length; ++i)
        if (text[i] == 10 || text[i] == 13) return 0;
    DwRequest r;
    Hr hr = dw_measure(l, text, l->length, 0, &r);
    if (hr || r.measured <= l->width * l->scale) return hr;
    DwFormat *t;
    hr = dw_gdi_layout(NULL, text, l->length, l, l->width, l->height, l->scale, NULL, 0, &t);
    if (hr) return hr;
    uint16_t *s = t->names + t->family_len + t->locale_len + 2;
    unsigned *breaks = HeapAlloc(GetProcessHeap(), 0, sizeof(unsigned) * (t->length + 1));
    if (!breaks) { dw_format_release(t); return NO_MEMORY; }
    unsigned n = 1;
    breaks[0] = 0;
    for (unsigned i = 0; i < t->length;) {
        unsigned cp;
        i += dw_cluster(text + i, t->length - i, &cp);
        if (i < t->length && (t->trim.granularity == 1 || text[i] == 32 || text[i] == 9))
            breaks[n++] = i;
    }
    unsigned lo = 0, hi = n;
    while (lo < hi) {
        unsigned mid = lo + (hi - lo) / 2;
        unsigned stop = breaks[mid];
        s[stop] = 0x2026;
        hr = dw_measure(t, s, stop + 1, 0, &r);
        s[stop] = text[stop];
        if (hr) break;
        if (r.measured <= l->width * l->scale) lo = mid + 1;
        else hi = mid;
    }
    unsigned end = lo ? breaks[lo - 1] : 0;
    HeapFree(GetProcessHeap(), 0, breaks);
    if (hr) { dw_format_release(t); return hr; }
    while (end && (s[end - 1] == 32 || s[end - 1] == 9)) --end;
    t->trim.granularity = 0;
    t->length = end + 1;
    s[end] = 0x2026;
    s[end + 1] = 0;
    *copy = t;
    return 0;
}
static Hr dw_metrics(DwFormat *l, DwMetrics *out) {
    DwFormat *copy;
    Hr hr = dw_trim_line(l, &copy);
    if (hr) return hr;
    hr = dw_measure_layout(copy ? copy : l, out, NULL);
    if (copy) dw_format_release(copy);
    return hr;
}
static Hr dw_lines(DwFormat *l, DwLine *lines, unsigned cap, unsigned *count) {
    if (!count) return POINTER;
    DwMetrics m;
    DwFormat *copy;
    Hr hr = dw_trim_line(l, &copy);
    if (hr) return hr;
    int trimmed = copy != NULL;
    unsigned natural;
    hr = dw_measure_layout(copy ? copy : l, &m, &natural);
    if (copy) dw_format_release(copy);
    if (hr) return hr;
    *count = m.lines;
    if (cap < *count) return 0x8007007a;
    if (!lines) return POINTER;
    if (!m.lines || m.lines > 4096) return 0x80004005;
    uint16_t *starts = NULL;
    if (!l->embedded && m.lines > 1) {
        // Request the same word breaks used for painting from WXEUI.
        // Its private LINE_STARTS response contains UTF-16 offsets,
        // padded to a whole row of the normal text-mask transport.
        unsigned width = dw_limit(l->width * l->scale);
        unsigned rows = (2 * m.lines + width - 1) / width;
        starts = HeapAlloc(GetProcessHeap(), 0, rows * width);
        if (!starts) return NO_MEMORY;
        DwRequest r = { .flags = 0x40000810u, .size = dw_size(l->size * l->scale),
                        .width = width, .height = rows, .rows = rows, .mask = (uintptr_t)starts };
        Handle dc = WxeGetSurface(0);
        if (!dc || dc == UINT32_MAX || !wxe_text_request(dc, dw_string(l), l->length, &r) ||
            r.bottom != 0x574c || r.measured != m.lines || starts[0]) {
            HeapFree(GetProcessHeap(), 0, starts);
            return 0x80004005;
        }
    }
    const uint16_t *s = dw_string(l);
    float height = l->line_mode ? l->line : natural / l->scale;
    float baseline = l->line_mode ? l->baseline : height * .8f;
    unsigned begin = 0;
    for (unsigned i = 0; i < m.lines; ++i) {
        unsigned end = i + 1 == m.lines ? l->length :
                       l->embedded ? dw_inline_end(l, begin) : starts[i + 1];
        if (end < begin || end > l->length) {
            if (starts) HeapFree(GetProcessHeap(), 0, starts);
            return 0x80004005;
        }
        unsigned visible = end;
        if (visible > begin && s[visible - 1] == '\n') --visible;
        if (visible > begin && s[visible - 1] == '\r') --visible;
        unsigned newline = end - visible;
        while (visible > begin && (s[visible - 1] == ' ' || s[visible - 1] == '\t')) --visible;
        if (l->embedded && i + 1 == m.lines) dw_inline_line(l, &height, &baseline);
        lines[i] = (DwLine){end - begin, end - visible, newline, height, baseline, trimmed};
        begin = end;
    }
    if (starts) HeapFree(GetProcessHeap(), 0, starts);
    return 0;
}
// Cluster offsets count UTF-16 code units. A surrogate pair, a CRLF and
// combining accents must not become separate break opportunities.
typedef struct { float width; uint16_t length, flags; } DwCluster;
static unsigned dw_cluster(const uint16_t *s, unsigned n, unsigned *code) {
    unsigned cp = s[0], units = 1;
    if (cp >= 0xd800 && cp <= 0xdbff && n > 1 && s[1] >= 0xdc00 && s[1] <= 0xdfff) {
        cp = 0x10000 + (cp - 0xd800) * 1024 + s[1] - 0xdc00;
        ++units;
    }
    *code = cp;
    if (cp == 13 && n > 1 && s[1] == 10) return 2;
    if (cp >= 32) {
        while (units < n && ((s[units] >= 0x300 && s[units] <= 0x36f) ||
               (s[units] >= 0xfe00 && s[units] <= 0xfe0f))) ++units;
    }
    return units;
}
static Hr dw_clusters(DwFormat *l, DwCluster *out, unsigned cap, unsigned *count) {
    if (!count || (!out && cap)) return POINTER;
    unsigned total = 0;
    const uint16_t *s = dw_string(l);
    for (unsigned i = 0; i < l->length;) {
        if (l->embedded && i == l->span.first) {
            if (total < cap) out[total] = (DwCluster){l->inline_metrics.width, l->span.length, 1};
            ++total;
            break;
        }
        unsigned cp;
        unsigned len = dw_cluster(s + i, l->length - i, &cp);
        i += len;
        if (total < cap) {
            unsigned newline = cp == 10 || cp == 13 || cp == 0x2028 || cp == 0x2029;
            unsigned space = cp == 32 || cp == 9 || cp == 0xa0 || cp == 0x3000;
            unsigned soft = cp == 0xad;
            unsigned wrap = i == l->length || newline || soft || (space && cp != 0xa0) || cp == '-';
            unsigned rtl = cp >= 0x590 && cp <= 0x8ff;
            float w = newline || soft ? 0 : cp == 9 ? l->tab :
                dw_glyphs[dw_glyph_index(cp)].width * l->size / 2048;
            out[total] = (DwCluster){w, len, wrap | space << 1 | newline << 2 | soft << 3 | rtl << 4};
        }
        ++total;
    }
    *count = total;
    return cap < total ? 0x8007007a : 0;
}
#define DW_X DW_NO(4)
static const void *const dw_layout[] = {
    DW_FORMAT_METHODS, dw_width, dw_height,
    DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, dw_set_inline, dw_set_typography, DW_X,
    dw_get_width, dw_get_height,
    DW_X, DW_X, DW_NO(5), DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, DW_X, dw_get_inline, dw_get_typography, DW_X, DW_NO(5),
    DW_NO(5), dw_lines, dw_metrics, DW_NO(2), dw_clusters, dw_min_width, DW_NO(6), DW_NO(6), DW_NO(8)
};
#undef DW_X

#ifndef DW_NO_TARGET
// ID2D1RenderTarget::DrawTextLayout. Request coverage from the same
// font service as GetMetrics and blend it into the active D2D target.
// No GDI mask pointer is shared across the process boundary.
static void dw_draw_locked(Target *t, Point origin, DwFormat *l, Brush *b, unsigned flags) {
    if (!ready(t)) return;
    if (!l || l->base.methods != dw_layout || (flags & ~15u)) { fail(t, BAD_ARG); return; }
    if (!valid_brush(t, b)) {
        GFX_COUNT(GS_BAD_TEXT_BRUSH);
        if (b && (b->base.methods == brush_methods || b->base.methods == bitmap_brush_methods)) {
            GFX_COUNT(GS_FOREIGN_BRUSH);
            report_resource_domain(t, b->target);
        }
        fail(t, WRONG_DOMAIN);
        return;
    }
    if (!l->length || !l->width || !l->height) return;
    DwMetrics metrics;
    unsigned natural;
    Hr hr = dw_measure_layout(l, &metrics, &natural);
    if (hr) { fail(t, hr); return; }
    // Subpixel coverage has no meaning for the other blend modes.
    if (t->blend && t->text_aa == 1) { fail(t, WRONG_STATE); return; }
    Matrix m = t->matrix;
    float det = m.a*m.d - m.b*m.c;
    if (!det || !__builtin_isfinite(det)) return;
    unsigned w = dw_limit(l->width*l->scale), h = dw_limit(metrics.lines * natural);
    float base_y = origin.y + metrics.top;
    if (!(flags & 2) && l->wrap == 1 && metrics.width > l->width) {
        origin.x += metrics.left;
        w = dw_limit(metrics.width*l->scale);
    }
    unsigned rows = 65536/w;
    if (rows > h) rows = h;
    uint8_t *mask = HeapAlloc(GetProcessHeap(), 0, rows*w);
    if (!mask) { fail(t, NO_MEMORY); return; }
    Paint paint;
    if (!paint_begin(t, b, &paint)) { HeapFree(GetProcessHeap(), 0, mask); return; }
    DwRequest r = { .flags = 0x800 | (l->wrap == 1 ? 0x20 : 0x10) |
                            (l->align == 1 ? 2 : l->align == 2 ? 1 : 0),
                    .size = dw_size(l->size*l->scale), .width = w, .height = h,
                    .mask = (uintptr_t)mask };
    Object *params = t->text_params;
    int aliased = t->text_aa == 3 || (!t->text_aa && params &&
        ((unsigned (*)(Object *))params->methods[7])(params) == 1);
    Handle dc = WxeGetSurface(0);
    for (unsigned top = 0; top < h; top += rows) {
        unsigned count = h-top < rows ? h-top : rows;
        r.top = top;
        r.rows = count;
        if (!dc || dc == UINT32_MAX || !wxe_text_request(dc, dw_string(l), l->length, &r)) {
            fail(t, 0x80004005);
            break;
        }
        // Position each native line independently without stretching the
        // glyph mask. A single mask strip may include several lines, and
        // tight uniform spacing may intentionally overlap adjacent lines.
        unsigned last;
        for (unsigned first = top; first < top + count; first = last) {
            last = top + count;
            float y0 = base_y;
            if (l->line_mode) {
                unsigned i = first / natural;
                if (last > (i + 1) * natural) last = (i + 1) * natural;
                y0 += i * l->line + l->baseline - (i + .8f) * natural / l->scale;
            }
            Box band = {origin.x, y0 + first/l->scale, origin.x + w/l->scale, y0 + last/l->scale};
            Rect rect = bounds(t, band);
            for (int y = rect.t; y < rect.b; ++y) {
                float v = (y+.5f)*96/drawing_dpi(t).y - m.y;
                Pixel *row = t->pixels + y*t->pitch;
                for (int x = rect.l; x < rect.r; ++x) {
                    float u = (x+.5f)*96/drawing_dpi(t).x - m.x;
                    float px = (m.d*u-m.c*v)/det, py = (m.a*v-m.b*u)/det;
                    if ((flags & 2) && (py < origin.y || py >= origin.y+l->height)) continue;
                    float sx = (px-origin.x)*l->scale, sy = (py-y0)*l->scale;
                    if (!(sx >= 0 && sx < w && sy >= first && sy < last)) continue;
                    unsigned alpha = mask[((unsigned)sy-top)*w + (unsigned)sx];
                    if (alpha <= 1) continue;
                    if (aliased) alpha = alpha >= 128 ? 255 : 0;
                    Pixel src = paint_at(&paint, x + .5f, y + .5f, alpha/255.f);
                    row[x] = mix(t, src, row[x], alpha);
                }
            }
        }
        if (top + count >= r.bottom) break;
    }
    paint_end(t, &paint);
    HeapFree(GetProcessHeap(), 0, mask);
}

static void dw_draw_embedded(Target *, Point, DwFormat *, Brush *, unsigned);
static void dw_draw_layout(Target *t, Point origin, DwFormat *l, Brush *b, unsigned flags) {
    GFX_COUNT(GS_DWRITE_LAYOUT);
    LOCK(t->base.owner);
    DwFormat *copy = NULL;
    if (l && l->base.methods == dw_layout) {
        if (l->embedded) { dw_draw_embedded(t, origin, l, b, flags); return; }
        Hr hr = dw_trim_line(l, &copy);
        if (hr) { fail(t, hr); return; }
    }
    dw_draw_locked(t, origin, copy ? copy : l, b, flags);
    if (copy) dw_format_release(copy);
}
#endif

typedef struct {
    Object *face;
    float size;
    unsigned count;
    const uint16_t *ids;
    const float *advances;
    const Point *offsets;
    unsigned sideways, level;
} DwGlyphRun;
_Static_assert(sizeof(DwGlyphRun) == (sizeof(void *) == 8 ? 48 : 32), "DWRITE_GLYPH_RUN ABI");

// The mask service accepts UTF-16. Only map IDs which round-trip through
// the installed face's cmap. Shaped alternates have no such mapping.
unsigned wxe_glyph_text(unsigned id, uint16_t *out) {
    if (!id) return 0;
    for (unsigned i = 0; i < sizeof dw_map / sizeof *dw_map; ++i) {
        const DwGlyphRange *r = dw_map + i;
        if (id < r->glyph || id - r->glyph > r->last - r->first) continue;
        unsigned cp = r->first + id - r->glyph;
        if (cp < 32 || dw_glyph_index(cp) != id) continue;
        if (cp <= 0xffff) { out[0] = cp; return 1; }
        cp -= 0x10000;
        out[0] = 0xd800 + (cp >> 10);
        out[1] = 0xdc00 + (cp & 1023);
        return 2;
    }
    return 0;
}

#ifndef DW_NO_TARGET
typedef struct { unsigned width, height; int x, y; int16_t dx, dy; } GdiGlyphMetrics;
_Static_assert(sizeof(GdiGlyphMetrics) == 20, "GLYPHMETRICS ABI");

// A glyph index can be valid even when it has no Unicode mapping. This
// includes index zero, the installed font's .notdef glyph. Use the same
// TrueType outlines and nonzero winding as DirectWrite for those indices.
static int glyph_outline_mask(unsigned id, unsigned size, unsigned side, Point origin, uint8_t *mask) {
    Path path = {0};
    PathSink sink = {.base.methods = path_sink_methods, .path = &path};
    dw_emit_glyph(&sink.base, id, size / 2048.f, origin);
    int ok = !path_close(&sink);
    // Eight samples per axis give the 64 gray levels required by GGO_GRAY8_BITMAP.
    // The mask is at most 520 pixels across at the maximum supported font size.
    int *cross = ok ? HeapAlloc(GetProcessHeap(), 0, side * 8 * sizeof(int)) : NULL;
    ok = cross != NULL;
    if (ok) {
        for (unsigned y = 0; y < side; ++y) {
            uint8_t *row = mask + y * side;
            __builtin_memset(row, 0, side);
            for (unsigned j = 0; j < 8; ++j) {
                __builtin_memset(cross, 0, side * 8 * sizeof(int));
                float scan = y + (j + .5f) / 8;
                for (unsigned i = 0; i < path.count; ++i) {
                    Point a = path.edges[i].a, b = path.edges[i].b;
                    if ((a.y > scan) == (b.y > scan)) continue;
                    float first = (a.x + (scan - a.y) * (b.x - a.x) / (b.y - a.y)) * 8 - .5f;
                    if (first >= side * 8) continue;
                    unsigned k = first > 0 ? (unsigned)first : 0;
                    if (k < first) ++k;
                    if (k < side * 8) cross[k] += a.y < b.y ? 1 : -1;
                }
                int winding = 0;
                for (unsigned x = 0; x < side * 8; ++x) {
                    winding += cross[x];
                    if (winding) ++row[x / 8];
                }
            }
            for (unsigned x = 0; x < side; ++x) row[x] = (row[x] * 255 + 32) / 64;
        }
        HeapFree(GetProcessHeap(), 0, cross);
    }
    if (path.edges) HeapFree(GetProcessHeap(), 0, path.edges);
    return ok;
}

// Use the same single-glyph mask as DirectWrite, including its baseline.
// Centering in a padded cell preserves negative left bearings.
__declspec(dllexport) unsigned GetGlyphOutlineW(Handle dc, unsigned ch, unsigned flags,
        GdiGlyphMetrics *metrics, unsigned capacity, uint8_t *data, const int32_t *matrix) {
    unsigned format = flags & ~0x80u;
    Handle font = GetCurrentObject(dc, 6);
    if (!font || !metrics || !matrix || matrix[0] != 65536 || matrix[1] ||
        matrix[2] || matrix[3] != 65536 || ch > 0xffff ||
        (format > 1 && (format < 4 || format > 6))) return UINT32_MAX;
    unsigned id = flags & 0x80 ? ch : dw_glyph_index(ch);
    if (id >= dw_glyph_count(NULL)) return UINT32_MAX;
    uint16_t text[2];
    unsigned n = wxe_glyph_text(id, text);
    unsigned size = wxe_font_height(font);
    Handle surface = n ? WxeGetSurface(0) : 0;
    if (!size || size > 256) return UINT32_MAX;
    unsigned side = 2 * size + 8;
    uint8_t *mask = HeapAlloc(GetProcessHeap(), 0, side * side);
    if (!mask) return UINT32_MAX;
    DwRequest r = {.flags = 0x821, .size = size, .width = side, .height = side};
    unsigned result = UINT32_MAX;
    // Font caches can run on a worker or memory DC before any visible HWND.
    // The local outline also handles those cases without a compositor request.
    int native = surface && surface != UINT32_MAX;
    for (unsigned top = 0; native && top < side; top += r.rows) {
        r.top = top;
        r.rows = side - top < 65536 / side ? side - top : 65536 / side;
        r.mask = (uintptr_t)(mask + top * side);
        native = wxe_text_request(surface, text, n, &r);
    }
    Point origin = {side / 2 - size / 2, side / 2 + size / 4};
    if (native) {
        origin.x = ((int)side - (int)r.measured) / 2;
        origin.y = r.extent * 4 / 5;
    } else if (!glyph_outline_mask(id, size, side, origin, mask)) goto done;
    unsigned x0 = side, y0 = side, x1 = 0, y1 = 0;
    for (unsigned y = 0; y < side; ++y)
        for (unsigned x = 0; x < side; ++x) {
            if (mask[y * side + x] <= 1) continue;
            if (x < x0) x0 = x;
            if (y < y0) y0 = y;
            if (x >= x1) x1 = x + 1;
            if (y >= y1) y1 = y + 1;
        }
    *metrics = (GdiGlyphMetrics){.dx = glyph_pixels(dw_glyphs[id].width, size)};
    if (!x1) { result = 0; goto done; }
    metrics->width = x1 - x0;
    metrics->height = y1 - y0;
    metrics->x = (int)x0 - (int)origin.x;
    metrics->y = (int)origin.y - (int)y0;
    if (!format) { result = 0; goto done; }
    unsigned width = format == 1 ? (metrics->width + 7) / 8 : metrics->width;
    unsigned stride = (width + 3) & ~3u;
    result = stride * metrics->height;
    if (!data) goto done;
    if (capacity < result) { result = UINT32_MAX; goto done; }
    __builtin_memset(data, 0, result);
    for (unsigned y = y0; y < y1; ++y) {
        uint8_t *row = data + stride * (y - y0);
        for (unsigned x = x0; x < x1; ++x) {
            unsigned a = mask[y * side + x];
            if (format == 1) {
                if (a >= 128) row[(x-x0)/8] |= 0x80u >> ((x-x0)%8);
            } else {
                unsigned levels = 1u << (2 * (format - 3));
                row[x-x0] = (a * levels + 127) / 255;
            }
        }
    }
done:
    HeapFree(GetProcessHeap(), 0, mask);
    return result;
}

// Faces of client files have no native mask, fill their outlines.
static void dw_draw_outline(Target *t, Point origin, const DwGlyphRun *run, Brush *b) {
    Path *path;
    PathSink *sink = NULL;
    Hr hr = path_create(t->base.owner, &path);
    if (hr) { fail(t, hr); return; }
    hr = path_open(path, &sink);
    if (!hr) {
        hr = dw_outline(run->face, run->size, run->ids, run->advances, run->offsets, run->count,
                        run->sideways, run->level & 1, &sink->base);
        Hr closed = path_close(sink);
        if (!hr) hr = closed;
        path_release(&sink->base);
    }
    if (hr) fail(t, hr);
    else if (!valid_brush(t, b)) fail(t, WRONG_DOMAIN);
    else {
        // The run moves to its origin, the picture in the brush stays in place.
        Matrix keep = t->matrix, still = b->props.transform;
        b->props.transform.x -= origin.x;
        b->props.transform.y -= origin.y;
        t->matrix.x += origin.x * keep.a + origin.y * keep.c;
        t->matrix.y += origin.x * keep.b + origin.y * keep.d;
        fill_geometry(t, path, b, NULL);
        t->matrix = keep;
        b->props.transform = still;
    }
    path_release(&path->base);
}
static void dw_draw_run(Target *t, Point origin, const DwGlyphRun *run, Brush *b, unsigned mode) {
    GFX_COUNT(GS_DWRITE_GLYPH);
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (!run || !run->face || mode > 2 || !(run->size > 0) || !__builtin_isfinite(run->size) ||
        (run->count && !run->ids)) { fail(t, BAD_ARG); return; }
    if (!run->count) return;
    if (dw_sfnt(run->face)) {
        dw_draw_outline(t, origin, run, b);
        return;
    }
    if (run->face != &dw_face || run->sideways || (run->level & 1) || run->count > 65535) {
        fail(t, dw_unsupported());
        return;
    }
    // Reuse a single-line layout. A zero baseline in uniform spacing
    // places the native mask relative to the supplied baseline origin.
    DwFormat *l = create(NULL, dw_layout, sizeof *l + 5 * sizeof(uint16_t));
    if (!l) { fail(t, NO_MEMORY); return; }
    l->size = run->size;
    l->scale = lower(drawing_dpi(t).y / 96, 256.f / l->size);
    l->width = l->height = l->line = 2 * l->size;
    l->wrap = l->line_mode = 1;
    for (unsigned i = 0; i < run->count && !t->error; ++i) {
        unsigned id = run->ids[i];
        if (id >= dw_glyph_count(run->face)) { fail(t, BAD_ARG); break; }
        l->length = wxe_glyph_text(id, l->names + 2);
        if (!l->length) { fail(t, dw_unsupported()); break; }
        float advance = run->advances ? run->advances[i] : dw_glyphs[id].width * l->size / 2048;
        Point p = origin;
        if (run->offsets) {
            p.x += run->offsets[i].x;
            p.y -= run->offsets[i].y;
        }
        if (!__builtin_isfinite(p.x) || !__builtin_isfinite(p.y) || !__builtin_isfinite(advance)) {
            fail(t, BAD_ARG);
            break;
        }
        dw_draw_locked(t, p, l, b, 0);
        origin.x += advance;
    }
    release(&l->base);
}
// IDWriteTextRenderer for an object's nested glyph runs. Only the original
// draw call has access to the borrowed drawing surface.
typedef struct { Object base; Target *target; Brush *brush; unsigned flags, depth; } DwRenderer;
static Hr dw_renderer_query(Object *o, const Guid *iid, void **out) {
    static const Guid render_id = {0xef8a8135,0x5cc6,0x45fe,{0x88,0x25,0xc5,0xa0,0x72,0x4e,0xb8,0x19}};
    static const Guid snap_id = {0xeaf3a2da,0xecf4,0x4d24,{0xb6,0x44,0xb3,0x4f,0x68,0x42,0x02,0x4b}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &render_id) && !same(iid, &snap_id)) return NO_INTERFACE;
    return dw_return_object(o, out);
}
static Hr dw_snap_disabled(DwRenderer *r, void *client, int *out) {
    (void)client;
    if (!out) return POINTER;
    *out = r->flags & 1;
    return 0;
}
static Hr dw_renderer_matrix(DwRenderer *r, void *client, Matrix *out) {
    (void)client;
    if (!out) return POINTER;
    if (!r->target) return WRONG_STATE;
    *out = r->target->matrix;
    return 0;
}
static Hr dw_renderer_scale(DwRenderer *r, void *client, float *out) {
    (void)client;
    if (!out) return POINTER;
    if (!r->target) return WRONG_STATE;
    *out = drawing_dpi(r->target).y / 96;
    return 0;
}
static Hr dw_renderer_run(DwRenderer *r, void *client, float x, float y, unsigned mode,
                          const DwGlyphRun *run, const void *description, Object *effect) {
    (void)client; (void)description; (void)effect;
    if (!r->target) return WRONG_STATE;
    dw_draw_run(r->target, (Point){x,y}, run, r->brush, mode);
    return r->target->error;
}
static Hr dw_renderer_inline(DwRenderer *r, void *client, float x, float y, Object *obj,
                             int sideways, int rtl, Object *effect) {
    if (!r->target) return WRONG_STATE;
    if (!obj) return BAD_ARG;
    typedef Hr (*Draw)(Object *, void *, DwRenderer *, float, float, int, int, Object *);
    if (r->depth >= 32) return WRONG_STATE;
    ++r->depth;
    Hr hr = ((Draw)obj->methods[3])(obj, client, r, x, y, sideways, rtl, effect);
    --r->depth;
    return hr;
}
static const void *const dw_renderer_methods[] = {
    dw_renderer_query, retain, release, dw_snap_disabled, dw_renderer_matrix, dw_renderer_scale,
    dw_renderer_run, DW_NO(6), DW_NO(6), dw_renderer_inline
};
static void dw_draw_embedded(Target *t, Point origin, DwFormat *l, Brush *b, unsigned flags) {
    if (!ready(t)) return;
    if (!valid_brush(t, b)) { fail(t, WRONG_DOMAIN); return; }
    DwMetrics m;
    unsigned natural;
    Hr hr = dw_measure_layout(l, &m, &natural);
    if (hr) { fail(t, hr); return; }
    float step = natural/l->scale;
    float baseline = l->line_mode ? l->baseline : .8f * step;
    float last = step;
    dw_inline_line(l, &last, &baseline);
    float x = origin.x, y = origin.y + m.top;
    unsigned begin = 0;
    for (;;) {
        unsigned end = dw_inline_end(l, begin);
        unsigned n = dw_prefix_length(dw_string(l) + begin, end - begin);
        int final = begin + n == l->span.first;
        float width = m.width;
        if (m.lines > 1) {
            hr = dw_inline_width(l, begin, begin + n, &width);
            if (hr) { fail(t, hr); return; }
        }
        x = origin.x + dw_align_x(l, width);
        if (n) {
            DwFormat *prefix;
            hr = dw_gdi_layout(NULL, dw_string(l) + begin, n, l, l->width, l->height,
                               l->scale, NULL, 0, &prefix);
            if (hr) { fail(t, hr); return; }
            prefix->align = prefix->paragraph = 0;
            prefix->wrap = 1;
            dw_draw_locked(t, (Point){x, y}, prefix, b, flags);
            dw_format_release(prefix);
        }
        if (final) {
            x += width - l->inline_metrics.width;
            break;
        }
        begin = end;
        y += l->line_mode ? l->line : step;
    }
    DwRenderer *r = create(NULL, dw_renderer_methods, sizeof *r);
    if (!r) { fail(t, NO_MEMORY); return; }
    r->target = t;
    r->brush = b;
    r->flags = flags;
    Object *obj = l->embedded;
    ((unsigned (*)(Object *))obj->methods[1])(obj);
    y += baseline;
    hr = dw_renderer_inline(r, NULL, x, y - l->inline_metrics.baseline, obj, 0, 0, NULL);
    r->target = NULL;
    release(&r->base);
    ((unsigned (*)(Object *))obj->methods[2])(obj);
    if (hr & 0x80000000u) fail(t, hr);
}

static void dw_context_run(Target *t, Point origin, const DwGlyphRun *run, const void *description,
                           Brush *b, unsigned mode) {
    (void)description;
    dw_draw_run(t, origin, run, b, mode);
}

static void dw_draw_text(Target *t, const uint16_t *text, unsigned n, DwFormat *f,
                         const Box *rect, Brush *b, unsigned flags, unsigned mode) {
    if (!rect || mode > 2) { fail(t, BAD_ARG); return; }
    DwFormat *layout;
    Hr hr = dw_gdi_layout(NULL, text, n, f, rect->r-rect->l, rect->b-rect->t,
                          drawing_dpi(t).y/96, NULL, mode != 1, &layout);
    if (hr) { fail(t, hr); return; }
    dw_draw_layout(t, (Point){rect->l, rect->t}, layout, b, flags);
    dw_format_release(layout);
}
#endif // DW_NO_TARGET
