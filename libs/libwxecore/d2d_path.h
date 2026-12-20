// SPDX-License-Identifier: MIT
// ID2D1PathGeometry and its single-use geometry sink. Store flattened edges
// in path coordinates. The drawing transform is applied when the path is used.
#pragma once
typedef struct { Point a, b; unsigned fill, stroke; } PathEdge;
typedef struct {
    Object base;
    PathEdge *edges;
    unsigned count, capacity, segments, figures;
    Point start, current;
    unsigned opened, closed, active, hollow, winding, flags;
    Hr error;
} Path;
typedef struct { Object base; Path *path; } PathSink;
typedef struct { Point a, b; } Quadratic;
typedef struct { Point a, b, c; } Cubic;
static const void *const path_methods[22], *const path_sink_methods[15];

static Hr path_query(Object *o, const Guid *iid, void **out) {
    static const Guid geometry = RESOURCE_ID(0x2cd906a1), path = RESOURCE_ID(0x2cd906a5);
    static const Guid path1 = {0x62baa2d2,0xab54,0x41b7,{0xb8,0x72,0x78,0x7e,1,6,0xa4,0x21}};
    static const Guid simple = RESOURCE_ID(0x2cd9069e), sink = RESOURCE_ID(0x2cd9069f);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    int ok = o->methods == path_methods
        ? same(iid,&resource) || same(iid,&geometry) || same(iid,&path) || same(iid,&path1)
        : same(iid,&simple) || same(iid,&sink);
    if (!ok && !same(iid,&unknown)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned path_release(Object *o) {
    unsigned refs = __atomic_sub_fetch(&o->refs,1,__ATOMIC_ACQ_REL);
    if (refs) return refs;
    if (o->methods == path_methods) {
        Path *p = (Path *)o;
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
    p->active = 1;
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
    p->edges[p->count++] = (PathEdge){p->current,end,!p->hollow,stroke && !(p->flags & 1)};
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
    if (closed || !p->hollow) path_edge(p,p->start,closed);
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
static void path_arc(PathSink *s, const void *arc) {
    (void)arc;
    if (path_ready(s->path)) s->path->error = UNSUPPORTED;
}
static Hr path_status(Path *p) { return p->closed ? p->error : WRONG_STATE; }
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
static const void *const path_methods[] = {
    path_query, retain, path_release, get_factory, path_bounds,
    no_effect, no_effect, no_effect, no_effect, no_effect, no_effect, no_effect,
    no_effect, no_effect, no_effect, no_effect, no_effect, path_open, no_effect,
    path_segments, path_figures, no_effect
};
static const void *const path_sink_methods[] = {
    path_query, retain, path_release, path_mode, path_flags, path_begin, path_lines,
    path_cubics, path_end, path_close, path_line, path_cubic, path_quad, path_quads, path_arc
};
static int path_valid(Target *t, Path *p, Brush *b) {
    if (!ready(t)) return 0;
    if (!p || p->base.methods != path_methods) { fail(t,BAD_ARG); return 0; }
    if (p->base.owner != t->base.owner || !valid_brush(t,b)) { fail(t,WRONG_DOMAIN); return 0; }
    if (path_status(p)) { fail(t,path_status(p)); return 0; }
    return 1;
}
static void draw_geometry(Target *t, Path *p, Brush *b, float width, void *style) {
    LOCK(t->base.owner);
    if (!path_valid(t,p,b)) return;
    for (unsigned i = 0; i < p->count && !t->error; ++i) {
        PathEdge edge = p->edges[i];
        if (edge.stroke) line(t,edge.a,edge.b,b,width,style);
    }
}
// Each edge contributes a signed crossing at its first covered sample on
// the scanline. A prefix sum resolves both winding and even-odd fill rules.
static void fill_geometry(Target *t, Path *p, Brush *brush, Brush *opacity) {
    LOCK(t->base.owner);
    if (!path_valid(t,p,brush)) return;
    if (opacity) { fail(t,UNSUPPORTED); return; }
    Box box;
    Hr hr = path_bounds(p,NULL,&box);
    if (hr) { fail(t,hr); return; }
    Rect r = bounds(t,box);
    if (r.r <= r.l || r.b <= r.t) return;
    unsigned width = r.r - r.l, steps = t->aa ? 1 : 2;
    unsigned span = width * steps;
    int *cross = HeapAlloc(GetProcessHeap(),0,(span+width)*sizeof(int));
    if (!cross) { fail(t,NO_MEMORY); return; }
    int *coverage = cross + span;
    Point dpi = drawing_dpi(t);
    Pixel colors[5];
    for (unsigned i = 1; i <= steps*steps; ++i)
        colors[i] = pack(brush->color,brush->props.opacity*i/(steps*steps),0);
    for (int y = r.t; y < r.b; ++y) {
        for (unsigned x = 0; x < width; ++x) coverage[x] = 0;
        for (unsigned j = 0; j < steps; ++j) {
            for (unsigned x = 0; x < span; ++x) cross[x] = 0;
            float sample = y + (j+.5f)/steps;
            for (unsigned i = 0; i < p->count; ++i) {
                PathEdge e = p->edges[i];
                if (!e.fill) continue;
                Point a = mesh_point(t->matrix,dpi,e.a), b = mesh_point(t->matrix,dpi,e.b);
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
            if (coverage[x]) row[x] = over(colors[coverage[x]],row[x],t->format.alpha == IGNORE_ALPHA);
    }
    HeapFree(GetProcessHeap(),0,cross);
}

// A closed WXE path already holds immutable flattened edges. Reuse those
// edges for realizations, preserving the original device resource domain.
typedef struct {
    Object base;
    Device *device;
    Path *path;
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
        release(&r->base.owner->base);
        HeapFree(GetProcessHeap(),0,r);
    }
    return refs;
}
static const void *const realization_methods[] = {
    realization_query, retain, realization_release, get_factory
};
static Hr realize_path(Target *t, Path *path, float tolerance, int stroke,
                       float width, void *style, Realization **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!path || path->base.methods != path_methods || !__builtin_isfinite(tolerance) ||
        tolerance <= 0 || !__builtin_isfinite(width) || width < 0) return BAD_ARG;
    if (style) return UNSUPPORTED;
    if (path->base.owner != t->base.owner) return WRONG_DOMAIN;
    LOCK(t->base.owner);
    if (path_status(path)) return path_status(path);
    Realization *r = create(t->base.owner,realization_methods,sizeof *r);
    if (!r) return NO_MEMORY;
    r->path = path;
    r->device = t->device;
    r->stroke = stroke;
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
                         void *style, Realization **out) {
    return realize_path(t,path,tolerance,1,width,style,out);
}
static void draw_realization(Target *t, Realization *r, Brush *brush) {
    LOCK(t->base.owner);
    if (!r || r->base.methods != realization_methods) { fail(t,BAD_ARG); return; }
    if (!shared_device(t->device,r->device)) { fail(t,WRONG_DOMAIN); return; }
    if (r->stroke) draw_geometry(t,r->path,brush,r->width,NULL);
    else fill_geometry(t,r->path,brush,NULL);
}
