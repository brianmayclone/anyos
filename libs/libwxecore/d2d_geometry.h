// SPDX-License-Identifier: MIT
// Rectangle, rounded rectangle, ellipse, group and transformed geometries.
// Each one stores the flattened edges of a closed path plus its description,
// so that drawing, realizations and queries share the path implementation.
#pragma once
typedef struct {
    Path path;
    union { Box box; Rounded round; Ellipse ellipse; Matrix matrix; } desc;
    unsigned count;
    Path *sources[];
} Shape;

static Hr shape_new(Factory *f, unsigned kind, unsigned sources, Shape **out) {
    if (sources > (1u << 16)) return NO_MEMORY;
    Shape *s = create(f, shape_methods[kind], sizeof *s + sources * sizeof *s->sources);
    if (!s) return NO_MEMORY;
    s->path.opened = 1;
    *out = s;
    return 0;
}
static Hr shape_finish(Shape *s, void **out) {
    s->path.closed = 1;
    if (s->path.error) {
        Hr hr = s->path.error;
        path_release(&s->path.base);
        return hr;
    }
    *out = s;
    return 0;
}
static void shape_sources(Path *p) {
    Shape *s = (Shape *)p;
    for (unsigned i = 0; i < s->count; ++i) path_release(&s->sources[i]->base);
}

static void shape_round(Path *p, Box b, float rx, float ry) {
    PathSink sink = {.path = p};
    float w = __builtin_fabsf(b.r - b.l) * .5f, h = __builtin_fabsf(b.b - b.t) * .5f;
    rx = lower(__builtin_fabsf(rx), w);
    ry = lower(__builtin_fabsf(ry), h);
    if (!(rx > 0 && ry > 0)) {
        path_begin(&sink, (Point){b.l, b.t}, 0);
        path_line(&sink, (Point){b.r, b.t});
        path_line(&sink, (Point){b.r, b.b});
        path_line(&sink, (Point){b.l, b.b});
        path_end(&sink, 1);
        return;
    }
    // A cubic with these control points stays within 0.03 % of the arc.
    float x = rx * .44771525f, y = ry * .44771525f;
    float l = lower(b.l, b.r), r = upper(b.l, b.r), t = lower(b.t, b.b), d = upper(b.t, b.b);
    path_begin(&sink, (Point){l + rx, t}, 0);
    if (r - rx > l + rx) path_line(&sink, (Point){r - rx, t});
    path_cubic(&sink, &(Cubic){{r - x, t}, {r, t + y}, {r, t + ry}});
    if (d - ry > t + ry) path_line(&sink, (Point){r, d - ry});
    path_cubic(&sink, &(Cubic){{r, d - y}, {r - x, d}, {r - rx, d}});
    if (r - rx > l + rx) path_line(&sink, (Point){l + rx, d});
    path_cubic(&sink, &(Cubic){{l + x, d}, {l, d - y}, {l, d - ry}});
    if (d - ry > t + ry) path_line(&sink, (Point){l, t + ry});
    path_cubic(&sink, &(Cubic){{l, t + y}, {l + x, t}, {l + rx, t}});
    path_end(&sink, 1);
}
static Hr shape_box(Factory *f, const Box *box, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!box) return BAD_ARG;
    Shape *s;
    Hr hr = shape_new(f, SHAPE_BOX, 0, &s);
    if (hr) return hr;
    s->desc.box = *box;
    shape_round(&s->path, *box, 0, 0);
    return shape_finish(s, out);
}
static Hr shape_rounded(Factory *f, const Rounded *round, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!round) return BAD_ARG;
    Shape *s;
    Hr hr = shape_new(f, SHAPE_ROUND, 0, &s);
    if (hr) return hr;
    s->desc.round = *round;
    shape_round(&s->path, round->box, round->x, round->y);
    return shape_finish(s, out);
}
static Hr shape_ellipse(Factory *f, const Ellipse *e, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!e) return BAD_ARG;
    Shape *s;
    Hr hr = shape_new(f, SHAPE_ELLIPSE, 0, &s);
    if (hr) return hr;
    s->desc.ellipse = *e;
    shape_round(&s->path, (Box){e->center.x - e->x, e->center.y - e->y, e->center.x + e->x, e->center.y + e->y},
                e->x, e->y);
    return shape_finish(s, out);
}

