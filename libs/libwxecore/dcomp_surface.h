// SPDX-License-Identifier: MIT
// Surfaces of DirectComposition. A program draws a rectangle of one with its
// Direct3D 11 device between BeginDraw and EndDraw. The pixels are read back
// then and reach the visuals with the next commit. Included in dcomp.h.
#pragma once
enum { DC_DRAWING = 0x88980801, DC_NOT_DRAWING = 0x88980802 };
static const Guid dc_surface_id = {0xbb8a4953,0x2c99,0x4f5a,{0x96,0xf5,0x48,0x19,0x02,0x7f,0xa3,0xac}};
static const Guid dc_virtual_id = {0xae471c51,0x5f53,0x4a24,{0x8d,0x3e,0xd0,0xc3,0x9c,0x30,0xb3,0xf0}};
static const Guid dc_surfaces_id = {0xe334bc12,0x3937,0x4e02,{0x85,0xeb,0xfc,0xf4,0xeb,0x30,0xd2,0xc8}};
typedef struct {
    Object *texture, *staging;
    CpuSurface *work, *front; // the last drawing and the committed one
} Pixels;
struct CompSurface {
    Object base;
    CompDevice *device;
    CompSurface *next;
    Object *real, *context;
    Pixels pixels;
    unsigned width, height, format, alpha;
    int sparse, drawn, drawing; // a virtual surface may be drawn piece by piece
    int rect[4], fresh[4];      // being drawn, and waiting for a commit
};
static const void *const pane_methods[10];
static void pixels_drop(Pixels *p) {
    real_release(p->texture);
    real_release(p->staging);
    if (p->work) release(&p->work->base);
    if (p->front) release(&p->front->base);
    *p = (Pixels){0};
}
static Hr pixels_make(Object *device, unsigned w, unsigned h, unsigned format, Pixels *p) {
    *p = (Pixels){0};
    SurfaceDesc store = {w, h, format, 1, 0};
    void *work = NULL, *front = NULL;
    Hr hr = real_texture(device, w, h, format, TEX_DEFAULT, TEX_RTV | TEX_SRV, 0, &p->texture);
    if (!hr) hr = real_texture(device, w, h, format, TEX_STAGING, 0, TEX_READ, &p->staging);
    if (!hr) hr = WxeCreateSoftwareSurface(&store, &work);
    if (!hr) hr = WxeCreateSoftwareSurface(&store, &front);
    p->work = work;
    p->front = front;
    if (hr) pixels_drop(p);
    return hr;
}
static void pixels_copy(CpuSurface *to, const CpuSurface *from, const int *r) {
    for (int y = r[1]; y < r[3]; ++y)
        __builtin_memcpy(to->pixels + (size_t)y * to->pitch + r[0] * 4,
                         from->pixels + (size_t)y * from->pitch + r[0] * 4, (size_t)(r[2] - r[0]) * 4);
}
static Hr pane_query(CompSurface *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &dc_surface_id) && !(s->sparse && matches(iid, &dc_virtual_id)))
        return NO_INTERFACE;
    retain(&s->base);
    *out = s;
    return 0;
}
static unsigned pane_release(CompSurface *s) {
    unsigned n = __atomic_sub_fetch(&s->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    swap_lock();
    for (CompSurface **p = &s->device->surfaces; *p; p = &(*p)->next)
        if (*p == s) {
            *p = s->next;
            break;
        }
    swap_unlock();
    pixels_drop(&s->pixels);
    real_release(s->context);
    real_release(s->real);
    comp_release(s->device);
    HeapFree(GetProcessHeap(), 0, s);
    return 0;
}
static Hr pane_begin(CompSurface *s, const int *rect, const Guid *iid, void **out, int *offset) {
    if (!out) return DC_INVALID;
    *out = NULL;
    if (!iid || !offset) return DC_INVALID;
    const int all[4] = {0, 0, (int)s->width, (int)s->height};
    if (!rect) rect = all;
    if (rect[0] < 0 || rect[1] < 0 || rect[0] >= rect[2] || rect[1] >= rect[3] ||
        rect[2] > all[2] || rect[3] > all[3]) return DC_INVALID;
    // The first drawing has to define every pixel.
    if (!s->drawn && !s->sparse && __builtin_memcmp(rect, all, sizeof all)) return DC_INVALID;
    if (__atomic_exchange_n(&s->drawing, 1, __ATOMIC_ACQUIRE)) return DC_DRAWING;
    Hr hr = REAL(s->pixels.texture, COM_QUERY, const Guid *, void **)(s->pixels.texture, iid, out);
    if (hr) {
        __atomic_store_n(&s->drawing, 0, __ATOMIC_RELEASE);
        return hr;
    }
    __builtin_memcpy(s->rect, rect, sizeof s->rect);
    offset[0] = rect[0];
    offset[1] = rect[1];
    return 0;
}
static Hr pane_end(CompSurface *s) {
    if (!__atomic_load_n(&s->drawing, __ATOMIC_ACQUIRE)) return DC_NOT_DRAWING;
    // A commit leaves a surface alone as long as it is being drawn.
    Hr hr = real_fetch(s->context, s->pixels.texture, s->pixels.staging, s->pixels.work, s->rect, 1);
    swap_lock();
    if (!hr) {
        int *f = s->fresh, *r = s->rect;
        if (f[0] >= f[2]) __builtin_memcpy(f, r, sizeof s->fresh);
        else {
            if (r[0] < f[0]) f[0] = r[0];
            if (r[1] < f[1]) f[1] = r[1];
            if (r[2] > f[2]) f[2] = r[2];
            if (r[3] > f[3]) f[3] = r[3];
        }
        s->drawn = 1;
    }
    __atomic_store_n(&s->drawing, 0, __ATOMIC_RELEASE);
    swap_unlock();
    return hr;
}
static Hr pane_pause(CompSurface *s) {
    return __atomic_load_n(&s->drawing, __ATOMIC_ACQUIRE) ? 0 : DC_NOT_DRAWING;
}
static Hr pane_resize(CompSurface *s, unsigned w, unsigned h) {
    if (!w || !h) return DC_INVALID;
    if (w > 8192 || h > 8192) return UNSUPPORTED;
    if (__atomic_exchange_n(&s->drawing, 1, __ATOMIC_ACQUIRE)) return DC_DRAWING;
    Pixels next, old = s->pixels;
    Hr hr = pixels_make(s->real, w, h, s->format, &next);
    if (!hr) {
        int keep[4] = {0, 0, (int)(w < s->width ? w : s->width), (int)(h < s->height ? h : s->height)};
        TextureBox box = {0, 0, 0, keep[2], keep[3], 1};
        REAL(s->context, CTX_REGION, void *, unsigned, unsigned, unsigned, unsigned, void *, unsigned, const TextureBox *)
            (s->context, next.texture, 0, 0, 0, 0, old.texture, 0, &box);
        swap_lock();
        pixels_copy(next.work, old.work, keep);
        pixels_copy(next.front, old.front, keep);
        s->pixels = next;
        s->width = w;
        s->height = h;
        for (int i = 0; i < 4; ++i)
            if (s->fresh[i] > (int)(i & 1 ? h : w)) s->fresh[i] = i & 1 ? h : w;
        swap_unlock();
        pixels_drop(&old);
    }
    __atomic_store_n(&s->drawing, 0, __ATOMIC_RELEASE);
    return hr;
}
// Trimmed pixels may be dropped. They stay, which the contract allows.
static Hr pane_trim(CompSurface *s, const int *rects, unsigned count) {
    (void)s;
    return count && !rects ? DC_INVALID : 0;
}
static const void *const pane_methods[10] = {
    pane_query, retain, pane_release, pane_begin, pane_end, pane_pause, pane_pause,
    d3d_unsupported, pane_resize, pane_trim // Scroll is missing
};
// Called with the composition lock held.
static void surfaces_commit(CompDevice *d) {
    for (CompSurface *s = d->surfaces; s; s = s->next) {
        if (s->fresh[0] >= s->fresh[2] || __atomic_load_n(&s->drawing, __ATOMIC_ACQUIRE)) continue;
        pixels_copy(s->pixels.front, s->pixels.work, s->fresh);
        __builtin_memset(s->fresh, 0, sizeof s->fresh);
    }
}
static Hr pane_new(CompDevice *d, Object *real, unsigned w, unsigned h, unsigned format, unsigned alpha,
                      int sparse, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    if (!real || !w || !h || alpha == ALPHA_STRAIGHT || alpha > ALPHA_IGNORE) return DC_INVALID;
    if (!dx_color_format(format) || format != dx_linear_format(format) || w > 8192 || h > 8192) return UNSUPPORTED;
    CompSurface *s = HeapAlloc(GetProcessHeap(), 8, sizeof(*s));
    if (!s) return NO_MEMORY;
    Hr hr = pixels_make(real, w, h, format, &s->pixels);
    if (hr) {
        HeapFree(GetProcessHeap(), 0, s);
        return hr;
    }
    s->base = (Object){pane_methods, 1};
    s->device = d;
    s->width = w;
    s->height = h;
    s->format = format;
    s->alpha = alpha;
    s->sparse = sparse;
    REAL(real, COM_RETAIN)(real);
    s->real = real;
    s->context = real_context(real);
    retain(&d->base);
    swap_lock();
    s->next = d->surfaces;
    d->surfaces = s;
    swap_unlock();
    *out = s;
    return 0;
}
static Hr comp_surface(Object *o, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    CompDevice *d = comp_of(o);
    return pane_new(d, d->real, w, h, format, alpha, 0, out);
}
static Hr comp_virtual(Object *o, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    CompDevice *d = comp_of(o);
    return pane_new(d, d->real, w, h, format, alpha, 1, out);
}

// A factory makes the surfaces of one more rendering device.
typedef struct {
    Object base;
    CompDevice *device;
    Object *real;
} SurfaceFactory;
static Hr surfaces_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_surfaces_id, out); }
static unsigned surfaces_release(SurfaceFactory *f) {
    unsigned n = __atomic_sub_fetch(&f->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    real_release(f->real);
    comp_release(f->device);
    HeapFree(GetProcessHeap(), 0, f);
    return 0;
}
static Hr surfaces_plain(SurfaceFactory *f, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    return pane_new(f->device, f->real, w, h, format, alpha, 0, out);
}
static Hr surfaces_virtual(SurfaceFactory *f, unsigned w, unsigned h, unsigned format, unsigned alpha, void **out) {
    return pane_new(f->device, f->real, w, h, format, alpha, 1, out);
}
static const void *const surfaces_methods[5] = {surfaces_query, retain, surfaces_release, surfaces_plain,
                                                surfaces_virtual};
static Hr comp_surfaces(Object *o, void *rendering, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    Object *real = real_device(rendering);
    if (!real) return DC_INVALID;
    SurfaceFactory *f = HeapAlloc(GetProcessHeap(), 8, sizeof(*f));
    if (!f) {
        real_release(real);
        return NO_MEMORY;
    }
    f->base = (Object){surfaces_methods, 1};
    f->device = comp_of(o);
    f->real = real;
    retain(&f->device->base);
    *out = f;
    return 0;
}
