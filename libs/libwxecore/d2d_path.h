// SPDX-License-Identifier: MIT
// ID2D1PathGeometry and its single-use geometry sink. Store flattened edges
// in path coordinates. The drawing transform is applied when the path is used.
#pragma once
typedef struct { Point a, b; unsigned short fill, stroke; unsigned mark; } PathEdge;
// First edge of a figure, and the final edge back to its start: either part of
// the outline (CLOSED) or present only to fill an open figure (IMPLIED).
// ROUND asks for a round join at the start of the edge.
enum { EDGE_FIRST = 1, EDGE_CLOSED = 2, EDGE_IMPLIED = 4, EDGE_ROUND = 8 };
enum { SHAPE_PATH, SHAPE_BOX, SHAPE_ROUND, SHAPE_ELLIPSE, SHAPE_GROUP, SHAPE_TRANSFORMED, SHAPES };
typedef struct {
    Object base;
    PathEdge *edges;
    unsigned count, capacity, segments, figures;
    Point start, current;
    unsigned opened, closed, active, hollow, first, winding, flags;
    Hr error;
} Path;
typedef struct { Object base; Path *path; } PathSink;
typedef struct { Point a, b; } Quadratic;
typedef struct { Point a, b, c; } Cubic;
static const void *const path_methods[22], *const path_sink_methods[15];
static const Table shape_methods[SHAPES];
extern double sin(double), cos(double), sqrt(double), acos(double);

static int path_kind(const Object *o) {
    for (int i = 0; i < SHAPES; ++i)
        if (o->methods == shape_methods[i]) return i;
    return -1;
}
static int path_is(const Path *p) { return p && path_kind(&p->base) >= 0; }
static void shape_sources(Path *);

