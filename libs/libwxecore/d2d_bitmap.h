// SPDX-License-Identifier: MIT
// D2D images retain the originating DXGI surface. Map only for this draw,
// respecting the image's DPI, source rectangle and premultiplied BGRA.
#pragma once
typedef struct { Format format; Point dpi; } BitmapDesc;
Hr WxeCreateSoftwareSurface(const SurfaceDesc *, void **);

// Pixels are BGRA in memory. A bitmap that was created as RGBA reports that
// format, its data changes the order when it is copied.
static void swap_channels(Pixel *p, unsigned n) {
    for (; n; --n, ++p) *p = (*p & 0xff00ff00) | (*p >> 16 & 255) | (*p & 255) << 16;
}
// A bitmap created from memory owns a copy, independent of subsequent
// caller writes. Only the visible bytes are copied from each padded row.
static Hr bitmap_from_memory(Target *t, Size size, const uint8_t *data, unsigned pitch,
                             const BitmapDesc *desc, Target **out) {
    GFX_COUNT(GS_D2D_MEMORY);
    if (!out) return POINTER;
    *out = NULL;
    if (!desc || !size.w || !size.h || size.w > MAX_EDGE || size.h > MAX_EDGE ||
        (data && pitch < size.w * 4)) return BAD_ARG;
    if (!t->device) return UNSUPPORTED;
    Properties p = {.format = desc->format, .dpi = desc->dpi};
    if (!p.format.dxgi) p.format.dxgi = t->format.dxgi;
    if (!p.format.alpha) p.format.alpha = t->format.alpha;
    int swapped = p.format.dxgi == RGBA8;
    if (swapped) p.format.dxgi = BGRA8;
    Hr hr = check_properties(&p, 0, 0);
    if (hr) return hr;
    SurfaceDesc info = {size.w, size.h, BGRA8, 1, 0};
    void *raw = NULL;
    hr = WxeCreateSoftwareSurface(&info, &raw);
    if (hr) return hr;
    Surface *surface = raw;
    if (data) {
        MappedRect dst;
        hr = SURFACE_FN(surface, 9, MappedRect *, unsigned)(surface, &dst, MAP_WRITE);
        if (!hr) {
            for (unsigned y = 0; y < size.h; ++y) {
                void *row = (uint8_t *)dst.bits + (size_t)dst.pitch * y;
                __builtin_memcpy(row, data + (size_t)pitch * y, size.w * 4);
                if (swapped) swap_channels(row, size.w);
            }
            hr = SURFACE_FN(surface, 10)(surface);
        }
    }
    if (!hr) hr = surface_target(t->base.owner, surface, &p, 0, out);
    SURFACE_FN(surface, 2)(surface);
    if (hr) return hr;
    Target *image = *out;
    if (swapped) image->format.dxgi = RGBA8;
    image->base.methods = bitmap_methods;
    image->device = t->device;
    retain(&image->device->base);
    return 0;
}

// Copy a WIC source directly into a private mapped surface. Unlike a WIC
// render target this snapshot does not keep a lock or a source reference.
static Hr bitmap_from_wic(Target *t, WicObject *source, const BitmapDesc *props, Target **out) {
    if (!out) return POINTER;
    *out = NULL;
    GFX_COUNT(GS_D2D_WIC);
    if (!source) return BAD_ARG;
    Size size;
    Format format;
    Hr hr = wic_description(source, &size, &format);
    if (hr) return hr;
    BitmapDesc desc = props ? *props : (BitmapDesc){0};
    if ((desc.format.alpha && desc.format.alpha != format.alpha) ||
        (desc.format.dxgi && desc.format.dxgi != format.dxgi)) return BAD_FORMAT;
    desc.format = format;
    Target *image;
    hr = bitmap_from_memory(t, size, NULL, 0, &desc, &image);
    if (hr) return hr;
    MappedRect dst;
    Surface *surface = image->surface;
    hr = SURFACE_FN(surface, 9, MappedRect *, unsigned)(surface, &dst, MAP_WRITE);
    if (!hr) {
        hr = WIC_CALL(source, 7, const void *, unsigned, unsigned, void *)(
            source, NULL, dst.pitch, dst.pitch * size.h, dst.bits);
        for (unsigned y = 0; !hr && format.dxgi == RGBA8 && y < size.h; ++y)
            swap_channels((Pixel *)((uint8_t *)dst.bits + (size_t)dst.pitch * y), size.w);
        Hr unmap = SURFACE_FN(surface, 10)(surface);
        if (!hr) hr = unmap;
    }
    if (hr) release(&image->base);
    else *out = image;
    return hr;
}

