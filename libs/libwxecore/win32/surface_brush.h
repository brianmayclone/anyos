// SPDX-License-Identifier: MIT
// Surface brushes retain their input. The surface only tracks non-owning
// subscriber links so drawing completion updates every dependent sprite.
#pragma once
static void surface_changed(DrawingSurface *surface) {
    for (CompositionBrush *b = surface->users; b; b = b->next_surface) brush_changed(b);
}
static void unlink_surface(CompositionBrush *brush) {
    if (!brush->surface) return;
    DrawingSurface *s = (DrawingSurface *)brush->surface->snapshot;
    CompositionBrush **pos = &s->users;
    while (*pos && *pos != brush) pos = &(*pos)->next_surface;
    if (*pos) *pos = brush->next_surface;
    release(brush->surface);
    brush->surface = NULL;
    brush->next_surface = NULL;
}
static u32 get_surface(CompositionBrush *brush, Object **out) {
    if (!out) return POINTER;
    *out = brush->surface;
    if (*out) retain(*out);
    return 0;
}
static u32 put_surface(CompositionBrush *brush, Object *value) {
    if (value) {
        if (value->table != methods(SURFACE_LINK) || value->kind != SURFACE_LINK ||
            value->snapshot->snapshot != brush->base.snapshot) return BAD_ARG;
        retain(value);
    }
    unlink_surface(brush);
    if (value) {
        DrawingSurface *s = (DrawingSurface *)value->snapshot;
        brush->surface = value;
        brush->next_surface = s->users;
        s->users = brush;
    }
    brush_changed(brush);
    return 0;
}
static u32 surface_brush(Object *owner, Object *value, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (((Compositor *)owner)->thread != GetCurrentThreadId()) return 0x8001010e;
    CompositionBrush *brush = malloc(sizeof *brush);
    if (!brush) return NOMEM;
    retain(owner);
    *brush = (CompositionBrush){.base = {methods(SURFACE_BRUSH),1,SURFACE_BRUSH,owner,NULL},
                                .interpolation = 1, .stretch = 1, .horizontal = .5f, .vertical = .5f};
    u32 hr = put_surface(brush, value);
    if (hr) release(&brush->base);
    else *out = brush;
    return hr;
}
static u32 empty_surface_brush(Object *owner, void **out) { return surface_brush(owner,NULL,out); }
#define TEXTURE_PARAM(name,type,valid) \
    static u32 get_##name(CompositionBrush *b, type *out) { \
        if (!out) return POINTER; \
        *out = b->name; return 0; \
    } \
    static u32 put_##name(CompositionBrush *b, type v) { \
        if (!(valid)) return BAD_ARG; \
        b->name = v; brush_changed(b); return 0; \
    }
TEXTURE_PARAM(interpolation,u32,v <= 1)
TEXTURE_PARAM(stretch,u32,v <= 3)
TEXTURE_PARAM(horizontal,float,v >= 0 && v <= 1)
TEXTURE_PARAM(vertical,float,v >= 0 && v <= 1)
#undef TEXTURE_PARAM

static u32 straight_color(u32 pixel) {
    u32 alpha = pixel >> 24, out = alpha << 24;
    if (!alpha || alpha == 255) return pixel;
    for (unsigned shift = 0; shift < 24; shift += 8) {
        u32 value = (((pixel >> shift) & 255) * 255 + alpha / 2) / alpha;
        out |= (value > 255 ? 255 : value) << shift;
    }
    return out;
}
// Pack a bounded texture next to the node. Alignment, extent, parent and
// sampling flags are value types. No mapped addresses reach the host.
static int surface_packet(CompositionBrush *b, SpritePacket *item, u32 *count) {
    CompositionBrush *src = b, *mask = NULL;
    if (b->base.kind == MASK_BRUSH) {
        if (!b->mask.value || !b->source.value) return 1;
        src = (CompositionBrush *)b->source.value->snapshot;
        mask = (CompositionBrush *)b->mask.value->snapshot;
    }
    CompositionBrush *texture = src->base.kind == SURFACE_BRUSH ? src : mask;
    if (!texture || texture->base.kind != SURFACE_BRUSH) {
        item->color = __builtin_bswap32(brush_pixel(b));
        return 1;
    }
    if (!texture->surface) return 1;
    DrawingSurface *s = (DrawingSurface *)texture->surface->snapshot;
    if (!s->bitmap || s->context) return 1;
    unsigned w = s->size.x, h = s->size.y;
    unsigned blocks = (8 + 4*w*h + sizeof *item - 1) / sizeof *item;
    if (blocks > 256 - *count) return 0;
    typedef u32 (*GetSurface)(void *,void **);
    typedef struct { int pitch; const u8 *data; } ReadMap;
    typedef u32 (*Map)(void *, ReadMap *, u32);
    void *surface = NULL;
    if ((*(GetSurface **)s->bitmap)[13](s->bitmap,&surface)) return 0;
    ReadMap map;
    if ((*(Map **)surface)[9](surface,&map,1)) { draw_drop(surface); return 0; }
    u32 *payload = (u32 *)(item + 1);
    for (unsigned i = 0; i < blocks * (sizeof *item / 4); ++i) payload[i] = 0;
    __builtin_memcpy(payload,&texture->horizontal,4);
    __builtin_memcpy(payload+1,&texture->vertical,4);
    u32 tint = __builtin_bswap32(brush_color(src)), alpha = mask ? brush_color(mask) & 255 : 255;
    for (unsigned y = 0; y < h; ++y) {
        const u32 *row = (const u32 *)(map.data + y * map.pitch);
        for (unsigned x = 0; x < w; ++x) {
            u32 c = s->alpha == 3 ? row[x] | 0xff000000 : straight_color(row[x]);
            if (mask) {
                u32 source = src == texture ? c : tint;
                u32 a = src == texture ? alpha : c >> 24;
                c = (source & 0xffffff) | ((((source >> 24) * a + 127) / 255) << 24);
            }
            payload[2 + y*w + x] = c;
        }
    }
    (*(RendererRef **)surface)[10](surface);
    draw_drop(surface);
    item->parent |= 0x80000000u | (texture->stretch << 16) | (texture->interpolation << 18);
    item->color = (h << 16) | w;
    *count += blocks;
    return 1;
}
