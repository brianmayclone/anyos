// SPDX-License-Identifier: MIT
// D2D images retain the originating DXGI surface. Map only for this draw,
// respecting the image's DPI, source rectangle and premultiplied BGRA.
#pragma once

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

static void draw_bitmap(Target *t, Target *image, const Box *dest, float opacity,
                        unsigned linear, const Box *source) {
    LOCK(t->base.owner);
    if (!ready(t)) return;
    if (!image || image->base.methods != bitmap_methods || image->device != t->device) {
        fail(t, WRONG_DOMAIN);
        return;
    }
    if (image->options & 2) { fail(t, 0x88990021); return; } // D2DERR_BITMAP_CANNOT_DRAW
    if (image->surface == t->surface) { fail(t, 0x88990025); return; } // D2DERR_BITMAP_BOUND_AS_TARGET
    if (linear > 1) { fail(t, UNSUPPORTED); return; }
    Box src = source ? *source : (Box){0, 0,
        image->size.w * 96.f / image->dpi.x, image->size.h * 96.f / image->dpi.y};
    Box dst = dest ? *dest : (Box){0, 0, src.r - src.l, src.b - src.t};
    if (!__builtin_isfinite(src.l + src.t + src.r + src.b + opacity)) {
        fail(t, BAD_NUMBER);
        return;
    }
    if (dst.r <= dst.l || dst.b <= dst.t || src.r <= src.l || src.b <= src.t || opacity <= 0)
        return;
    Rect r = bounds(t, dst);
    Matrix m = t->matrix;
    float det = m.a * m.d - m.b * m.c;
    if (r.l >= r.r || r.t >= r.b || det == 0) return;
    MappedRect map;
    Hr result = image->d3d_backend ? wxe_d3d_draw(image->surface, &map) :
        SURFACE_FN(image->surface, 9, MappedRect *, unsigned)(image->surface, &map, MAP_READ);
    if (result) { fail(t, result); return; }
    if (!map.bits || ((uintptr_t)map.bits & 3) || map.pitch < (int)image->size.w * 4 ||
        (map.pitch & 3) || (uint64_t)map.pitch * image->size.h > INT32_MAX) {
        end_mapping(image);
        fail(t, BAD_FORMAT);
        return;
    }
    float sx = (src.r - src.l) / (dst.r - dst.l), sy = (src.b - src.t) / (dst.b - dst.t);
    unsigned weight = (unsigned)(unit(opacity) * 256 + .5f);
    for (int y = r.t; y < r.b; ++y) {
        Pixel *row = t->pixels + y * t->pitch;
        float v = (y + .5f) * 96 / t->dpi.y - m.y;
        for (int x = r.l; x < r.r; ++x) {
            float u = (x + .5f) * 96 / t->dpi.x - m.x;
            float a = (m.d*u - m.c*v) / det, b = (m.a*v - m.b*u) / det;
            if (a < dst.l || a >= dst.r || b < dst.t || b >= dst.b) continue;
            float ix = (src.l + (a - dst.l) * sx) * image->dpi.x / 96;
            float iy = (src.t + (b - dst.t) * sy) * image->dpi.y / 96;
            if (!(ix >= 0 && ix < image->size.w && iy >= 0 && iy < image->size.h)) continue;
            Pixel p = bitmap_sample(&map, image->size, ix, iy, linear);
            if (image->format.alpha == IGNORE_ALPHA) p |= 0xff000000;
            if (weight != 256) p = bitmap_lerp(0, p, weight);
            row[x] = over(p, row[x], t->format.alpha == IGNORE_ALPHA);
        }
    }
    result = end_mapping(image);
    if (result) fail(t, result);
}

static void context_draw_bitmap(Target *t, Target *image, const Box *dest, float opacity,
                                unsigned mode, const Box *source, const float *perspective) {
    if (perspective) { unsupported_draw(t); return; }
    draw_bitmap(t, image, dest, opacity, mode, source);
}