Hr wxe_d3d_bitmap_write(Surface *, MappedRect *);

// ID2D1Bitmap::CopyFromMemory addresses the destination in pixels. The
// caller supplies the first source pixel and its own byte stride.
static Hr bitmap_upload(Target *image, const Rect *dest, const uint8_t *data, unsigned pitch) {
    LOCK(image->base.owner);
    if (!data) return BAD_ARG;
    if (!image->surface) return UNSUPPORTED;
    Rect r = dest ? *dest : (Rect){0, 0, (int)image->size.w, (int)image->size.h};
    if (r.l < 0 || r.t < 0 || r.r <= r.l || r.b <= r.t ||
        (unsigned)r.r > image->size.w || (unsigned)r.b > image->size.h)
        return BAD_ARG;
    unsigned width = (unsigned)(r.r - r.l) * sizeof(Pixel);
    if (pitch < width) return BAD_ARG;
    MappedRect map;
    Hr hr = image->d3d_backend ? wxe_d3d_bitmap_write(image->surface, &map) :
        SURFACE_FN(image->surface, 9, MappedRect *, unsigned)(image->surface, &map, MAP_WRITE);
    if (hr) return hr;
    if (!map.bits || map.pitch < (int)image->size.w * 4 ||
        (uint64_t)map.pitch * image->size.h > INT32_MAX) {
        end_mapping(image);
        return BAD_FORMAT;
    }
    for (int y = r.t; y < r.b; ++y) {
        Pixel *row = (Pixel *)((uint8_t *)map.bits + (size_t)y * map.pitch) + r.l;
        __builtin_memcpy(row, data + (size_t)(y - r.t) * pitch, width);
        if (image->format.dxgi == RGBA8) swap_channels(row, r.r - r.l);
    }
    hr = end_mapping(image);
    if (!hr) GFX_COUNT(GS_D2D_UPLOAD);
    return hr;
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

static Pixel bitmap_sample(const MappedRect *map, Size size, float x, float y, unsigned linear) {
    x = upper(0, x - (linear ? .5f : 0));
    y = upper(0, y - (linear ? .5f : 0));
    unsigned i = (unsigned)x, j = (unsigned)y;
    const Pixel *row = (const Pixel *)((const unsigned char *)map->bits + (size_t)j * map->pitch);
    if (!linear) return row[i];
    unsigned next = i + 1 < size.w ? i + 1 : i;
    const Pixel *below = j + 1 < size.h ? row + map->pitch / 4 : row;
    unsigned wx = (unsigned)((x - i) * 256), wy = (unsigned)((y - j) * 256);
    return bitmap_lerp(bitmap_lerp(row[i], row[next], wx),
                       bitmap_lerp(below[i], below[next], wx), wy);
}

// A Direct2D color matrix acts on straight RGBA channels. Convert the
// premultiplied BGRA source before the transform and repack for the target.
static Pixel bitmap_color_matrix(Pixel p, const Effect *fx) {
    const float *m = fx->values[0].v;
    unsigned a = p >> 24;
    float inv = a ? 1.f / a : 0;
    float r = (p >> 16 & 255) * inv, g = (p >> 8 & 255) * inv, b = (p & 255) * inv;
    float out[4];
    for (unsigned i = 0; i < 4; ++i)
        out[i] = r*m[i] + g*m[4+i] + b*m[8+i] + (a/255.f)*m[12+i] + m[16+i];
    float alpha = unit(out[3]);
    if (fx->values[2].integer)
        for (unsigned i = 0; i < 3; ++i) out[i] = unit(out[i]);
    return (unsigned)(alpha*255 + .5f) << 24 |
           (unsigned)(unit(out[0]*alpha)*255 + .5f) << 16 |
           (unsigned)(unit(out[1]*alpha)*255 + .5f) << 8 |
           (unsigned)(unit(out[2]*alpha)*255 + .5f);
}

// Porter-Duff weights operate on premultiplied components, including alpha.
static Pixel bitmap_composite(Pixel src, Pixel dst, unsigned mode, int opaque) {
    if (!mode) return over(src, dst, opaque);
    if (opaque) dst |= 0xff000000;
    unsigned sa = src >> 24, da = dst >> 24;
    unsigned s = 255, d = 255;
    switch (mode) {
    case 1: s -= da; break;                  // destination over
    case 2: s = da; d = 0; break;            // source in
    case 3: s = 0; d = sa; break;            // destination in
    case 4: s -= da; d = 0; break;           // source out
    case 5: s = 0; d -= sa; break;           // destination out
    case 6: s = da; d -= sa; break;          // source atop
    case 7: s -= da; d = sa; break;          // destination atop
    case 8: s -= da; d -= sa; break;         // xor
    case 9: break;                           // plus
    case 10: case 11: return opaque ? src | 0xff000000 : src;
    case 12: { // mask invert preserves destination alpha
        Pixel result = dst & 0xff000000;
        for (unsigned shift = 0; shift < 24; shift += 8) {
            unsigned sc = src >> shift & 255, dc = dst >> shift & 255;
            result |= (((255 - dc)*sc + (255 - sa)*dc + 127) / 255) << shift;
        }
        return result;
    }
    default: return dst;
    }
    Pixel out = opaque ? 0xff000000 : 0;
    for (unsigned shift = 0; shift < 32; shift += 8) {
        unsigned v = ((src >> shift & 255)*s + (dst >> shift & 255)*d + 127) / 255;
        out |= (v > 255 ? 255 : v) << shift;
    }
    return out;
}

// Project the z=0 image plane through a row-vector 4x4 transform. Keep the
// inverse homography so the sampled point is perspective-correct per pixel.
typedef struct { float m[9]; } ImagePlane;
static int project_plane(const float *m, float width, float height, Box *bounds,
                         ImagePlane *inverse) {
    float a=m[0], b=m[4], c=m[12], d=m[1], e=m[5], f=m[13];
    float g=m[3], h=m[7], i=m[15];
    float det = a*(e*i-f*h) - b*(d*i-f*g) + c*(d*h-e*g);
    if (!__builtin_isfinite(det) || det == 0) return 0;
    *inverse = (ImagePlane){{e*i-f*h, c*h-b*i, b*f-c*e,
                             f*g-d*i, a*i-c*g, c*d-a*f,
                             d*h-e*g, b*g-a*h, a*e-b*d}};
    for (unsigned k = 0; k < 4; ++k) {
        float x = k & 1 ? width : 0, y = k & 2 ? height : 0;
        float w = x*g + y*h + i;
        if (!(w > 0)) return 0;
        float u = (x*a + y*b + c) / w, v = (x*d + y*e + f) / w;
        if (!__builtin_isfinite(u) || !__builtin_isfinite(v)) return 0;
        if (!k) *bounds = (Box){u,v,u,v};
        else {
            bounds->l = lower(bounds->l,u);
            bounds->t = lower(bounds->t,v);
            bounds->r = upper(bounds->r,u);
            bounds->b = upper(bounds->b,v);
        }
    }
    return 1;
}

typedef struct {
    Target *bitmap;
    Effect *matrix;
    int flood, hard_border;
    Pixel solid;
    const float *atlas, *plane;
    unsigned linear;
    Point crop;
    float width, height;
    Box output;
    ImagePlane inverse;
} ResolvedImage;

// Bounds queries share the drawing path's effect coordinates. They may also
// inspect a bitmap that is bound as a target, without entering BeginDraw.
static Hr resolve_image(Target *t, Target *image, const Box *source, unsigned linear,
                        int draw, ResolvedImage *result) {
    Effect *matrix = NULL;
    int flood = 0, hard_border = 0;
    Pixel solid = 0;
    const float *atlas = NULL, *plane = NULL;
    // Resolve only supported single-input stages under the factory lock.
    // Visiting each stage once bounds traversal even for a cyclic graph.
    while (image && image->base.methods == output_methods) {
        Effect *fx = image_effect((Surface *)image);
        if (!shared_device(fx->device, t->device)) { return WRONG_DOMAIN; }
        if (!matrix && fx->type == &builtin[FX_MATRIX] && fx->values[1].integer == PREMULTIPLIED) {
            matrix = fx;
        } else if (!plane && !atlas && fx->type == &builtin[FX_TRANSFORM]) {
            plane = fx->values[2].v;
            hard_border = fx->values[1].integer == 1;
            linear = fx->values[0].integer;
            GFX_COUNT(GS_EFFECT_TRANSFORM);
        } else if (!atlas && fx->type == &builtin[FX_ATLAS]) {
            atlas = fx->values[0].v;
            GFX_COUNT(GS_ATLAS_INPUT);
        } else if (fx->type == &builtin[FX_FLOOD] && (atlas || (source && !plane))) {
            // A Flood has no input surface. Its infinite output is limited
            // by the atlas extent or an explicit source rectangle.
            const float *c = fx->values[0].v;
            solid = pack((Color){c[0], c[1], c[2], c[3]}, 1, 0);
            flood = 1;
            GFX_COUNT(GS_EFFECT_FLOOD);
            break;
        } else {
            if (fx->type == &builtin[FX_FLOOD]) GFX_COUNT(GS_EFFECT_FLOOD);
            if (fx->type == &builtin[FX_TILE]) GFX_COUNT(GS_EFFECT_TILE);
            if (fx->type == &builtin[FX_TRANSFORM]) GFX_COUNT(GS_EFFECT_TRANSFORM);
            if (!fx->type) GFX_COUNT(GS_EFFECT_CUSTOM);
            GFX_COUNT(fx->type == &builtin[FX_MATRIX] ? GS_OTHER_MATRIX :
                      fx->type == &builtin[FX_SCALE] ? GS_OTHER_SCALE : GS_OTHER_EFFECT);
            GFX_COUNT(GS_D2D_UNSUPPORTED_DRAW);
            return UNSUPPORTED;
        }
        image = (Target *)fx->inputs[0];
    }
    if (!flood) {
        if (!image || image->base.methods != bitmap_methods || !shared_device(image->device, t->device)) {
            GFX_COUNT(image ? GS_BAD_BITMAP : GS_MISSING_BITMAP);
            if (image && image->base.methods == bitmap_methods) {
                GFX_COUNT(GS_FOREIGN_IMAGE);
                report_resource_domain(t, image);
            }
            return WRONG_DOMAIN;
        }
        if (draw && (image->options & 2)) { return 0x88990021; } // D2DERR_BITMAP_CANNOT_DRAW
        if (draw && image->surface == t->surface) { return 0x88990025; } // D2DERR_BITMAP_BOUND_AS_TARGET
    }
    if (draw && linear > 1) { GFX_COUNT(GS_FILTER); return UNSUPPORTED; }
    float width = flood ? 0 : image->size.w * 96.f / image->dpi.x;
    float height = flood ? 0 : image->size.h * 96.f / image->dpi.y;
    Point crop = {0, 0};
    if (atlas) {
        // InputRect stores origin and extent, not the opposite corner.
        crop = (Point){atlas[0], atlas[1]};
        width = flood ? atlas[2] : lower(width - crop.x, atlas[2]);
        height = flood ? atlas[3] : lower(height - crop.y, atlas[3]);
        if (!__builtin_isfinite(crop.x + crop.y + width + height)) {
            return BAD_NUMBER;
        }
    }
    Box output = {0, 0, width, height};
    ImagePlane inverse = {0};
    if (plane && !project_plane(plane, width, height, &output, &inverse)) {
        return UNSUPPORTED;
    }
    *result = (ResolvedImage){image, matrix, flood, hard_border, solid, atlas, plane,
                              linear, crop, width, height, output, inverse};
    return 0;
}

static Hr local_image_bounds(Target *t, Target *image, Box *box) {
    if (!box || !image) return BAD_ARG;
    LOCK(t->base.owner);
    ResolvedImage info;
    Hr hr = resolve_image(t, image, NULL, 0, 0, &info);
    if (!hr) *box = info.output;
    return hr;
}

static Hr world_image_bounds(Target *t, Target *image, Box *box) {
    if (!box || !image) return BAD_ARG;
    LOCK(t->base.owner);
    ResolvedImage info;
    Hr hr = resolve_image(t, image, NULL, 0, 0, &info);
    if (hr) return hr;
    Box src = info.output;
    for (unsigned i = 0; i < 4; ++i) {
        Point p = transform(t->matrix, i & 1 ? src.r : src.l, i & 2 ? src.b : src.t);
        if (!__builtin_isfinite(p.x) || !__builtin_isfinite(p.y)) return BAD_NUMBER;
        if (!i) *box = (Box){p.x, p.y, p.x, p.y};
        else {
            box->l = lower(box->l, p.x);
            box->t = lower(box->t, p.y);
            box->r = upper(box->r, p.x);
            box->b = upper(box->b, p.y);
        }
    }
    return 0;
}

static void render_bitmap(Target *t, Target *image, const Box *dest, float opacity,
                          unsigned linear, const Box *source, const Point *offset, unsigned composite) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (composite > 12) {
        GFX_COUNT(GS_COMPOSITE_REJECT);
        fail(t, UNSUPPORTED);
        return;
    }
    ResolvedImage info;
    Hr hr = resolve_image(t, image, source, linear, 1, &info);
    if (hr) { fail(t, hr); return; }
    image = info.bitmap;
    linear = info.linear;
    Effect *matrix = info.matrix;
    int flood = info.flood, hard_border = info.hard_border;
    Pixel solid = info.solid;
    const float *atlas = info.atlas, *plane = info.plane;
    Point crop = info.crop;
    float width = info.width, height = info.height;
    Box output = info.output;
    ImagePlane inverse = info.inverse;
    Box src = source ? *source : output;
    Box dst = dest ? *dest : (Box){0, 0, src.r - src.l, src.b - src.t};
    if (offset) {
        dst.l += offset->x;
        dst.r += offset->x;
        dst.t += offset->y;
        dst.b += offset->y;
    }
    if (!__builtin_isfinite(src.l + src.t + src.r + src.b + opacity) ||
        !__builtin_isfinite(dst.l + dst.t + dst.r + dst.b)) {
        fail(t, BAD_NUMBER);
        return;
    }
    if (dst.r <= dst.l || dst.b <= dst.t || src.r <= src.l || src.b <= src.t || opacity <= 0) {
        GFX_COUNT(GS_EMPTY_IMAGE);
        return;
    }
    Rect r = bounds(t, dst);
    Matrix m = t->matrix;
    float det = m.a * m.d - m.b * m.c;
    if (det == 0 || t->error) return;
    // A transparent source clears the destination for these unbounded
    // modes, including the part of the current clip outside the image.
    int unbounded = composite == 2 || composite == 3 || composite == 4 ||
                    composite == 7 || composite == 10;
    if (unbounded) r = t->clip[t->depth];
    if (r.l >= r.r || r.t >= r.b) { GFX_COUNT(GS_CLIPPED_IMAGE); return; }
    MappedRect map;
    if (!flood) {
        Hr result = image->d3d_backend ? wxe_d3d_draw(image->surface, &map) :
            SURFACE_FN(image->surface, 9, MappedRect *, unsigned)(image->surface, &map, MAP_READ);
        if (result) { fail(t, result); return; }
        if (!map.bits || ((uintptr_t)map.bits & 3) || map.pitch < (int)image->size.w * 4 ||
            (map.pitch & 3) || (uint64_t)map.pitch * image->size.h > INT32_MAX) {
            end_mapping(image);
            fail(t, BAD_FORMAT);
            return;
        }
        GFX_COUNT(GS_D2D_MAPPED);
    }
    if (matrix) GFX_COUNT(GS_MATRIX_DRAWN);
    int opaque = t->format.alpha == IGNORE_ALPHA;
    float sx = (src.r - src.l) / (dst.r - dst.l), sy = (src.b - src.t) / (dst.b - dst.t);
    unsigned weight = (unsigned)(unit(opacity) * 256 + .5f);
    // Keep the interpolation footprint inside the selected atlas tile.
    Box tile = {0};
    if (plane && linear && !flood) {
        tile.l = upper(0, crop.x * image->dpi.x / 96);
        tile.t = upper(0, crop.y * image->dpi.y / 96);
        tile.r = lower(image->size.w, (crop.x + width) * image->dpi.x / 96);
        tile.b = lower(image->size.h, (crop.y + height) * image->dpi.y / 96);
    }
    for (int y = r.t; y < r.b; ++y) {
        Pixel *row = t->pixels + y * t->pitch;
        float v = (y + .5f) * 96 / drawing_dpi(t).y - m.y;
        for (int x = r.l; x < r.r; ++x) {
            float u = (x + .5f) * 96 / drawing_dpi(t).x - m.x;
            float a = (m.d*u - m.c*v) / det, b = (m.a*v - m.b*u) / det;
            float u_src = src.l + (a - dst.l) * sx;
            float v_src = src.t + (b - dst.t) * sy;
            if (plane) {
                const float *p = inverse.m;
                float w = p[6]*u_src + p[7]*v_src + p[8];
                if (!__builtin_isfinite(w) || w == 0) {
                    if (unbounded) row[x] = opaque ? 0xff000000 : 0;
                    continue;
                }
                float u = (p[0]*u_src + p[1]*v_src + p[2]) / w;
                v_src = (p[3]*u_src + p[4]*v_src + p[5]) / w;
                u_src = u;
            }
            float ix = flood ? 0 : (crop.x + u_src) * image->dpi.x / 96;
            float iy = flood ? 0 : (crop.y + v_src) * image->dpi.y / 96;
            if (a < dst.l || a >= dst.r || b < dst.t || b >= dst.b ||
                (atlas && (u_src < 0 || v_src < 0 || u_src >= width || v_src >= height)) ||
                (!flood && !(ix >= 0 && ix < image->size.w && iy >= 0 && iy < image->size.h))) {
                if (unbounded) row[x] = opaque ? 0xff000000 : 0;
                continue;
            }
            unsigned coverage = 256;
            if (plane && linear && !flood && tile.r - tile.l >= 1 && tile.b - tile.t >= 1) {
                if (!hard_border) {
                    // The missing neighbor in a soft border is transparent black.
                    float cx = unit(.5f + lower(ix - tile.l, tile.r - ix));
                    float cy = unit(.5f + lower(iy - tile.t, tile.b - iy));
                    coverage = (unsigned)(cx * cy * 256 + .5f);
                }
                ix = lower(upper(ix, tile.l + .5f), tile.r - .5f);
                iy = lower(upper(iy, tile.t + .5f), tile.b - .5f);
            }
            Pixel p = flood ? solid : bitmap_sample(&map, image->size, ix, iy, linear);
            if (!flood && image->format.alpha == IGNORE_ALPHA) p |= 0xff000000;
            if (coverage != 256) p = bitmap_lerp(0, p, coverage);
            if (matrix) p = bitmap_color_matrix(p, matrix);
            if (weight != 256) p = bitmap_lerp(0, p, weight);
            row[x] = bitmap_composite(p, row[x], composite, opaque);
        }
    }
    Hr result = flood ? 0 : end_mapping(image);
    if (result) fail(t, result);
}

