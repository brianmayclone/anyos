// SPDX-License-Identifier: MIT
// A tessellation sink keeps its mesh alive until the last sink release.
// Closed meshes are immutable and can be drawn repeatedly.
#pragma once
typedef struct { Point a, b, c; } Triangle;
typedef struct {
    Object base;
    Target *target;
    Triangle *data;
    unsigned count, capacity;
    int opened, closed;
    Hr error;
} Mesh;
typedef struct { Object base; Mesh *mesh; } MeshSink;
static const void *const mesh_methods[5], *const sink_methods[5];
static Hr mesh_query(Object *o, const Guid *iid, void **out) {
    static const Guid mesh_id = RESOURCE_ID(0x2cd906c2), sink_id = RESOURCE_ID(0x2cd906c1);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    int mesh = o->methods == mesh_methods;
    if (!same(iid,&unknown) && !same(iid,mesh ? &mesh_id : &sink_id) &&
        !(mesh && same(iid,&resource))) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned mesh_release(Object *o) {
    unsigned refs = __atomic_sub_fetch(&o->refs,1,__ATOMIC_ACQ_REL);
    if (refs) return refs;
    if (o->methods == mesh_methods) {
        Mesh *mesh = (Mesh *)o;
        if (mesh->data) HeapFree(GetProcessHeap(),0,mesh->data);
        release(&mesh->target->base);
    } else {
        mesh_release(&((MeshSink *)o)->mesh->base);
    }
    release(&o->owner->base);
    HeapFree(GetProcessHeap(),0,o);
    return 0;
}
static Hr mesh_create(Target *t, Mesh **out) {
    GFX_COUNT(GS_MESH);
    if (!out) return POINTER;
    Mesh *mesh = create(t->base.owner,mesh_methods,sizeof *mesh);
    *out = mesh;
    if (!mesh) return NO_MEMORY;
    mesh->target = t;
    retain(&t->base);
    return 0;
}
static Hr mesh_open(Mesh *mesh, MeshSink **out) {
    if (!out) return POINTER;
    *out = NULL;
    LOCK(mesh->base.owner);
    if (mesh->opened) return WRONG_STATE;
    MeshSink *sink = create(mesh->base.owner,sink_methods,sizeof *sink);
    if (!sink) return NO_MEMORY;
    sink->mesh = mesh;
    retain(&mesh->base);
    mesh->opened = 1;
    *out = sink;
    return 0;
}
static void mesh_add(MeshSink *sink, const Triangle *data, unsigned count) {
    LOCK(sink->base.owner);
    Mesh *m = sink->mesh;
    if (m->closed || m->error || !count) return;
    if (!data) { m->error = BAD_ARG; return; }
    if (count > (1u << 20) - m->count) { m->error = NO_MEMORY; return; }
    if (m->count + count > m->capacity) {
        unsigned capacity = m->capacity ? m->capacity : 16;
        while (capacity < m->count + count) capacity *= 2;
        Triangle *next = HeapAlloc(GetProcessHeap(),0,capacity * sizeof *next);
        if (!next) { m->error = NO_MEMORY; return; }
        if (m->data) {
            __builtin_memcpy(next,m->data,m->count * sizeof *next);
            HeapFree(GetProcessHeap(),0,m->data);
        }
        m->capacity = capacity;
        m->data = next;
    }
    __builtin_memcpy(m->data + m->count,data,count * sizeof *data);
    m->count += count;
}
static Hr mesh_close(MeshSink *sink) {
    LOCK(sink->base.owner);
    Mesh *mesh = sink->mesh;
    if (mesh->closed) return WRONG_STATE;
    mesh->closed = 1;
    return mesh->error;
}
static const void *const mesh_methods[] = {mesh_query, retain, mesh_release, get_factory, mesh_open};
static const void *const sink_methods[] = {mesh_query, retain, mesh_release, mesh_add, mesh_close};

// Use a consistent top-left edge rule so a shared diagonal is blended once.
static double mesh_cross(Point a, Point b, Point p) {
    return ((double)b.x-a.x)*((double)p.y-a.y) - ((double)b.y-a.y)*((double)p.x-a.x);
}
static int mesh_inside(Point a, Point b, Point p) {
    double d = mesh_cross(a,b,p);
    return d > 0 || (!d && (a.y > b.y || (a.y == b.y && a.x < b.x)));
}
static Point mesh_point(Matrix m, Point dpi, Point p) {
    Point q = transform(m,p.x,p.y);
    return (Point){q.x * (dpi.x / 96), q.y * (dpi.y / 96)};
}
static void fill_mesh(Target *t, Mesh *mesh, Brush *brush) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (!mesh || mesh->base.methods != mesh_methods) { fail(t,BAD_ARG); return; }
    if (!valid_brush(t,brush) || (t != mesh->target && !shared_device(t->device,mesh->target->device))) {
        fail(t,WRONG_DOMAIN);
        return;
    }
    if (!mesh->closed || !t->aa) { fail(t,WRONG_STATE); return; }
    if (mesh->error) { fail(t,mesh->error); return; }
    GFX_COUNT(GS_MESH_FILL);
    Paint paint;
    if (!paint_begin(t,brush,&paint)) return;
    Pixel color = pack(brush->color,brush->props.opacity,0);
    Point dpi = drawing_dpi(t);
    for (unsigned i = 0; i < mesh->count; ++i) {
        Triangle p = mesh->data[i];
        Point a = mesh_point(t->matrix,dpi,p.a);
        Point b = mesh_point(t->matrix,dpi,p.b);
        Point c = mesh_point(t->matrix,dpi,p.c);
        double area = mesh_cross(a,b,c);
        if (!__builtin_isfinite(area)) { fail(t,BAD_NUMBER); break; }
        if (!area) continue;
        if (area < 0) { Point swap = b; b = c; c = swap; }
        Box box = {lower(p.a.x,lower(p.b.x,p.c.x)),lower(p.a.y,lower(p.b.y,p.c.y)),
                   upper(p.a.x,upper(p.b.x,p.c.x)),upper(p.a.y,upper(p.b.y,p.c.y))};
        Rect r = bounds(t,box);
        if (t->error) break;
        for (int y = r.t; y < r.b; ++y) {
            Pixel *row = t->pixels + y * t->pitch;
            for (int x = r.l; x < r.r; ++x) {
                Point q = {x + .5f,y + .5f};
                if (mesh_inside(a,b,q) && mesh_inside(b,c,q) && mesh_inside(c,a,q))
                    row[x] = over(paint.image ? paint_at(&paint,q.x,q.y,1) : color,row[x],
                                  t->format.alpha == IGNORE_ALPHA);
            }
        }
    }
    paint_end(t,&paint);
}
