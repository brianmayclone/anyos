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
// Turns the on-curve and control points of a contour into figure segments.
typedef struct {
    Object *sink;
    Point first, start, current, control;
    int begun, first_off, pending;
} DwPen;
static void dw_pen_point(DwPen *p, Point next, int on) {
    if (!p->begun) {
        if (!on && !p->first_off) {
            p->first = next;
            p->first_off = 1;
            return;
        }
        p->start = p->current = on ? next : dw_midpoint(p->first, next);
        ((void (*)(Object *, Point, unsigned))p->sink->methods[5])(p->sink, p->start, 0);
        p->begun = 1;
        if (on) return;
    }
    if (p->pending) {
        Point end = on ? next : dw_midpoint(p->control, next);
        dw_curve(p->sink, p->current, p->control, end);
        p->current = end;
    } else if (on) {
        ((void (*)(Object *, const Point *, unsigned))p->sink->methods[6])(p->sink, &next, 1);
        p->current = next;
    }
    p->pending = !on;
    p->control = next;
}
static void dw_pen_close(DwPen *p) {
    if (p->begun) {
        if (p->pending) {
            Point end = p->first_off ? dw_midpoint(p->control, p->first) : p->start;
            dw_curve(p->sink, p->current, p->control, end);
            p->current = end;
        }
        if (p->first_off) dw_curve(p->sink, p->current, p->first, p->start);
        ((void (*)(Object *, unsigned))p->sink->methods[8])(p->sink, 1);
    }
    *p = (DwPen){.sink = p->sink};
}
static void dw_emit_glyph(Object *sink, unsigned id, float scale, Point origin) {
    const unsigned char *p = dw_contours + dw_offsets[id];
    const unsigned char *limit = dw_contours + dw_offsets[id + 1];
    DwPen pen = {.sink = sink};
    int x = 0, y = 0;
    while (p < limit) {
        int on, last;
        x += dw_delta(&p, &on);
        y += dw_delta(&p, &last);
        dw_pen_point(&pen, (Point){origin.x + scale*x, origin.y - scale*y}, on);
        if (last) dw_pen_close(&pen);
    }
}
static Hr sf_emit_glyph(const DwSfnt *f, Object *sink, unsigned id, float scale, Point origin) {
    SfOutline o = {0};
    sf_load(f, id, &o, 0);
    // An oblique simulation leans by 20 degrees.
    float lean = f->simulations & 2 ? .36397f : 0;
    DwPen pen = {.sink = sink};
    for (unsigned i = 0; i < o.count && !o.error; ++i) {
        SfPoint p = o.at[i];
        dw_pen_point(&pen, (Point){origin.x + scale*(p.x + lean*p.y), origin.y - scale*p.y}, p.on);
        if (p.last) dw_pen_close(&pen);
    }
    if (o.at) HeapFree(GetProcessHeap(), 0, o.at);
    return o.error;
}
static Hr dw_outline(Object *face, float size, const uint16_t *ids, const float *advances,
                     const Point *offsets, unsigned count, int sideways, int rtl, Object *sink) {
    if (!sink || (count && !ids) || !(size > 0) || !__builtin_isfinite(size)) return BAD_ARG;
    if (sideways) return dw_unsupported();
    DwSfnt *file = dw_sfnt(face);
    float scale = size / (file ? file->em : 2048);
    float pen = 0;
    for (unsigned i = 0; i < count; ++i) {
        if (ids[i] >= dw_glyph_count(face) || (advances && !__builtin_isfinite(advances[i])) ||
            (offsets && (!__builtin_isfinite(offsets[i].x) || !__builtin_isfinite(offsets[i].y))))
            return BAD_ARG;
    }
    ((void (*)(Object *, unsigned))sink->methods[3])(sink, 1); // nonzero winding
    for (unsigned i = 0; i < count; ++i) {
        float width = dw_glyph(face, ids[i]).width * scale;
        Point origin = {pen - (rtl ? width : 0), 0};
        if (offsets) {
            origin.x += rtl ? -offsets[i].x : offsets[i].x;
            origin.y -= offsets[i].y;
        }
        if (file) {
            Hr hr = sf_emit_glyph(file, sink, ids[i], scale, origin);
            if (hr) return hr;
        } else dw_emit_glyph(sink, ids[i], scale, origin);
        pen += (rtl ? -1 : 1) * (advances ? advances[i] : width);
    }
    return 0;
}
