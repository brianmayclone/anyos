// SPDX-License-Identifier: MIT
// Direct2D bitmap brushes, and the paint that every shape, path, mesh and
// text run samples. A solid color and a bitmap share the one interface.
#pragma once
enum { EXTEND_CLAMP, EXTEND_WRAP, EXTEND_MIRROR };
typedef struct { unsigned x, y, mode; } BitmapBrushProperties;

static int bitmap_brush(const Brush *b) { return b->base.methods == bitmap_brush_methods; }
static int brush_image(const Brush *b, const Target *image) {
    return !image || (image->base.methods == bitmap_methods &&
                      (image->device == b->target->device || shared_device(image->device, b->target->device)));
}
static Hr create_bitmap_brush(Target *t, Target *image, const BitmapBrushProperties *sampling,
                              const BrushProperties *p, Brush **out) {
    GFX_COUNT(GS_BRUSH_BITMAP);
    if (!out) return POINTER;
    *out = NULL;
    // Only a device context accepts the interpolation modes above linear.
    unsigned modes = t->base.methods == context_methods ? 5 : 1;
    if (sampling && (sampling->x > EXTEND_MIRROR || sampling->y > EXTEND_MIRROR || sampling->mode > modes))
        return BAD_ARG;
    LOCK(t->base.owner);
    Brush *b = create(t->base.owner, bitmap_brush_methods, sizeof *b);
    if (!b) return NO_MEMORY;
    retain(&t->base);
    b->target = t;
    b->props = p ? *p : (BrushProperties){1, identity};
    b->props.opacity = unit(b->props.opacity);
    if (sampling) {
        b->extend[0] = sampling->x;
        b->extend[1] = sampling->y;
        b->mode = sampling->mode;
    }
    if (!brush_image(b, image)) { release(&b->base); return WRONG_DOMAIN; }
    if (image) retain(&image->base);
    b->image = image;
    *out = b;
    return 0;
}
static void set_extend_x(Brush *b, unsigned mode) { LOCK(b->base.owner); if (mode <= EXTEND_MIRROR) b->extend[0] = mode; }
static void set_extend_y(Brush *b, unsigned mode) { LOCK(b->base.owner); if (mode <= EXTEND_MIRROR) b->extend[1] = mode; }
static unsigned get_extend_x(Brush *b) { LOCK(b->base.owner); return b->extend[0]; }
static unsigned get_extend_y(Brush *b) { LOCK(b->base.owner); return b->extend[1]; }
static void set_filter(Brush *b, unsigned mode) { LOCK(b->base.owner); if (mode <= 1) b->mode = mode; }
static void set_filter1(Brush *b, unsigned mode) { LOCK(b->base.owner); if (mode <= 5) b->mode = mode; }
// The older interface knows two modes, everything above nearest is linear there.
static unsigned get_filter(Brush *b) { LOCK(b->base.owner); return b->mode != 0; }
static unsigned get_filter1(Brush *b) { LOCK(b->base.owner); return b->mode; }
static void set_brush_bitmap(Brush *b, Target *image) {
    Target *old;
    {
        LOCK(b->base.owner);
        if (!brush_image(b, image)) return;
        if (image) retain(&image->base);
        old = b->image;
        b->image = image;
    }
    if (old) release(&old->base);
}
static void get_brush_bitmap(Brush *b, Target **out) {
    if (!out) return;
    LOCK(b->base.owner);
    if (b->image) retain(&b->image->base);
    *out = b->image;
}
static const void *const bitmap_brush_methods[] = {
    query, retain, release, get_factory, set_opacity, set_brush_matrix, get_opacity, get_brush_matrix,
    set_extend_x, set_extend_y, set_filter, set_brush_bitmap,
    get_extend_x, get_extend_y, get_filter, get_brush_bitmap,
    set_filter1, get_filter1 // ID2D1BitmapBrush1
};

typedef struct {
    Brush *brush;
    Target *image; // mapped until paint_end
    MappedRect map;
    Matrix local;  // target pixel to bitmap pixel
} Paint;

