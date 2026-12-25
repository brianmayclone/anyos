// SPDX-License-Identifier: MIT
// ID2D1StrokeStyle1, and the outline that a pen leaves along a path. The
// outline consists of overlapping pieces with one common orientation, so a
// nonzero winding fill covers every point exactly once.
#pragma once
enum { CAP_FLAT, CAP_SQUARE, CAP_ROUND, CAP_TRIANGLE };
enum { JOIN_MITER, JOIN_BEVEL, JOIN_ROUND, JOIN_MITER_OR_BEVEL };
enum { DASH_SOLID, DASH_CUSTOM = 5 };
enum { STROKE_NORMAL, STROKE_FIXED, STROKE_HAIRLINE };
enum { MAX_DASHES_DRAWN = 100000 };
typedef struct { unsigned start, end, dash_cap, join; float miter; unsigned dash; float offset; } StrokeDesc;
typedef struct { StrokeDesc base; unsigned transform; } StrokeDesc1;
struct StrokeStyle { Object base; StrokeDesc1 desc; unsigned count; float dashes[]; };
_Static_assert(sizeof(StrokeDesc) == 28 && sizeof(StrokeDesc1) == 32, "D2D1_STROKE_STYLE_PROPERTIES ABI");
static const void *const stroke_methods[14];

