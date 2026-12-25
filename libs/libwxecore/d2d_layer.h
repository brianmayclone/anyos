// SPDX-License-Identifier: MIT
// ID2D1Layer. Drawing between PushLayer and PopLayer goes to pixels of its
// own, which are then composited through the mask and the opacity.
#pragma once
typedef struct { Object base; Point size; int active; } LayerObject;
typedef struct {
    Box content;
    Path *mask;
    unsigned aa;
    Matrix matrix;
    float opacity;
    Brush *brush;
    unsigned options;
} LayerDesc;
_Static_assert(sizeof(LayerDesc) == 72 && offsetof(LayerDesc, brush) == 56, "D2D1_LAYER_PARAMETERS ABI");
struct Layer {
    Layer *below;
    LayerObject *object;
    Pixel *target;       // pixels, pitch and alpha mode to return to
    int pitch;
    unsigned alpha, depth;
    Rect area;
    Pixel *mask;         // coverage in the alpha channel, or NULL
    float opacity;
    int solid;
    Pixel pixels[];
};
static const void *const layer_methods[5];

static Hr layer_query(Object *o, const Guid *iid, void **out) {
    static const Guid id = RESOURCE_ID(0x2cd9069b);
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &resource) && !same(iid, &id)) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static Hr layer_create(Target *t, const Point *size, LayerObject **out) {
    GFX_COUNT(GS_LAYER);
    if (!out) return POINTER;
    *out = create(t->base.owner, layer_methods, sizeof **out);
    if (!*out) return NO_MEMORY;
    // The pixels belong to each PushLayer, so the size is only a hint.
    if (size) (*out)->size = *size;
    return 0;
}
static Point *layer_size(LayerObject *o, Point *out) { *out = o->size; return out; }
static const void *const layer_methods[] = {layer_query, retain, release, get_factory, layer_size};