// Returns 0 when nothing is to be drawn. A failure is recorded in the target.
static int paint_begin(Target *t, Brush *b, Paint *p) {
    *p = (Paint){.brush = b};
    if (!bitmap_brush(b)) return 1;
    Target *image = b->image;
    if (!image || b->props.opacity <= 0) return 0;
    if (image->options & 2) { fail(t, 0x88990021); return 0; } // D2DERR_BITMAP_CANNOT_DRAW
    if (image->surface ? image->surface == t->surface : image->wic == t->wic) {
        fail(t, 0x88990025); // D2DERR_BITMAP_BOUND_AS_TARGET
        return 0;
    }
    if (!image->surface) { fail(t, UNSUPPORTED); return 0; }
    // Row vectors: brush space, then the target transform.
    Matrix a = b->props.transform, m = t->matrix;
    Matrix w = {a.a*m.a + a.b*m.c, a.a*m.b + a.b*m.d, a.c*m.a + a.d*m.c, a.c*m.b + a.d*m.d,
                a.x*m.a + a.y*m.c + m.x, a.x*m.b + a.y*m.d + m.y};
    float det = w.a*w.d - w.b*w.c;
    if (!det || !__builtin_isfinite(det)) return 0;
    Point dpi = drawing_dpi(t);
    float ix = image->dpi.x / 96 / det, iy = image->dpi.y / 96 / det, sx = 96 / dpi.x, sy = 96 / dpi.y;
    p->local = (Matrix){w.d*sx*ix, -w.b*sx*iy, -w.c*sy*ix, w.a*sy*iy,
                        (w.c*w.y - w.d*w.x)*ix, (w.b*w.x - w.a*w.y)*iy};
    Hr hr = image->d3d_backend ? wxe_d3d_read(image->surface, &p->map) :
        SURFACE_FN(image->surface, 9, MappedRect *, unsigned)(image->surface, &p->map, MAP_READ);
    if (hr) { fail(t, hr); return 0; }
    if (!p->map.bits || ((uintptr_t)p->map.bits & 3) || p->map.pitch < (int)image->size.w * 4 ||
        (p->map.pitch & 3) || (uint64_t)p->map.pitch * image->size.h > INT32_MAX) {
        end_mapping(image);
        fail(t, BAD_FORMAT);
        return 0;
    }
    p->image = image;
    return 1;
}
static void paint_end(Target *t, Paint *p) {
    if (!p->image) return;
    Hr hr = end_mapping(p->image);
    p->image = NULL;
    if (hr) fail(t, hr);
}

static Pixel bitmap_lerp(Pixel a, Pixel b, unsigned weight) {
    if (!weight || a == b) return a;
    Pixel result = 0;
    for (unsigned shift = 0; shift < 32; shift += 8) {
        unsigned u = a >> shift & 255, v = b >> shift & 255;
        result |= ((u * (256 - weight) + v * weight + 128) >> 8) << shift;
    }
    return result;
}
static int whole(float x) {
    x = lower(upper(x, -1e9f), 1e9f);
    int i = (int)x;
    return i - (x < i);
}
static unsigned extend(int i, unsigned size, unsigned mode) {
    int n = (int)size;
    if (mode == EXTEND_CLAMP) return i < 0 ? 0 : i >= n ? size - 1 : (unsigned)i;
    int period = mode == EXTEND_MIRROR ? 2*n : n, k = i % period;
    if (k < 0) k += period;
    return (unsigned)(k < n ? k : period - 1 - k);
}
static Pixel paint_texel(const Paint *p, int x, int y) {
    const Pixel *row = (const Pixel *)((const uint8_t *)p->map.bits +
        (size_t)extend(y, p->image->size.h, p->brush->extend[1]) * p->map.pitch);
    return row[extend(x, p->image->size.w, p->brush->extend[0])];
}
// The premultiplied color at a position in target pixels.
static Pixel paint_at(const Paint *p, float x, float y, float coverage) {
    const Brush *b = p->brush;
    float opacity = b->props.opacity * coverage;
    if (!p->image) return pack(b->color, opacity, 0);
    Point q = transform(p->local, x, y);
    Pixel c;
    if (!b->mode) c = paint_texel(p, whole(q.x), whole(q.y));
    else {
        q.x -= .5f;
        q.y -= .5f;
        int i = whole(q.x), j = whole(q.y);
        unsigned wx = (unsigned)(unit(q.x - i) * 256), wy = (unsigned)(unit(q.y - j) * 256);
        c = bitmap_lerp(bitmap_lerp(paint_texel(p, i, j), paint_texel(p, i + 1, j), wx),
                        bitmap_lerp(paint_texel(p, i, j + 1), paint_texel(p, i + 1, j + 1), wx), wy);
    }
    if (p->image->format.alpha == IGNORE_ALPHA) c |= 0xff000000;
    unsigned weight = (unsigned)(unit(opacity) * 256 + .5f);
    return weight == 256 ? c : bitmap_lerp(0, c, weight);
}