static void shape_append(Shape *s, Path *source, const Matrix *m) {
    Path *p = &s->path;
    for (unsigned i = 0; i < source->count && !p->error; ++i) {
        PathEdge e = source->edges[i];
        p->current = m ? transform(*m, e.a.x, e.a.y) : e.a;
        p->hollow = !e.fill;
        path_edge(p, m ? transform(*m, e.b.x, e.b.y) : e.b, e.stroke);
        if (!p->error) p->edges[p->count - 1].mark = e.mark;
    }
    p->segments += source->segments;
    p->figures += source->figures;
    retain(&source->base);
    s->sources[s->count++] = source;
}
static Hr shape_source(Factory *f, const Path *source) {
    if (!path_is(source)) return BAD_ARG;
    return source->base.owner != f ? WRONG_DOMAIN : path_status(source);
}
static Hr shape_group(Factory *f, unsigned mode, Path **sources, unsigned count, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (mode > 1 || (count && !sources)) return BAD_ARG;
    LOCK(f);
    for (unsigned i = 0; i < count; ++i) {
        Hr hr = shape_source(f, sources[i]);
        if (hr) return hr;
    }
    Shape *s;
    Hr hr = shape_new(f, SHAPE_GROUP, count, &s);
    if (hr) return hr;
    s->path.winding = mode;
    for (unsigned i = 0; i < count; ++i) shape_append(s, sources[i], NULL);
    return shape_finish(s, out);
}
static Hr shape_transformed(Factory *f, Path *source, const Matrix *matrix, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!matrix) return BAD_ARG;
    LOCK(f);
    Hr hr = shape_source(f, source);
    if (hr) return hr;
    Shape *s;
    hr = shape_new(f, SHAPE_TRANSFORMED, 1, &s);
    if (hr) return hr;
    s->path.winding = source->winding;
    s->desc.matrix = *matrix;
    shape_append(s, source, matrix);
    return shape_finish(s, out);
}

static void shape_get_box(Shape *s, Box *out) { if (out) *out = s->desc.box; }
static void shape_get_round(Shape *s, Rounded *out) { if (out) *out = s->desc.round; }
static void shape_get_ellipse(Shape *s, Ellipse *out) { if (out) *out = s->desc.ellipse; }
static void shape_get_matrix(Shape *s, Matrix *out) { if (out) *out = s->desc.matrix; }
static unsigned shape_mode(Shape *s) { return s->path.winding; }
static unsigned shape_count(Shape *s) { return s->count; }
static void shape_get_sources(Shape *s, Path **out, unsigned count) {
    for (unsigned i = 0; out && i < count; ++i) {
        out[i] = i < s->count ? s->sources[i] : NULL;
        if (out[i]) retain(&out[i]->base);
    }
}
static void shape_get_source(Shape *s, Path **out) { shape_get_sources(s, out, 1); }

#define GEOMETRY_METHODS \
    path_query, retain, path_release, get_factory, path_bounds, path_widened_bounds, \
    path_stroke_contains, path_fill_contains, no_effect, path_simplify, no_effect, no_effect, \
    no_effect, no_effect, path_length, path_point_at, path_widen
static const void *const path_methods[] = {
    GEOMETRY_METHODS, path_open, path_stream, path_segments, path_figures, no_effect
};
static const void *const box_methods[] = {GEOMETRY_METHODS, shape_get_box};
static const void *const round_methods[] = {GEOMETRY_METHODS, shape_get_round};
static const void *const ellipse_methods[] = {GEOMETRY_METHODS, shape_get_ellipse};
static const void *const group_methods[] = {GEOMETRY_METHODS, shape_mode, shape_count, shape_get_sources};
static const void *const transformed_methods[] = {GEOMETRY_METHODS, shape_get_source, shape_get_matrix};
static const Table shape_methods[SHAPES] = {
    path_methods, box_methods, round_methods, ellipse_methods, group_methods, transformed_methods
};