static Hr stroke_query(Object *o, const Guid *iid, void **out) {
    static const Guid id = RESOURCE_ID(0x2cd9069d);
    static const Guid id1 = {0x10a72a66,0xe91c,0x43f4,{0x99,0x3f,0xdd,0xf4,0xb8,0x2b,0x0b,0x4a}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid,&unknown) && !same(iid,&resource) && !same(iid,&id) && !same(iid,&id1)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static Hr stroke_create1(Factory *f, const StrokeDesc1 *desc, const float *dashes, unsigned count, StrokeStyle **out) {
    // Lengths and gaps of the predefined styles, in units of the pen width.
    static const float patterns[4][6] = {{2,2}, {0,2}, {2,2,0,2}, {2,2,0,2,0,2}};
    static const unsigned char lengths[4] = {2, 2, 4, 6};
    GFX_COUNT(GS_STROKE);
    if (!out) return POINTER;
    *out = NULL;
    if (!desc) return BAD_ARG;
    const StrokeDesc *d = &desc->base;
    if (d->start > CAP_TRIANGLE || d->end > CAP_TRIANGLE || d->dash_cap > CAP_TRIANGLE ||
        d->join > JOIN_MITER_OR_BEVEL || d->dash > DASH_CUSTOM || desc->transform > STROKE_HAIRLINE ||
        !__builtin_isfinite(d->miter) || !__builtin_isfinite(d->offset)) return BAD_ARG;
    if (d->dash == DASH_CUSTOM ? !dashes || !count || count > 65536 : count != 0) return BAD_ARG;
    if (d->dash && d->dash != DASH_CUSTOM) {
        dashes = patterns[d->dash - 1];
        count = lengths[d->dash - 1];
    }
    for (unsigned i = 0; i < count; ++i)
        if (!(dashes[i] >= 0) || !__builtin_isfinite(dashes[i])) return BAD_ARG;
    StrokeStyle *s = create(f, stroke_methods, sizeof *s + count * sizeof *dashes);
    if (!s) return NO_MEMORY;
    s->desc = *desc;
    s->count = count;
    for (unsigned i = 0; i < count; ++i) s->dashes[i] = dashes[i];
    *out = s;
    return 0;
}
static Hr stroke_create(Factory *f, const StrokeDesc *desc, const float *dashes, unsigned count, StrokeStyle **out) {
    StrokeDesc1 full = {0};
    if (desc) full.base = *desc;
    return stroke_create1(f, desc ? &full : NULL, dashes, count, out);
}
static unsigned stroke_start(StrokeStyle *s) { return s->desc.base.start; }
static unsigned stroke_end(StrokeStyle *s) { return s->desc.base.end; }
static unsigned stroke_dash_cap(StrokeStyle *s) { return s->desc.base.dash_cap; }
static float stroke_miter(StrokeStyle *s) { return s->desc.base.miter; }
static unsigned stroke_join(StrokeStyle *s) { return s->desc.base.join; }
static float stroke_offset(StrokeStyle *s) { return s->desc.base.offset; }
static unsigned stroke_dash(StrokeStyle *s) { return s->desc.base.dash; }
static unsigned stroke_count(StrokeStyle *s) { return s->count; }
static void stroke_dashes(StrokeStyle *s, float *out, unsigned count) {
    for (unsigned i = 0; out && i < count; ++i) out[i] = i < s->count ? s->dashes[i] : 0;
}
static unsigned stroke_transform(StrokeStyle *s) { return s->desc.transform; }
static const void *const stroke_methods[] = {
    stroke_query, retain, release, get_factory, stroke_start, stroke_end, stroke_dash_cap, stroke_miter,
    stroke_join, stroke_offset, stroke_dash, stroke_count, stroke_dashes, stroke_transform
};
// A missing style is a solid pen with flat caps and mitered corners.
static Hr stroke_check(const Factory *f, const StrokeStyle *s) {
    if (!s) return 0;
    if (s->base.methods != stroke_methods) return BAD_ARG;
    return s->base.owner == f ? 0 : WRONG_DOMAIN;
}

typedef struct {
    Path *out;
    float half, limit;
    StrokeDesc desc;
    unsigned sides; // of the polygon that stands for a round piece
} Pen;
static Point along(Point p, Point d, float n) { return (Point){p.x + d.x*n, p.y + d.y*n}; }
static Point left_of(Point d) { return (Point){-d.y, d.x}; }
static void pen_piece(Pen *pen, const Point *p, unsigned n) {
    PathSink sink = {.path = pen->out};
    double area = 0;
    for (unsigned i = 1; i + 1 < n; ++i) area += mesh_cross(p[0], p[i], p[i+1]);
    if (!area) return;
    path_begin(&sink, p[0], 0);
    for (unsigned i = 1; i < n; ++i) path_line(&sink, p[area > 0 ? i : n - i]);
    path_end(&sink, 1);
}
static void pen_circle(Pen *pen, Point at) {
    Point p[64];
    for (unsigned i = 0; i < pen->sides; ++i) {
        double a = 6.283185307179586 * i / pen->sides;
        p[i] = (Point){at.x + pen->half*(float)cos(a), at.y + pen->half*(float)sin(a)};
    }
    pen_piece(pen, p, pen->sides);
}
static void pen_segment(Pen *pen, Point a, Point b, Point d) {
    Point n = left_of(d);
    Point p[4] = {along(a,n,pen->half), along(b,n,pen->half), along(b,n,-pen->half), along(a,n,-pen->half)};
    pen_piece(pen, p, 4);
}
// The direction points away from the line.
static void pen_cap(Pen *pen, Point at, Point d, unsigned kind) {
    float half = pen->half;
    Point n = left_of(d), a = along(at,n,half), b = along(at,n,-half);
    if (kind == CAP_ROUND) pen_circle(pen, at);
    else if (kind == CAP_SQUARE) pen_piece(pen, (Point[]){a, along(a,d,half), along(b,d,half), b}, 4);
    else if (kind == CAP_TRIANGLE) pen_piece(pen, (Point[]){a, along(at,d,half), b}, 3);
}
static void pen_join(Pen *pen, Point at, Point from, Point to, int round) {
    float cross = from.x*to.y - from.y*to.x, dot = from.x*to.x + from.y*to.y;
    if (dot > 0 && __builtin_fabsf(cross) < 1e-6f) return;
    float side = cross > 0 ? -pen->half : pen->half;
    Point a = along(at,left_of(from),side), b = along(at,left_of(to),side);
    unsigned kind = round ? JOIN_ROUND : pen->desc.join;
    // Between the parts of a flattened curve every kind looks the same.
    if (dot > .97f) kind = JOIN_MITER;
    if (kind == JOIN_ROUND) { pen_circle(pen, at); return; }
    // The miter extends by 1/cos of half the change in direction.
    float c = (float)sqrt(upper(0,(1+dot)*.5f)), s = (float)sqrt(upper(0,(1-dot)*.5f));
    if (kind != JOIN_BEVEL && c*pen->limit >= 1) {
        Point n = {(a.x+b.x-2*at.x)/(1+dot), (a.y+b.y-2*at.y)/(1+dot)};
        pen_piece(pen, (Point[]){at, a, {at.x+n.x, at.y+n.y}, b}, 4);
    } else if (kind == JOIN_MITER) {
        float cut = pen->half*(pen->limit - c)/s; // a plain miter is clipped at the limit
        pen_piece(pen, (Point[]){at, a, along(a,from,cut), along(b,to,-cut), b}, 5);
    } else pen_piece(pen, (Point[]){at, a, b}, 3);
}

// Position in the dash pattern. An odd pattern repeats with roles swapped.
typedef struct { const float *lengths; unsigned count, index; float unit, left; } Dashes;
static void dash_next(Dashes *d) {
    d->index = (d->index + 1) % (2*d->count);
    d->left = d->lengths[d->index % d->count] * d->unit;
}
static void dash_begin(Dashes *d, float offset) {
    double total = 0;
    for (unsigned i = 0; i < d->count; ++i) total += 2.0*d->lengths[i]*d->unit;
    double at = (double)offset*d->unit/total;
    at -= (double)(int64_t)at;
    at = (at < 0 ? at + 1 : at) * total;
    d->index = 2*d->count - 1;
    dash_next(d);
    for (unsigned i = 0; i < 2*d->count && at >= d->left && at > 0; ++i) {
        at -= d->left;
        dash_next(d);
    }
    d->left = upper(0, d->left - (float)at);
}
static int edge_direction(const PathEdge *e, const Matrix *m, Point *a, Point *b, Point *d, float *length) {
    *length = (float)path_edge_length(*e, *m, a, b);
    if (!(*length > 0)) return 0;
    *d = (Point){(b->x-a->x) / *length, (b->y-a->y) / *length};
    return 1;
}
// One connected run of drawn edges; a loop joins its end to its start.
static void pen_run(Pen *pen, const PathEdge *edges, unsigned n, const Matrix *m, Dashes dash, int loop) {
    const StrokeDesc *s = &pen->desc;
    Point a, b, d, start = {0}, first = {0}, last = {0}, prev = {0};
    float length;
    int begun = 0, active = 0, from_start = 0, dashed = dash.count != 0;
    for (unsigned i = 0; i < n && !pen->out->error; ++i) {
        if (!edge_direction(edges + i, m, &a, &b, &d, &length)) { if (!begun) start = a; continue; }
        if (active) pen_join(pen, a, prev, d, edges[i].mark & EDGE_ROUND);
        float at = 0;
        do {
            int on = !dashed || !(dash.index & 1);
            float step = dashed ? lower(dash.left, length-at) : length;
            Point p = along(a,d,at), q = at+step >= length ? b : along(a,d,at+step);
            if (on && !active) {
                active = 1;
                if (begun) pen_cap(pen, p, (Point){-d.x,-d.y}, s->dash_cap);
                else if (loop) from_start = 1;
                else pen_cap(pen, p, (Point){-d.x,-d.y}, s->start);
            }
            if (!begun) { begun = 1; start = a; first = d; }
            if (on && step > 0) pen_segment(pen, p, q, d);
            at += step;
            if (dashed && (dash.left -= step) <= 0) {
                if (on) { pen_cap(pen, q, d, s->dash_cap); active = 0; }
                dash_next(&dash);
            }
        } while (at < length && !pen->out->error);
        prev = d;
        last = b;
    }
    if (!begun) { // a figure without any length only shows its caps
        if (n) {
            pen_cap(pen, start, (Point){-1,0}, s->start);
            pen_cap(pen, start, (Point){1,0}, s->end);
        }
        return;
    }
    if (active && from_start) pen_join(pen, start, prev, first, edges[0].mark & EDGE_ROUND);
    else if (active) pen_cap(pen, last, prev, loop ? s->dash_cap : s->end);
    else if (from_start) pen_cap(pen, start, (Point){-first.x,-first.y}, s->dash_cap);
}
// Collect the outline of a pen along a path. The matrix is applied before
// the pen, the scale only decides how smooth round pieces need to be.
// Free the edges of the result with stroke_free, also after a failure.
static Hr stroke_outline(const Path *p, float width, const StrokeStyle *style, const Matrix *m, float scale, Path *out) {
    *out = (Path){.winding = 1, .opened = 1};
    if (!(width >= 0) || !__builtin_isfinite(width)) return BAD_ARG;
    if (!width) { out->closed = 1; return 0; }
    Pen pen = {.out = out, .half = width*.5f, .desc = {.miter = 10}};
    if (style) pen.desc = style->desc.base;
    pen.limit = upper(1, pen.desc.miter);
    float radius = lower(1e4f, pen.half * scale);
    pen.sides = 8 + 4*(unsigned)sqrt(upper(0, radius));
    if (pen.sides > 64) pen.sides = 64;
    Dashes dash = {.unit = width};
    double sum = 0, length = 0;
    for (unsigned i = 0; style && i < style->count; ++i) sum += (double)style->dashes[i]*width;
    Point a, b;
    if (sum > 0)
        for (unsigned i = 0; i < p->count; ++i) length += path_edge_length(p->edges[i], *m, &a, &b);
    // Dashes too fine to be seen would only take time.
    if (sum > 0 && length < sum*MAX_DASHES_DRAWN) {
        dash.lengths = style->dashes;
        dash.count = style->count;
        dash_begin(&dash, pen.desc.offset);
    }
    for (unsigned i = 0; i < p->count && !out->error;) {
        unsigned end = i + 1;
        while (end < p->count && !(p->edges[end].mark & EDGE_FIRST)) ++end;
        int loop = !!(p->edges[end-1].mark & EDGE_CLOSED);
        for (unsigned k = i; k < end; ++k) loop &= p->edges[k].stroke;
        while (i < end) {
            unsigned run = i;
            while (run < end && p->edges[run].stroke) ++run;
            if (run > i) pen_run(&pen, p->edges + i, run - i, m, dash, loop);
            i = run + 1;
        }
        i = end;
    }
    out->closed = 1;
    return out->error;
}
static void stroke_free(Path *p) {
    if (p->edges) HeapFree(GetProcessHeap(), 0, p->edges);
    p->edges = NULL;
}
static float matrix_scale(Matrix m) {
    return (float)sqrt(((double)m.a*m.a + (double)m.b*m.b + (double)m.c*m.c + (double)m.d*m.d) * .5);
}

static Hr path_outline(Path *p, float width, const StrokeStyle *style, const Matrix *matrix, Path *out) {
    *out = (Path){0};
    Hr hr = path_status(p);
    if (!hr) hr = stroke_check(p->base.owner, style);
    // The scaling of the pen is a property of drawing, not of geometry.
    return hr ? hr : stroke_outline(p, width, style, &identity, matrix_scale(path_matrix(matrix)), out);
}
static Hr path_widened_bounds(Path *p, float width, StrokeStyle *style, const Matrix *matrix, float tolerance, Box *out) {
    (void)tolerance;
    if (!out) return POINTER;
    Path wide;
    Hr hr = path_outline(p, width, style, matrix, &wide);
    if (!hr) hr = path_bounds(wide.count ? &wide : p, matrix, out);
    stroke_free(&wide);
    return hr;
}
static Hr path_stroke_contains(Path *p, Point at, float width, StrokeStyle *style, const Matrix *matrix,
                               float tolerance, int *out) {
    if (!out) return POINTER;
    *out = 0;
    Path wide;
    Hr hr = path_outline(p, width, style, matrix, &wide);
    if (!hr) hr = path_fill_contains(&wide, at, matrix, tolerance, out);
    stroke_free(&wide);
    return hr;
}
static Hr path_widen(Path *p, float width, StrokeStyle *style, const Matrix *matrix, float tolerance, Object *sink) {
    if (!sink) return BAD_ARG;
    Path wide;
    Hr hr = path_outline(p, width, style, matrix, &wide);
    if (!hr) hr = path_simplify(&wide, 1, matrix, tolerance, sink);
    stroke_free(&wide);
    return hr;
}