// Make rows and columns of an area addressable like those of the target.
static Pixel *area_origin(Pixel *pixels, Rect r) {
    return (Pixel *)((uintptr_t)pixels - ((size_t)r.t * (r.r - r.l) + r.l) * sizeof *pixels);
}
static void layer_leave(Target *t) {
    Layer *l = t->layers;
    t->layers = l->below;
    t->pixels = l->target;
    t->pitch = l->pitch;
    t->format.alpha = l->alpha;
    t->depth = l->depth;
}
static void layer_free(Layer *l) {
    if (l->object) {
        l->object->active = 0;
        release(&l->object->base);
    }
    if (l->mask) HeapFree(GetProcessHeap(), 0, l->mask);
    HeapFree(GetProcessHeap(), 0, l);
}
static void layers_drop(Target *t) {
    while (t->layers) {
        Layer *l = t->layers;
        layer_leave(t);
        layer_free(l);
    }
}
// Paint geometry and opacity brush into a mask. The arguments may be
// released by the application before the layer is composited.
static Hr layer_mask(Target *t, const LayerDesc *d, Rect r, Pixel **out) {
    size_t bytes = (size_t)(r.r - r.l) * (r.b - r.t) * sizeof(Pixel);
    Pixel *mask = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (!mask) return NO_MEMORY;
    Pixel *pixels = t->pixels;
    int pitch = t->pitch;
    unsigned aa = t->aa, blend = t->blend, alpha = t->format.alpha;
    t->pixels = area_origin(mask, r);
    t->pitch = r.r - r.l;
    t->blend = BLEND_OVER;
    t->format.alpha = PREMULTIPLIED;
    Brush white = {.base = {.methods = brush_methods}, .color = {1,1,1,1}, .props = {1, identity}};
    if (d->mask) {
        Matrix a = d->matrix, m = device_matrix(t);
        m = (Matrix){a.a*m.a + a.b*m.c, a.a*m.b + a.b*m.d, a.c*m.a + a.d*m.c, a.c*m.b + a.d*m.d,
                     a.x*m.a + a.y*m.c + m.x, a.x*m.b + a.y*m.d + m.y};
        t->aa = d->aa;
        fill_edges(t, d->mask, m, &white, d->brush);
    } else {
        Path all = {.opened = 1};
        shape_round(&all, (Box){r.l, r.t, r.r, r.b}, 0, 0);
        if (all.error) fail(t, all.error);
        else fill_edges(t, &all, identity, &white, d->brush);
        stroke_free(&all);
    }
    t->pixels = pixels;
    t->pitch = pitch;
    t->aa = aa;
    t->blend = blend;
    t->format.alpha = alpha;
    *out = mask;
    return 0;
}
static void push_layer(Target *t, const LayerDesc *d, LayerObject *object, int background, int solid) {
    if (!ready(t)) return;
    if (!d || d->aa > 1 || (d->mask && !path_is(d->mask)) || (object && object->base.methods != layer_methods) ||
        !__builtin_isfinite(d->opacity) || t->depth == MAX_CLIPS) { fail(t, BAD_ARG); return; }
    if ((d->mask && d->mask->base.owner != t->base.owner) || (object && object->base.owner != t->base.owner) ||
        (d->brush && !valid_brush(t, d->brush))) { fail(t, WRONG_DOMAIN); return; }
    if (d->mask && path_status(d->mask)) { fail(t, path_status(d->mask)); return; }
    if (object && object->active) { fail(t, 0x88990013); return; } // D2DERR_LAYER_ALREADY_IN_USE
    Rect r = clip_bounds(t, d->content);
    if (t->error) return;
    unsigned w = r.r - r.l;
    size_t count = (size_t)w * (r.b - r.t);
    Layer *l = HeapAlloc(GetProcessHeap(), 8, sizeof *l + count * sizeof(Pixel));
    if (!l) { fail(t, NO_MEMORY); return; }
    Hr hr = count && (d->mask || d->brush) ? layer_mask(t, d, r, &l->mask) : 0;
    if (hr || t->error) {
        if (hr) fail(t, hr);
        layer_free(l);
        return;
    }
    for (int y = r.t; background && y < r.b; ++y)
        __builtin_memcpy(l->pixels + (size_t)(y - r.t) * w, t->pixels + y*t->pitch + r.l, w * sizeof(Pixel));
    if (object) {
        retain(&object->base);
        object->active = 1;
        l->object = object;
    }
    l->below = t->layers;
    l->target = t->pixels;
    l->pitch = t->pitch;
    l->alpha = t->format.alpha;
    l->depth = t->depth;
    l->area = r;
    l->opacity = unit(d->opacity);
    l->solid = solid;
    t->layers = l;
    t->pixels = area_origin(l->pixels, r);
    t->pitch = (int)w;
    t->format.alpha = solid ? IGNORE_ALPHA : PREMULTIPLIED;
    t->clip[++t->depth] = r;
}
static void layer_push(Target *t, const LayerDesc *d, LayerObject *object) {
    LOCK(t->base.owner);
    // Text for a ClearType layer is drawn with grayscale coverage as elsewhere.
    if (d && d->options > 1) { fail(t, BAD_ARG); return; }
    push_layer(t, d, object, 0, 0);
}
static void layer_push1(Target *t, const LayerDesc *d, LayerObject *object) {
    LOCK(t->base.owner);
    if (d && d->options > 3) { fail(t, BAD_ARG); return; }
    push_layer(t, d, object, d && (d->options & 1), d && (d->options & 2));
}
static void layer_pop(Target *t) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    Layer *l = t->layers;
    if (!l || t->depth != l->depth + 1) { fail(t, UNBALANCED); return; }
    layer_leave(t);
    Rect r = l->area;
    unsigned w = r.r - r.l;
    int opaque = t->format.alpha == IGNORE_ALPHA;
    for (int y = r.t; y < r.b; ++y) {
        const Pixel *from = l->pixels + (size_t)(y - r.t) * w;
        const Pixel *mask = l->mask ? l->mask + (size_t)(y - r.t) * w : NULL;
        Pixel *row = t->pixels + y*t->pitch + r.l;
        for (unsigned x = 0; x < w; ++x) {
            Pixel p = l->solid ? from[x] | 0xff000000u : from[x];
            float part = l->opacity * (mask ? (mask[x] >> 24) / 255.f : 1);
            if (part < 1) p = bitmap_lerp(0, p, (unsigned)(part * 256 + .5f));
            if (p) row[x] = over(p, row[x], opaque);
        }
    }
    layer_free(l);
}
