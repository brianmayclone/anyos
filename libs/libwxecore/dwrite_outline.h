// SPDX-License-Identifier: MIT
// IDWriteGeometrySink is an ID2D1SimplifiedGeometrySink. Keep the sink
// open for the caller, which can append other runs before calling Close.
static int dw_delta(const unsigned char **cursor, int *flag) {
    unsigned code = 0, shift = 0, byte;
    do {
        byte = *(*cursor)++;
        code |= (byte & 127) << shift;
        shift += 7;
    } while (byte & 128);
    *flag = code & 1;
    return (int)(code >> 2) ^ -(int)((code >> 1) & 1);
}
static Point dw_midpoint(Point a, Point b) {
    return (Point){(a.x + b.x) * .5f, (a.y + b.y) * .5f};
}
// Convert a quadratic segment to an equivalent cubic.
static void dw_curve(Object *sink, Point a, Point c, Point b) {
    Point cubic[3] = {
        {(a.x + 2*c.x) / 3, (a.y + 2*c.y) / 3},
        {(b.x + 2*c.x) / 3, (b.y + 2*c.y) / 3}, b
    };
    ((void (*)(Object *, const Point *, unsigned))sink->methods[7])(sink, cubic, 1);
}
static void dw_emit_glyph(Object *sink, unsigned id, float scale, Point origin) {
    const unsigned char *p = dw_contours + dw_offsets[id];
    const unsigned char *limit = dw_contours + dw_offsets[id + 1];
    int x = 0, y = 0;
    while (p < limit) {
        Point first = {0}, start = {0}, current = {0}, control = {0};
        int begun = 0, first_off = 0, pending = 0, last;
        do {
            int on;
            x += dw_delta(&p, &on);
            y += dw_delta(&p, &last);
            Point next = {origin.x + scale*x, origin.y - scale*y};
            if (!begun) {
                if (!on && !first_off) {
                    first = next;
                    first_off = 1;
                    continue;
                }
                start = current = on ? next : dw_midpoint(first, next);
                ((void (*)(Object *, Point, unsigned))sink->methods[5])(sink, start, 0);
                begun = 1;
                if (on) continue;
            }
            if (pending) {
                Point end = on ? next : dw_midpoint(control, next);
                dw_curve(sink, current, control, end);
                current = end;
            } else if (on) {
                ((void (*)(Object *, const Point *, unsigned))sink->methods[6])(sink, &next, 1);
                current = next;
            }
            pending = !on;
            control = next;
        } while (!last);
        if (!begun) continue;
        if (pending) {
            Point end = first_off ? dw_midpoint(control, first) : start;
            dw_curve(sink, current, control, end);
            current = end;
        }
        if (first_off) dw_curve(sink, current, first, start);
        ((void (*)(Object *, unsigned))sink->methods[8])(sink, 1);
    }
}
static Hr dw_outline(Object *face, float size, const uint16_t *ids, const float *advances,
                     const Point *offsets, unsigned count, int sideways, int rtl, Object *sink) {
    if (!sink || (count && !ids) || !(size > 0) || !__builtin_isfinite(size)) return BAD_ARG;
    if (sideways) return dw_unsupported();
    float scale = size / 2048.f;
    float pen = 0;
    for (unsigned i = 0; i < count; ++i) {
        if (ids[i] >= dw_glyph_count(face) || (advances && !__builtin_isfinite(advances[i])) ||
            (offsets && (!__builtin_isfinite(offsets[i].x) || !__builtin_isfinite(offsets[i].y))))
            return BAD_ARG;
    }
    ((void (*)(Object *, unsigned))sink->methods[3])(sink, 1); // nonzero winding
    for (unsigned i = 0; i < count; ++i) {
        float width = dw_glyphs[ids[i]].width * scale;
        Point origin = {pen - (rtl ? width : 0), 0};
        if (offsets) {
            origin.x += rtl ? -offsets[i].x : offsets[i].x;
            origin.y -= offsets[i].y;
        }
        dw_emit_glyph(sink, ids[i], scale, origin);
        pen += (rtl ? -1 : 1) * (advances ? advances[i] : width);
    }
    return 0;
}