static Hr path_query(Object *o, const Guid *iid, void **out) {
    static const Guid geometry = RESOURCE_ID(0x2cd906a1);
    static const Guid kinds[] = {RESOURCE_ID(0x2cd906a5), RESOURCE_ID(0x2cd906a2), RESOURCE_ID(0x2cd906a3),
                                 RESOURCE_ID(0x2cd906a4), RESOURCE_ID(0x2cd906a6), RESOURCE_ID(0x2cd906bb)};
    static const Guid path1 = {0x62baa2d2,0xab54,0x41b7,{0xb8,0x72,0x78,0x7e,1,6,0xa4,0x21}};
    static const Guid simple = RESOURCE_ID(0x2cd9069e), sink = RESOURCE_ID(0x2cd9069f);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    int kind = path_kind(o);
    int ok = kind >= 0
        ? same(iid,&resource) || same(iid,&geometry) || same(iid,kinds + kind) || (!kind && same(iid,&path1))
        : same(iid,&simple) || same(iid,&sink);
    if (!ok && !same(iid,&unknown)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned path_release(Object *o) {
    unsigned refs = __atomic_sub_fetch(&o->refs,1,__ATOMIC_ACQ_REL);
    if (refs) return refs;
    int kind = path_kind(o);
    if (kind >= 0) {
        Path *p = (Path *)o;
        if (kind) shape_sources(p);
        if (p->edges) HeapFree(GetProcessHeap(),0,p->edges);
    } else path_release(&((PathSink *)o)->path->base);
    release(&o->owner->base);
    HeapFree(GetProcessHeap(),0,o);
    return 0;
}
static Hr path_create(Factory *f, Path **out) {
    GFX_COUNT(GS_GEOMETRY_PATH);
    if (!out) return POINTER;
    *out = create(f,path_methods,sizeof(Path));
    return *out ? 0 : NO_MEMORY;
}
static Hr path_open(Path *p, PathSink **out) {
    if (!out) return POINTER;
    *out = NULL;
    LOCK(p->base.owner);
    if (p->opened) return WRONG_STATE;
    PathSink *sink = create(p->base.owner,path_sink_methods,sizeof *sink);
    if (!sink) return NO_MEMORY;
    sink->path = p;
    retain(&p->base);
    p->opened = 1;
    *out = sink;
    return 0;
}
static void path_mode(PathSink *s, unsigned mode) {
    Path *p = s->path;
    if (p->closed || p->error) return;
    if (p->figures || mode > 1) p->error = WRONG_STATE;
    else p->winding = mode;
}
static void path_flags(PathSink *s, unsigned flags) {
    if (!s->path->closed) s->path->flags = flags;
}
static int path_finite(Point p) { return __builtin_isfinite(p.x) && __builtin_isfinite(p.y); }
static void path_begin(PathSink *s, Point start, unsigned hollow) {
    Path *p = s->path;
    if (p->closed || p->error) return;
    if (p->active || hollow > 1) { p->error = WRONG_STATE; return; }
    if (!path_finite(start)) { p->error = BAD_NUMBER; return; }
    p->active = p->first = 1;
    p->hollow = hollow;
    p->start = p->current = start;
    ++p->figures;
}
static void path_edge(Path *p, Point end, unsigned stroke) {
    if (!path_finite(end)) { p->error = BAD_NUMBER; return; }
    if (p->count == p->capacity) {
        if (p->capacity >= 1u << 20) { p->error = NO_MEMORY; return; }
        unsigned cap = p->capacity ? 2*p->capacity : 16;
        PathEdge *next = HeapAlloc(GetProcessHeap(),0,cap * sizeof *next);
        if (!next) { p->error = NO_MEMORY; return; }
        if (p->edges) {
            __builtin_memcpy(next,p->edges,p->count * sizeof *next);
            HeapFree(GetProcessHeap(),0,p->edges);
        }
        p->capacity = cap;
        p->edges = next;
    }
    p->edges[p->count++] = (PathEdge){p->current,end,!p->hollow,stroke && !(p->flags & 1),(p->first ? EDGE_FIRST : 0) | (p->flags & 2 ? EDGE_ROUND : 0)};
    p->first = 0;
    p->current = end;
}
static int path_ready(Path *p) {
    if (p->closed || p->error) return 0;
    if (!p->active) { p->error = WRONG_STATE; return 0; }
    return 1;
}
static void path_line(PathSink *s, Point end) {
    if (!path_ready(s->path)) return;
    path_edge(s->path,end,1);
    ++s->path->segments;
}
static void path_end(PathSink *s, unsigned closed) {
    Path *p = s->path;
    if (!path_ready(p)) return;
    if (closed > 1) { p->error = BAD_ARG; return; }
    // Even open figures have a closing edge for filling.
    if (closed || !p->hollow) {
        path_edge(p,p->start,closed);
        if (!p->error) p->edges[p->count - 1].mark |= closed ? EDGE_CLOSED : EDGE_IMPLIED;
    }
    p->segments += closed;
    p->active = 0;
}
static Hr path_close(PathSink *s) {
    Path *p = s->path;
    if (p->closed) return WRONG_STATE;
    p->closed = 1;
    if (!p->error && p->active) p->error = WRONG_STATE;
    return p->error;
}
static Point path_mid(Point a, Point b) {
    return (Point){a.x*.5f+b.x*.5f,a.y*.5f+b.y*.5f};
}
static void path_curve(Path *p, Point a, Point b, Point c, Point d, unsigned depth) {
    if (p->error) return;
    float x = __builtin_fabsf(a.x-2*b.x+c.x)+__builtin_fabsf(b.x-2*c.x+d.x);
    float y = __builtin_fabsf(a.y-2*b.y+c.y)+__builtin_fabsf(b.y-2*c.y+d.y);
    if (depth == 10 || x+y <= .25f) { path_edge(p,d,1); return; }
    Point ab = path_mid(a,b), bc = path_mid(b,c), cd = path_mid(c,d);
    Point l = path_mid(ab,bc), r = path_mid(bc,cd), mid = path_mid(l,r);
    path_curve(p,a,ab,l,mid,depth+1);
    path_curve(p,mid,r,cd,d,depth+1);
}
static void path_cubic(PathSink *s, const Cubic *c) {
    Path *p = s->path;
    if (!path_ready(p)) return;
    if (!c) { p->error = BAD_ARG; return; }
    if (!path_finite(c->a) || !path_finite(c->b) || !path_finite(c->c)) {
        p->error = BAD_NUMBER;
        return;
    }
    path_curve(p,p->current,c->a,c->b,c->c,0);
    ++p->segments;
}
static void path_quad(PathSink *s, const Quadratic *q) {
    Path *p = s->path;
    if (!path_ready(p)) return;
    if (!q) { p->error = BAD_ARG; return; }
    Cubic c = {{(p->current.x+2*q->a.x)/3,(p->current.y+2*q->a.y)/3},
               {(q->b.x+2*q->a.x)/3,(q->b.y+2*q->a.y)/3},q->b};
    path_cubic(s,&c);
}
static void path_lines(PathSink *s, const Point *points, unsigned n) {
    if (!path_ready(s->path)) return;
    if (n && !points) { s->path->error = BAD_ARG; return; }
    for (unsigned i = 0; i < n && !s->path->error; ++i) path_line(s,points[i]);
}
static void path_cubics(PathSink *s, const Cubic *curves, unsigned n) {
    if (!path_ready(s->path)) return;
    if (n && !curves) { s->path->error = BAD_ARG; return; }
    for (unsigned i = 0; i < n && !s->path->error; ++i) path_cubic(s,curves+i);
}
static void path_quads(PathSink *s, const Quadratic *curves, unsigned n) {
    if (!path_ready(s->path)) return;
    if (n && !curves) { s->path->error = BAD_ARG; return; }
    for (unsigned i = 0; i < n && !s->path->error; ++i) path_quad(s,curves+i);
}
// D2D1_ARC_SEGMENT names its end point. Derive the center in the unit circle
// of the rotated ellipse and emit one cubic per quarter turn at most.
typedef struct { Point end, radius; float angle; unsigned clockwise, large; } Arc;
_Static_assert(sizeof(Arc) == 28, "D2D1_ARC_SEGMENT ABI");
static void path_arc(PathSink *s, const Arc *arc) {
    Path *p = s->path;
    if (!path_ready(p)) return;
    if (!arc || arc->clockwise > 1 || arc->large > 1) { p->error = BAD_ARG; return; }
    Point from = p->current, to = arc->end;
    double rx = __builtin_fabsf(arc->radius.x), ry = __builtin_fabsf(arc->radius.y);
    if (!path_finite(to) || !__builtin_isfinite(rx + ry + arc->angle)) { p->error = BAD_NUMBER; return; }
    ++p->segments;
    if (from.x == to.x && from.y == to.y) return;
    if (rx == 0 || ry == 0) { path_edge(p,to,1); return; }
    const double pi = 3.14159265358979323846;
    double turn = arc->angle * pi / 180, c = cos(turn), n = sin(turn);
    double hx = ((double)from.x-to.x)/2, hy = ((double)from.y-to.y)/2;
    double x = (c*hx+n*hy)/rx, y = (c*hy-n*hx)/ry, length = x*x+y*y;
    // Radii that cannot span the distance grow uniformly to a half circle.
    if (length > 1) { double grow = sqrt(length); rx *= grow; ry *= grow; x /= grow; y /= grow; length = 1; }
    double side = sqrt((1-length)/length);
    if (arc->large == arc->clockwise) side = -side;
    double cx = side*y, cy = -side*x;
    double ux = x-cx, uy = y-cy, vx = -x-cx, vy = -y-cy;
    double dot = ux*vx+uy*vy;
    double sweep = acos(dot > 1 ? 1 : dot < -1 ? -1 : dot);
    if (arc->large) sweep = 2*pi-sweep;
    unsigned parts = 1 + (unsigned)(sweep/(pi/2+1e-6));
    double step = (arc->clockwise ? sweep : -sweep)/parts;
    double k = 4./3*(1-cos(step/2))/sin(step/2), cs = cos(step), sn = sin(step);
    double mx = ((double)from.x+to.x)/2, my = ((double)from.y+to.y)/2;
#define ARC_POINT(px, py) (Point){(float)(mx+c*rx*(cx+(px))-n*ry*(cy+(py))), (float)(my+n*rx*(cx+(px))+c*ry*(cy+(py)))}
    for (unsigned i = 0; i < parts && !p->error; ++i) {
        double wx = ux*cs-uy*sn, wy = ux*sn+uy*cs;
        Point last = i+1 == parts ? to : ARC_POINT(wx,wy);
        path_curve(p,p->current,ARC_POINT(ux-k*uy,uy+k*ux),ARC_POINT(wx+k*wy,wy-k*wx),last,0);
        ux = wx;
        uy = wy;
    }
#undef ARC_POINT
}
static Hr path_status(const Path *p) { return p->closed ? p->error : WRONG_STATE; }
static Hr path_segments(Path *p, unsigned *out) {
    if (!out) return POINTER;
    *out = p->segments;
    return path_status(p);
}
static Hr path_figures(Path *p, unsigned *out) {
    if (!out) return POINTER;
    *out = p->figures;
    return path_status(p);
}
static Hr path_bounds(Path *p, const Matrix *matrix, Box *out) {
    if (!out) return POINTER;
    if (path_status(p)) return path_status(p);
    Box b = {0};
    for (unsigned i = 0; i < p->count; ++i) {
        for (unsigned j = 0; j < 2; ++j) {
            Point q = j ? p->edges[i].b : p->edges[i].a;
            if (matrix) q = transform(*matrix,q.x,q.y);
            if (!path_finite(q)) return BAD_NUMBER;
            if (!i && !j) b = (Box){q.x,q.y,q.x,q.y};
            b.l = lower(b.l,q.x); b.r = upper(b.r,q.x);
            b.t = lower(b.t,q.y); b.b = upper(b.b,q.y);
        }
    }
    *out = b;
    return 0;
}
static Matrix path_matrix(const Matrix *m) { return m ? *m : identity; }
static Hr path_hit(Path *p, Point *at, const Matrix *matrix, int *out) {
    if (!out) return POINTER;
    *out = 0;
    if (path_status(p)) return path_status(p);
    Matrix m = path_matrix(matrix);
    float det = m.a*m.d-m.b*m.c, x = at->x-m.x, y = at->y-m.y;
    if (!__builtin_isfinite(det+x+y)) return BAD_NUMBER;
    if (!det) return UNSUPPORTED;
    *at = (Point){(m.d*x-m.c*y)/det,(m.a*y-m.b*x)/det};
    return 0;
}
static Hr path_fill_contains(Path *p, Point at, const Matrix *matrix, float tolerance, int *out) {
    (void)tolerance;
    Hr hr = path_hit(p,&at,matrix,out);
    if (hr) return hr;
    int winding = 0;
    for (unsigned i = 0; i < p->count; ++i) {
        PathEdge e = p->edges[i];
        if (!e.fill || (e.a.y > at.y) == (e.b.y > at.y)) continue;
        if (e.a.x+((double)at.y-e.a.y)*((double)e.b.x-e.a.x)/((double)e.b.y-e.a.y) <= at.x)
            winding += e.a.y < e.b.y ? 1 : -1;
    }
    *out = p->winding ? winding != 0 : winding & 1;
    return 0;
}
static double path_edge_length(PathEdge e, Matrix m, Point *a, Point *b) {
    *a = transform(m,e.a.x,e.a.y);
    *b = transform(m,e.b.x,e.b.y);
    double x = (double)b->x-a->x, y = (double)b->y-a->y;
    return sqrt(x*x+y*y);
}
static Hr path_length(Path *p, const Matrix *matrix, float tolerance, float *out) {
    (void)tolerance;
    if (!out) return POINTER;
    *out = 0;
    if (path_status(p)) return path_status(p);
    double total = 0;
    Point a, b;
    for (unsigned i = 0; i < p->count; ++i)
        if (!(p->edges[i].mark & EDGE_IMPLIED))
            total += path_edge_length(p->edges[i],path_matrix(matrix),&a,&b);
    *out = (float)total;
    return 0;
}
// Positions outside of the outline clamp to its first or last point.
static Hr path_point_at(Path *p, float distance, const Matrix *matrix, float tolerance, Point *point, Point *tangent) {
    (void)tolerance;
    if (path_status(p)) return path_status(p);
    if (!__builtin_isfinite(distance)) return BAD_NUMBER;
    double left = distance > 0 ? distance : 0;
    Point at = {0}, along = {0};
    for (unsigned i = 0; i < p->count; ++i) {
        Point a, b;
        double length = p->edges[i].mark & EDGE_IMPLIED ? 0 : path_edge_length(p->edges[i],path_matrix(matrix),&a,&b);
        if (!length) continue;
        double part = left < length ? left/length : 1;
        along = (Point){(float)((b.x-a.x)/length),(float)((b.y-a.y)/length)};
        at = (Point){(float)(a.x+(b.x-a.x)*part),(float)(a.y+(b.y-a.y)*part)};
        if (left <= length) break;
        left -= length;
    }
    if (point) *point = at;
    if (tangent) *tangent = along;
    return 0;
}
// Report the flattened outline. Only lines are used, which both
// simplification options permit. The caller closes its own sink.
#define SIMPLE(s, slot, ...) ((void (*)(Object *, __VA_ARGS__))(s)->methods[slot])
static Hr path_simplify(Path *p, unsigned option, const Matrix *matrix, float tolerance, Object *sink) {
    (void)tolerance;
    if (!sink || option > 1) return BAD_ARG;
    if (path_status(p)) return path_status(p);
    Matrix m = path_matrix(matrix);
    SIMPLE(sink,3,unsigned)(sink,p->winding);
    unsigned flags = 0;
    for (unsigned i = 0; i < p->count; ++i) {
        PathEdge e = p->edges[i];
        if (e.mark & EDGE_FIRST) SIMPLE(sink,5,Point,unsigned)(sink,transform(m,e.a.x,e.a.y),!e.fill);
        if (!(e.mark & (EDGE_CLOSED | EDGE_IMPLIED))) {
            if (flags != !e.stroke) SIMPLE(sink,4,unsigned)(sink,flags = !e.stroke);
            Point end = transform(m,e.b.x,e.b.y);
            SIMPLE(sink,6,const Point *,unsigned)(sink,&end,1);
        }
        if (i+1 == p->count || (p->edges[i+1].mark & EDGE_FIRST))
            SIMPLE(sink,8,unsigned)(sink,!!(e.mark & EDGE_CLOSED));
    }
    return 0;
}
#undef SIMPLE
static Hr path_stream(Path *p, Object *sink) { return path_simplify(p,0,NULL,0,sink); }
#include "d2d_stroke.h"
#include "d2d_geometry.h"
static const void *const path_sink_methods[] = {
    path_query, retain, path_release, path_mode, path_flags, path_begin, path_lines,
    path_cubics, path_end, path_close, path_line, path_cubic, path_quad, path_quads, path_arc
};
static int path_valid(Target *t, Path *p, Brush *b) {
    if (!ready(t)) return 0;
    if (!path_is(p)) { fail(t,BAD_ARG); return 0; }
    if (p->base.owner != t->base.owner || !valid_brush(t,b)) { fail(t,WRONG_DOMAIN); return 0; }
    if (path_status(p)) { fail(t,path_status(p)); return 0; }
    return 1;
}
// Target pixels of path coordinates.
static Matrix device_matrix(Target *t) {
    Matrix m = t->matrix;
    Point dpi = drawing_dpi(t);
    float x = dpi.x/96, y = dpi.y/96;
    return (Matrix){m.a*x,m.b*y,m.c*x,m.d*y,m.x*x,m.y*y};
}
// Each edge contributes a signed crossing at its first covered sample on
// the scanline. A prefix sum resolves both winding and even-odd fill rules.
static void fill_edges(Target *t, const Path *p, Matrix m, Brush *brush, Brush *opacity) {
    typedef struct { Point a, b; } Edge;
    if (!p->count) return;
    Edge *edges = HeapAlloc(GetProcessHeap(),0,p->count*sizeof *edges);
    if (!edges) { fail(t,NO_MEMORY); return; }
    unsigned n = 0;
    Box box = {0};
    float finite = 0;
    for (unsigned i = 0; i < p->count; ++i) {
        PathEdge e = p->edges[i];
        Edge q = {transform(m,e.a.x,e.a.y),transform(m,e.b.x,e.b.y)};
        finite += (q.a.x+q.a.y+q.b.x+q.b.y)*0;
        if (!i) box = (Box){q.a.x,q.a.y,q.a.x,q.a.y};
        box = (Box){lower(box.l,lower(q.a.x,q.b.x)),lower(box.t,lower(q.a.y,q.b.y)),
                    upper(box.r,upper(q.a.x,q.b.x)),upper(box.b,upper(q.a.y,q.b.y))};
        if (e.fill && q.a.y != q.b.y) edges[n++] = q;
    }
    Rect clip = t->clip[t->depth];
    box = (Box){upper(box.l,clip.l),upper(box.t,clip.t),lower(box.r,clip.r),lower(box.b,clip.b)};
    if (finite != 0) fail(t,BAD_NUMBER);
    if (finite != 0 || !(box.r > box.l && box.b > box.t)) { HeapFree(GetProcessHeap(),0,edges); return; }
    Rect r = {(int)box.l,(int)box.t,(int)box.r + (box.r > (int)box.r),(int)box.b + (box.b > (int)box.b)};
    unsigned width = r.r - r.l, steps = t->aa ? 1 : 2, all = steps*steps;
    unsigned span = width * steps;
    int *cross = HeapAlloc(GetProcessHeap(),0,(span+width)*sizeof(int));
    Paint paint = {0}, veil = {0};
    if (!cross) fail(t,NO_MEMORY);
    if (!cross || !paint_begin(t,brush,&paint) || (opacity && !paint_begin(t,opacity,&veil))) goto done;
    int *coverage = cross + span;
    Pixel colors[5];
    for (unsigned i = 1; i <= all && !paint.image; ++i)
        colors[i] = pack(brush->color,brush->props.opacity*i/all,0);
    for (int y = r.t; y < r.b; ++y) {
        for (unsigned x = 0; x < width; ++x) coverage[x] = 0;
        for (unsigned j = 0; j < steps; ++j) {
            for (unsigned x = 0; x < span; ++x) cross[x] = 0;
            float sample = y + (j+.5f)/steps;
            for (unsigned i = 0; i < n; ++i) {
                Point a = edges[i].a, b = edges[i].b;
                if ((a.y > sample) == (b.y > sample)) continue;
                double x = a.x + ((double)sample-a.y)*((double)b.x-a.x)/((double)b.y-a.y);
                double first = (x-r.l)*steps-.5;
                if (!(first < span)) continue;
                unsigned k = first > 0 ? (unsigned)first : 0;
                if (k < first) ++k;
                if (k < span) cross[k] += a.y < b.y ? 1 : -1;
            }
            int winding = 0;
            for (unsigned x = 0; x < span; ++x) {
                winding += cross[x];
                if (p->winding ? winding != 0 : (winding & 1)) ++coverage[x/steps];
            }
        }
        Pixel *row = t->pixels + y*t->pitch + r.l;
        for (unsigned x = 0; x < width; ++x)
            if (coverage[x]) {
                float px = r.l + x + .5f, py = y + .5f, part = (float)coverage[x]/all;
                if (opacity) part *= (paint_at(&veil,px,py,1) >> 24) / 255.f;
                row[x] = mix(t,paint.image || opacity ? paint_at(&paint,px,py,part) : colors[coverage[x]],
                             row[x],(unsigned)(part*255+.5f));
            }
    }
done:
    paint_end(t,&veil);
    paint_end(t,&paint);
    if (cross) HeapFree(GetProcessHeap(),0,cross);
    HeapFree(GetProcessHeap(),0,edges);
}
static void fill_geometry(Target *t, Path *p, Brush *brush, Brush *opacity) {
    LOCK(t->base.owner);
    if (!path_valid(t,p,brush)) return;
    // Direct2D takes an opacity brush only together with a bitmap brush.
    if (opacity && (!valid_brush(t,opacity) || !bitmap_brush(brush))) {
        fail(t,valid_brush(t,opacity) ? 0x88990023 : WRONG_DOMAIN); // D2DERR_INCOMPATIBLE_BRUSH_TYPES
        return;
    }
    fill_edges(t,p,device_matrix(t),brush,opacity);
}
static void draw_geometry(Target *t, Path *p, Brush *b, float width, StrokeStyle *style) {
    LOCK(t->base.owner);
    if (!path_valid(t,p,b)) return;
    Hr hr = stroke_check(t->base.owner,style);
    if (hr) { fail(t,hr); return; }
    // A fixed pen ignores the world transform, a hairline also the DPI.
    unsigned kind = style ? style->desc.transform : STROKE_NORMAL;
    Matrix device = device_matrix(t);
    if (kind == STROKE_FIXED) width *= drawing_dpi(t).x/96;
    if (kind == STROKE_HAIRLINE) width = 1;
    Path wide;
    hr = stroke_outline(p,width,style,kind ? &device : &identity,kind ? 1 : matrix_scale(device),&wide);
    if (hr) fail(t,hr);
    else fill_edges(t,&wide,kind ? identity : device,b,NULL);
    stroke_free(&wide);
}
// The simple pixel tests of raster() cover solid pens with plain corners.
static int stroke_plain(const StrokeStyle *s, enum Shape kind) {
    const StrokeDesc *d = &s->desc.base;
    if (d->dash || s->desc.transform) return 0;
    if (kind == LINE) return d->start == CAP_FLAT && d->end == CAP_FLAT;
    return kind != RECTANGLE || ((d->join == JOIN_MITER || d->join == JOIN_MITER_OR_BEVEL) && d->miter > 1.4143f);
}
static void draw_styled(Target *t, Rounded shape, Brush *b, float width, StrokeStyle *style, enum Shape kind) {
    Path *p = NULL;
    Hr hr;
    if (kind == LINE) {
        hr = path_create(t->base.owner,&p);
        if (!hr) {
            PathSink sink = {.path = p};
            path_begin(&sink,(Point){shape.box.l,shape.box.t},1);
            path_line(&sink,(Point){shape.box.r,shape.box.b});
            path_end(&sink,0);
            path_close(&sink);
        }
    } else hr = shape_rounded(t->base.owner,&shape,(void **)&p);
    if (hr) { fail(t,hr); return; }
    draw_geometry(t,p,b,width,style);
    path_release(&p->base);
}

// A closed WXE path already holds immutable flattened edges. Reuse those
// edges for realizations, preserving the original device resource domain.
typedef struct {
    Object base;
    Device *device;
    Path *path;
    StrokeStyle *style;
    float width;
    int stroke;
} Realization;
static Hr realization_query(Object *o, const Guid *iid, void **out) {
    static const Guid id = {0xa16907d7,0xbc02,0x4801,{0x99,0xe8,0x8c,0xf7,0xf4,0x85,0xf7,0x74}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid,&id) && !same(iid,&resource) && !same(iid,&unknown)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned realization_release(Realization *r) {
    unsigned refs = __atomic_sub_fetch(&r->base.refs,1,__ATOMIC_ACQ_REL);
    if (!refs) {
        release(&r->device->base);
        path_release(&r->path->base);
        if (r->style) release(&r->style->base);
        release(&r->base.owner->base);
        HeapFree(GetProcessHeap(),0,r);
    }
    return refs;
}
static const void *const realization_methods[] = {
    realization_query, retain, realization_release, get_factory
};
static Hr realize_path(Target *t, Path *path, float tolerance, int stroke,
                       float width, StrokeStyle *style, Realization **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!path_is(path) || !__builtin_isfinite(tolerance) ||
        tolerance <= 0 || !__builtin_isfinite(width) || width < 0) return BAD_ARG;
    if (stroke_check(t->base.owner,style)) return stroke_check(t->base.owner,style);
    if (path->base.owner != t->base.owner) return WRONG_DOMAIN;
    LOCK(t->base.owner);
    if (path_status(path)) return path_status(path);
    Realization *r = create(t->base.owner,realization_methods,sizeof *r);
    if (!r) return NO_MEMORY;
    r->path = path;
    r->device = t->device;
    r->stroke = stroke;
    r->style = style;
    if (style) retain(&style->base);
    r->width = width;
    retain(&path->base);
    retain(&r->device->base);
    *out = r;
    return 0;
}
static Hr realize_fill(Target *t, Path *path, float tolerance, Realization **out) {
    return realize_path(t,path,tolerance,0,0,NULL,out);
}
static Hr realize_stroke(Target *t, Path *path, float tolerance, float width,
                         StrokeStyle *style, Realization **out) {
    return realize_path(t,path,tolerance,1,width,style,out);
}
static void draw_realization(Target *t, Realization *r, Brush *brush) {
    LOCK(t->base.owner);
    if (!r || r->base.methods != realization_methods) { fail(t,BAD_ARG); return; }
    if (!shared_device(t->device,r->device)) { fail(t,WRONG_DOMAIN); return; }
    if (r->stroke) draw_geometry(t,r->path,brush,r->width,r->style);
    else fill_geometry(t,r->path,brush,NULL);
}
