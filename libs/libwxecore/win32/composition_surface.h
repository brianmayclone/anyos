// SPDX-License-Identifier: MIT
// A drawing surface owns a target bitmap across drawing sessions. Each
// BeginDraw supplies a fresh device context, never a borrowed pixel pointer.
#pragma once
typedef struct { int x, y; } DrawPoint;
typedef struct { int left, top, right, bottom; } DrawRect;
typedef struct {
    u32 format, alpha;
    float dpi_x, dpi_y;
    u32 options;
    void *color_context;
} DrawBitmapProperties;
typedef struct {
    Object base;
    GraphicsDevice *graphics;
    CompositionBrush *users;
    DrawPoint size;
    u32 format, alpha;
    void *renderer, *bitmap, *context;
} DrawingSurface;

static void surface_changed(DrawingSurface *);
#define DRAW_FN(o,slot,result,...) ((result (*)(void *, ##__VA_ARGS__))(*(void ***)(o))[slot])
static void draw_drop(void *o) {
    if (o) (*(RendererRef **)o)[2](o);
}
static u32 draw_finish(DrawingSurface *s) {
    void *ctx = s->context;
    s->context = NULL;
    u32 hr = DRAW_FN(ctx,49,u32,void *,void *)(ctx,NULL,NULL);
    DRAW_FN(ctx,74,void,void *)(ctx,NULL);
    draw_drop(ctx);
    return hr;
}
static void draw_clear(DrawingSurface *s) {
    draw_drop(s->bitmap);
    draw_drop(s->renderer);
    s->bitmap = s->renderer = NULL;
}
static void drawing_cleanup(DrawingSurface *s) {
    if (s->context) draw_finish(s);
    draw_clear(s);
    release(&s->graphics->base);
}
static u32 graphics_surface(GraphicsDevice *graphics, Size2 size, u32 format, u32 alpha, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    Object *owner = graphics->base.snapshot;
    if (((Compositor *)owner)->thread != GetCurrentThreadId()) return 0x8001010e;
    if (!(size.x >= 0 && size.y >= 0 && size.x <= 8192 && size.y <= 8192)) return BAD_ARG;
    if (format != 87 || (alpha != 1 && alpha != 3)) return 0x88982f80;
    DrawingSurface *s = malloc(sizeof *s);
    if (!s) return NOMEM;
    *s = (DrawingSurface){
        .base = {methods(DRAWING_SURFACE), 1, DRAWING_SURFACE, owner, NULL},
        .graphics = graphics, .size = {(int)size.x,(int)size.y}, .format = format, .alpha = alpha
    };
    retain(&graphics->base);
    retain(owner);
    *out = s;
    return 0;
}
static u32 drawing_alpha(DrawingSurface *s, u32 *out) {
    if (!out) return POINTER;
    *out = s->alpha;
    return 0;
}
static u32 drawing_format(DrawingSurface *s, u32 *out) {
    if (!out) return POINTER;
    *out = s->format;
    return 0;
}
static u32 drawing_size(DrawingSurface *s, Size2 *out) {
    if (!out) return POINTER;
    *out = (Size2){(float)s->size.x, (float)s->size.y};
    return 0;
}
static u32 drawing_begin(Object *link, const DrawRect *rect, const Guid *id,
                         void **out, DrawPoint *offset) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id || !offset) return POINTER;
    *offset = (DrawPoint){0};
    DrawingSurface *s = (DrawingSurface *)link->snapshot;
    if (((Compositor *)s->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    if (s->context) return 0x88990001;
    if (!s->size.x || !s->size.y) return BAD_ARG;
    if (rect) {
        if (rect->left < 0 || rect->top < 0 || rect->right > s->size.x ||
            rect->bottom > s->size.y || rect->right <= rect->left ||
            rect->bottom <= rect->top) return BAD_ARG;
        if (rect->left || rect->top || rect->right != s->size.x ||
            rect->bottom != s->size.y) return NOT_IMPL;
    }
    // Restrict BeginDraw to D2D contexts, then verify the entire IID via QI.
    if (id->a != 0xe8f7fe7a && id->a != 0xd37f57e4) return NO_INTERFACE;
    void *renderer = s->graphics->renderer, *ctx = NULL;
    u32 hr = DRAW_FN(renderer,4,u32,u32,void **)(renderer,0,&ctx);
    if (hr) return hr;
    if (s->renderer != renderer) draw_clear(s);
    if (!s->bitmap) {
        DrawBitmapProperties props = {s->format,s->alpha,96,96,1,NULL};
        hr = DRAW_FN(ctx,57,u32,DrawPoint,void *,u32,DrawBitmapProperties *,void **)(
            ctx,s->size,NULL,0,&props,&s->bitmap);
        if (hr) { draw_drop(ctx); return hr; }
        (*(RendererRef **)renderer)[1](renderer);
        s->renderer = renderer;
    }
    hr = (*(RendererQuery **)ctx)[0](ctx,id,out);
    if (hr) { draw_drop(ctx); return hr; }
    DRAW_FN(ctx,74,void,void *)(ctx,s->bitmap);
    DRAW_FN(ctx,48,void)(ctx);
    s->context = ctx;
    return 0;
}
static u32 drawing_end(Object *link) {
    DrawingSurface *s = (DrawingSurface *)link->snapshot;
    if (((Compositor *)s->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    if (!s->context) return 0x88990001;
    u32 hr = draw_finish(s);
    if (!hr) surface_changed(s);
    return hr;
}
static u32 drawing_resize(Object *link, DrawPoint size) {
    DrawingSurface *s = (DrawingSurface *)link->snapshot;
    if (((Compositor *)s->base.snapshot)->thread != GetCurrentThreadId()) return 0x8001010e;
    if (s->context) return 0x88990001;
    if (size.x < 0 || size.y < 0 || size.x > 8192 || size.y > 8192) return BAD_ARG;
    if (size.x != s->size.x || size.y != s->size.y) {
        draw_clear(s);
        s->size = size;
        surface_changed(s);
    }
    return 0;
}
#undef DRAW_FN