static void draw_bitmap(Target *t, Target *image, const Box *dest, float opacity,
                        unsigned linear, const Box *source) {
    GFX_COUNT(GS_D2D_BITMAP);
    render_bitmap(t, image, dest, opacity, linear, source, NULL, 0);
}

// ID2D1DeviceContext::DrawImage uses the source size in DIPs. Reuse the
// bitmap mapping and blend path without stretching the selected subregion.
static void context_draw_image(Target *t, Target *image, const Point *offset,
                               const Box *source, unsigned mode, unsigned composite) {
    GFX_COUNT(GS_D2D_IMAGE);
    if (composite) GFX_COUNT(GS_D2D_COMPOSITE);
#if defined(WXE_GRAPHICS_STATS)
    if (image && image->base.methods == output_methods) {
        const FxClass *fx = image_effect((Surface *)image)->type;
        GFX_COUNT(fx == &builtin[FX_ATLAS] ? GS_D2D_DRAW_ATLAS :
                  fx == &builtin[FX_MATRIX] ? GS_D2D_DRAW_MATRIX :
                  fx == &builtin[FX_SCALE] ? GS_D2D_DRAW_SCALE : GS_D2D_DRAW_OTHER_EFFECT);
    }
#endif
    render_bitmap(t, image, NULL, 1, mode, source, offset, composite);
}

static void context_draw_bitmap(Target *t, Target *image, const Box *dest, float opacity,
                                unsigned mode, const Box *source, const float *perspective) {
    if (perspective) { unsupported_draw(t); return; }
    draw_bitmap(t, image, dest, opacity, mode, source);
}
