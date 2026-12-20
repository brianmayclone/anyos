// SPDX-License-Identifier: MIT
// Win64 D3D11 textures. Included after the DXGI software surface in dxgi.c.
// Each texture, its IDXGISurface and its views share exactly one pixel store.
#pragma once

__declspec(dllimport) unsigned WxeGpuFill(uint32_t *, unsigned, unsigned, const int *, uint32_t);
static Object *d3d_context_device(void *);
static int d3d_uses_gpu(Object *);

typedef struct {
    unsigned width, height, mips, slices, format, samples, quality;
    unsigned usage, bind, cpu, misc;
} D3DTextureDesc;
typedef struct { const void *data; unsigned pitch, slice_pitch; } D3DInitial;
typedef struct { void *data; unsigned pitch, depth_pitch; } D3DMapped;
typedef struct { unsigned format, dimension, mip, first, count; } D3DViewDesc;
_Static_assert(sizeof(D3DTextureDesc) == 44 && sizeof(D3DInitial) == 16 &&
               sizeof(D3DMapped) == 16 && sizeof(D3DViewDesc) == 20, "D3D11 resource ABI");

enum {
    TEX_INVALID = 0x80070057, TEX_SRV = 8, TEX_RTV = 0x20, TEX_WRITE = 0x10000, TEX_READ = 0x20000,
    TEX_DEFAULT = 0, TEX_IMMUTABLE = 1, TEX_DYNAMIC = 2, TEX_STAGING = 3,
    TEX_DXGI_MAP = 1, TEX_D3D_MAP, TEX_RENDER, TEX_D2D_MAP
};

typedef struct {
    Object base;
    Object *device;
    Surface dxgi;
    CpuSurface *storage;
    D3DTextureDesc desc;
    unsigned priority;
} D3DTexture;

typedef struct {
    Object base;
    D3DTexture *texture;
} D3DView;

static const void *const tex_methods[11];
static const void *const tex_dxgi_methods[11];
static const void *const tex_view_methods[9], *const tex_srv_methods[9];
static const Guid tex_child_id = {0x1841e5c8,0x16b0,0x489b,{0xbc,0xc8,0x44,0xcf,0xb0,0xd5,0xde,0xae}};
static const Guid tex_resource_id = {0xdc8e63f3,0xd12b,0x4952,{0xb4,0x7b,0x5e,0x45,0x02,0x6a,0x86,0x2d}};
static const Guid tex_id = {0x6f15aaf2,0xd208,0x4e89,{0x9a,0xb4,0x48,0x95,0x35,0xd3,0x4f,0x9c}};
static const Guid tex_view_id = {0x839d1216,0xbb2e,0x412b,{0xb7,0xf4,0xa9,0xdb,0xeb,0xe0,0x8e,0xd1}};
static const Guid tex_srv_id = {0xb0e06fe0,0x8192,0x4e1a,{0xb1,0xca,0x36,0xd7,0x41,0x47,0x10,0xb2}};
static const Guid tex_rtv_id = {0xdfdba067,0x0b8d,0x4865,{0x87,0x5b,0xd7,0xb4,0x51,0x6c,0xc1,0x64}};

static void tex_device_ref(Object *device, unsigned slot) {
    ((unsigned (*)(Object *))device->methods[slot])(device);
}
static D3DTexture *tex_owner(Surface *s) {
    return (D3DTexture *)((char *)s - offsetof(D3DTexture, dxgi));
}
static Hr tex_query(D3DTexture *t, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (matches(iid, &unknown) || (is_ten(t->device)
        ? ten_iid(iid, 0) || ten_iid(iid, 1) || ten_iid(iid, 4)
        : matches(iid, &tex_child_id) || matches(iid, &tex_resource_id) || matches(iid, &tex_id)))
        *out = t;
    else if (matches(iid, &object) || matches(iid, &subobject_id) || matches(iid, &surface_id))
        *out = &t->dxgi;
    else return NO_INTERFACE;
    retain(&t->base);
    return 0;
}
static unsigned tex_release(D3DTexture *t) {
    unsigned refs = __atomic_sub_fetch(&t->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        release(&t->storage->base);
        tex_device_ref(t->device, 2);
        HeapFree(GetProcessHeap(), 0, t);
    }
    return refs;
}
static void tex_device(D3DTexture *t, Object **out) {
    if (out) {
        tex_device_ref(t->device, 1);
        *out = t->device;
    }
}
static void tex_type(D3DTexture *t, unsigned *out) {
    (void)t;
    if (out) *out = 3; // D3D11_RESOURCE_DIMENSION_TEXTURE2D
}
static void tex_set_priority(D3DTexture *t, unsigned p) {
    __atomic_store_n(&t->priority, p, __ATOMIC_RELAXED);
}
static unsigned tex_priority(D3DTexture *t) {
    return __atomic_load_n(&t->priority, __ATOMIC_RELAXED);
}
static void tex_desc(D3DTexture *t, D3DTextureDesc *out) {
    if (out) *out = t->desc;
}
static Hr tex_dxgi_query(Surface *s, const Guid *iid, void **out) {
    return tex_query(tex_owner(s), iid, out);
}
static unsigned tex_dxgi_retain(Surface *s) { return retain(&tex_owner(s)->base); }
static unsigned tex_dxgi_release(Surface *s) { return tex_release(tex_owner(s)); }
static Hr tex_dxgi_device(Surface *s, const Guid *iid, void **out) {
    Object *d = tex_owner(s)->device;
    return ((Hr (*)(Object *, const Guid *, void **))d->methods[0])(d, iid, out);
}
static Hr tex_dxgi_desc(Surface *s, SurfaceDesc *out) {
    return get_desc(tex_owner(s)->storage, out);
}

// Distinguish the caller that owns a mapping. Unmap via another API must
// never release a live D2D drawing session or an in-flight copy.
static int tex_acquire(CpuSurface *s, unsigned owner) {
    unsigned idle = 0;
    return __atomic_compare_exchange_n(&s->mapped, &idle, owner, 0,
                                       __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}
static Hr tex_finish(CpuSurface *s, unsigned owner) {
    return __atomic_compare_exchange_n(&s->mapped, &owner, 0, 0,
                                       __ATOMIC_RELEASE, __ATOMIC_RELAXED) ? 0 : INVALID_CALL;
}
static int tex_access(D3DTexture *t, unsigned mode) {
    if (t->desc.usage == TEX_DYNAMIC) return mode == 4; // WRITE_DISCARD
    if (t->desc.usage != TEX_STAGING || !mode || mode > 3) return 0;
    return (!(mode & MAP_READ) || (t->desc.cpu & TEX_READ)) &&
           (!(mode & MAP_WRITE) || (t->desc.cpu & TEX_WRITE));
}
static Hr tex_dxgi_map(Surface *s, MappedRect *out, unsigned flags) {
    D3DTexture *t = tex_owner(s);
    unsigned mode = flags == (MAP_WRITE | MAP_DISCARD) ? 4 : flags;
    if (!out || flags == MAP_DISCARD || !tex_access(t, mode) ||
        !tex_acquire(t->storage, TEX_DXGI_MAP)) return INVALID_CALL;
    *out = (MappedRect){(int)t->storage->pitch, t->storage->pixels};
    return 0;
}
static Hr tex_dxgi_unmap(Surface *s) {
    return tex_finish(tex_owner(s)->storage, TEX_DXGI_MAP);
}

// Private D2D access to this DLL's render targets. Do not expose CPU map
// permission on DEFAULT resources to callers of IDXGISurface::Map.
int wxe_d3d_backend(Surface *s, unsigned options) {
    if (s->methods != tex_dxgi_methods) return 0;
    D3DTexture *t = tex_owner(s);
    if ((options & 1) && !(t->desc.bind & TEX_RTV)) return -1;
    if (!(options & 2) && !(t->desc.bind & TEX_SRV)) return -1;
    return d3d_uses_gpu(t->device) ? 2 : 1;
}
Hr wxe_d3d_draw(Surface *s, MappedRect *out) {
    CpuSurface *store = tex_owner(s)->storage;
    if (!out) return tex_finish(store, TEX_D2D_MAP);
    if (!tex_acquire(store, TEX_D2D_MAP)) return INVALID_CALL;
    *out = (MappedRect){(int)store->pitch, store->pixels};
    return 0;
}

Hr wxe_d3d_bitmap_write(Surface *s, MappedRect *out) {
    if (s->methods != tex_dxgi_methods || tex_owner(s)->desc.usage != TEX_DEFAULT)
        return INVALID_CALL;
    return wxe_d3d_draw(s, out);
}

static Hr tex_view_query(D3DView *v, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (is_ten(v->texture->device)) {
        static const Guid view = {0xc902b03f,0x60a7,0x49ba,{0x99,0x36,0x2a,0x3a,0xb3,0x7a,0x7e,0x33}};
        if (!matches(iid, &unknown) && !ten_iid(iid, 0) && !matches(iid, &view) &&
            !ten_iid(iid, v->base.methods == tex_srv_methods ? 7 : 8))
            return NO_INTERFACE;
    } else if (!matches(iid, &unknown) && !matches(iid, &tex_child_id) &&
        !matches(iid, &tex_view_id) &&
        !matches(iid, v->base.methods == tex_srv_methods ? &tex_srv_id : &tex_rtv_id))
        return NO_INTERFACE;
    retain(&v->base);
    *out = v;
    return 0;
}
static unsigned tex_view_release(D3DView *v) {
    unsigned refs = __atomic_sub_fetch(&v->base.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        tex_release(v->texture);
        HeapFree(GetProcessHeap(), 0, v);
    }
    return refs;
}
static void tex_view_device(D3DView *v, Object **out) { tex_device(v->texture, out); }
static void tex_view_resource(D3DView *v, D3DTexture **out) {
    if (out) {
        retain(&v->texture->base);
        *out = v->texture;
    }
}
static void tex_view_desc(D3DView *v, D3DViewDesc *out) {
    if (out) *out = (D3DViewDesc){v->texture->desc.format, 4, 0, 0, 0};
}
static const void *const tex_methods[] = {
    tex_query, retain, tex_release, tex_device, read_data, private_data, private_interface,
    tex_type, tex_set_priority, tex_priority, tex_desc
};
static const void *const tex_dxgi_methods[] = {
    tex_dxgi_query, tex_dxgi_retain, tex_dxgi_release, private_data, private_interface,
    read_data, parent, tex_dxgi_device, tex_dxgi_desc, tex_dxgi_map, tex_dxgi_unmap
};
static const void *const tex_view_methods[] = {
    tex_view_query, retain, tex_view_release, tex_view_device, read_data, private_data,
    private_interface, tex_view_resource, tex_view_desc
};

// D3D11_SHADER_RESOURCE_VIEW_DESC has a 16-byte union, unlike the
// smaller render target descriptor. Expose one color mip per resource.
typedef struct { unsigned format, dimension, mip, levels, reserved[2]; } ShaderViewDesc;
static void tex_srv_desc(D3DView *v, ShaderViewDesc *out) {
    if (out) *out = (ShaderViewDesc){v->texture->desc.format, 4, 0, 1, {0, 0}};
}
static const void *const tex_srv_methods[] = {
    tex_view_query, retain, tex_view_release, tex_view_device, read_data, private_data,
    private_interface, tex_view_resource, tex_srv_desc
};

static void tex_upload(CpuSurface *dst, const unsigned char *data, unsigned pitch) {
    for (unsigned y = 0; y < dst->desc.height; ++y)
        __builtin_memcpy(dst->pixels + y * dst->pitch, data + (size_t)y * pitch, dst->desc.width * 4);
}

static Hr d3d_texture(Object *device, const D3DTextureDesc *d, const D3DInitial *initial, void **out) {
    if (out) *out = NULL;
    if (!d || !d->width || !d->height || d->width > 2048 || d->height > 2048 ||
        !d->slices || !d->samples || d->usage > TEX_STAGING ||
        (initial && (!initial->data || initial->pitch < d->width * 4))) return TEX_INVALID;
    if (!dx_color_format(d->format) || d->samples != 1 || d->quality || d->slices != 1 ||
        (d->mips != 1 && (d->mips || d->width > 1 || d->height > 1)) ||
        d->misc || (d->bind & ~(TEX_RTV | TEX_SRV))) return UNSUPPORTED;
    if ((d->cpu & ~(TEX_WRITE | TEX_READ)) || ((d->bind & TEX_RTV) && d->usage != TEX_DEFAULT) ||
        (d->bind && d->usage == TEX_STAGING) ||
        (d->usage <= TEX_IMMUTABLE && d->cpu) ||
        (d->usage == TEX_IMMUTABLE && !initial) ||
        (d->usage == TEX_DYNAMIC && d->cpu != TEX_WRITE) ||
        (d->usage == TEX_STAGING && !d->cpu)) return TEX_INVALID;
    if (!out) return 1; // S_FALSE, descriptor validation without allocation
    SurfaceDesc desc = {d->width, d->height, d->format, 1, 0};
    void *store;
    Hr hr = WxeCreateSoftwareSurface(&desc, &store);
    if (hr) return hr;
    D3DTexture *t = HeapAlloc(GetProcessHeap(), 8, sizeof(*t));
    if (!t) {
        release(store);
        return NO_MEMORY;
    }
    t->base = (Object){is_ten(device) ? tex10_methods : tex_methods, 1};
    t->device = device;
    tex_device_ref(device, 1);
    t->dxgi.methods = tex_dxgi_methods;
    t->storage = store;
    t->desc = *d;
    t->desc.mips = 1;
    t->priority = 0x78000000; // DXGI_RESOURCE_PRIORITY_NORMAL
    if (initial) tex_upload(t->storage, initial->data, initial->pitch);
    *out = t;
    return 0;
}

static int tex_owned(const D3DTexture *t, Object *device) {
    return t && (t->base.methods == tex_methods || t->base.methods == tex10_methods) && t->device == device;
}
static Hr make_texture_view(D3DTexture *t, const void *const *methods, void **out) {
    if (!out) return 1;
    D3DView *v = HeapAlloc(GetProcessHeap(), 0, sizeof(*v));
    if (!v) return NO_MEMORY;
    v->base = (Object){methods, 1};
    v->texture = t;
    retain(&t->base);
    *out = v;
    return 0;
}

static Hr d3d_rtv(Object *device, void *resource, const D3DViewDesc *d, void **out) {
    if (out) *out = NULL;
    D3DTexture *t = resource;
    if (!tex_owned(t, device) || !(t->desc.bind & TEX_RTV) ||
        (d && ((d->format && d->format != t->desc.format) || d->dimension != 4 || d->mip)))
        return TEX_INVALID;
    return make_texture_view(t, tex_view_methods, out);
}
static Hr d3d_srv(Object *device, D3DTexture *t, const ShaderViewDesc *d, void **out) {
    if (out) *out = NULL;
    if (!tex_owned(t, device) || !(t->desc.bind & TEX_SRV) ||
        (d && ((d->format && d->format != t->desc.format) || d->dimension != 4 ||
               d->mip || (d->levels != 1 && d->levels != UINT32_MAX)))) return TEX_INVALID;
    return make_texture_view(t, tex_srv_methods, out);
}

static Hr d3d_map(void *ctx, void *resource, unsigned sub, unsigned mode,
                  unsigned flags, D3DMapped *out) {
    D3DTexture *t = resource;
    if (!out) return TEX_INVALID;
    *out = (D3DMapped){0};
    if (!tex_owned(t, d3d_context_device(ctx)) || sub || !tex_access(t, mode) ||
        (flags && (flags != 0x100000 || mode == 4))) return TEX_INVALID;
    CpuSurface *s = t->storage;
    if (!tex_acquire(s, TEX_D3D_MAP)) return INVALID_CALL;
    *out = (D3DMapped){s->pixels, s->pitch, s->pitch * s->desc.height};
    return 0;
}
static void d3d_unmap(void *ctx, void *resource, unsigned sub) {
    D3DTexture *t = resource;
    if (!sub && tex_owned(t, d3d_context_device(ctx))) tex_finish(t->storage, TEX_D3D_MAP);
}
static void d3d_copy(void *ctx, void *dst, void *src) {
    Object *device = d3d_context_device(ctx);
    D3DTexture *a = dst, *b = src;
    if (a == b || !tex_owned(a, device) || !tex_owned(b, device) ||
        a->desc.usage == TEX_IMMUTABLE || a->desc.width != b->desc.width ||
        dx_linear_format(a->desc.format) != dx_linear_format(b->desc.format) ||
        a->desc.height != b->desc.height || !tex_acquire(b->storage, TEX_RENDER)) return;
    if (tex_acquire(a->storage, TEX_RENDER)) {
        tex_upload(a->storage, b->storage->pixels, b->storage->pitch);
        tex_finish(a->storage, TEX_RENDER);
    }
    tex_finish(b->storage, TEX_RENDER);
}
// Both generations pass a D3D_BOX of unsigned, half-open coordinates.
// Source data starts at the origin of the update, not at the destination
// offset. The depth pitch is unused for a two-dimensional texture.
typedef struct { unsigned left, top, front, right, bottom, back; } TextureBox;
static void d3d_update(void *ctx, D3DTexture *dst, unsigned sub, const TextureBox *box,
                       const unsigned char *src, unsigned pitch, unsigned depth_pitch) {
    (void)depth_pitch;
    if (!src || sub || !tex_owned(dst, d3d_context_device(ctx)) || dst->desc.usage != TEX_DEFAULT)
        return;
    CpuSurface *s = dst->storage;
    TextureBox r = {0, 0, 0, s->desc.width, s->desc.height, 1};
    if (box) r = *box;
    if (r.front || r.back != 1 || r.left >= r.right || r.top >= r.bottom ||
        r.right > s->desc.width || r.bottom > s->desc.height)
        return;
    unsigned bytes = (r.right - r.left) * 4;
    if (pitch < bytes || !tex_acquire(s, TEX_RENDER)) return;
    for (unsigned y = r.top; y < r.bottom; ++y)
        __builtin_memcpy(s->pixels + (size_t)y * s->pitch + r.left * 4,
                         src + (size_t)(y - r.top) * pitch, bytes);
    tex_finish(s, TEX_RENDER);
}

static void d3d_copy_region(void *ctx, D3DTexture *dst, unsigned dst_sub,
                            unsigned x, unsigned y, unsigned z,
                            D3DTexture *src, unsigned src_sub, const TextureBox *box) {
    Object *device = d3d_context_device(ctx);
    if (dst == src || dst_sub || src_sub || z || !tex_owned(dst, device) ||
        !tex_owned(src, device) ||
        dx_linear_format(dst->desc.format) != dx_linear_format(src->desc.format) ||
        dst->desc.usage == TEX_IMMUTABLE)
        return;
    CpuSurface *from = src->storage, *to = dst->storage;
    TextureBox r = {0, 0, 0, from->desc.width, from->desc.height, 1};
    if (box) r = *box;
    if (r.front || r.back != 1 || r.left >= r.right || r.top >= r.bottom ||
        r.right > from->desc.width || r.bottom > from->desc.height ||
        x >= to->desc.width || y >= to->desc.height ||
        r.right - r.left > to->desc.width - x || r.bottom - r.top > to->desc.height - y ||
        !tex_acquire(from, TEX_RENDER))
        return;
    if (tex_acquire(to, TEX_RENDER)) {
        for (unsigned i = 0; i < r.bottom - r.top; ++i)
            __builtin_memcpy(to->pixels + (size_t)(y + i) * to->pitch + x * 4,
                             from->pixels + (size_t)(r.top + i) * from->pitch + r.left * 4,
                             (r.right - r.left) * 4);
        tex_finish(to, TEX_RENDER);
    }
    tex_finish(from, TEX_RENDER);
}

static unsigned tex_unorm(float v) {
    if (!(v > 0)) return 0; // includes NaN
    if (v >= 1) return 255;
    return (unsigned)(v * 255.f + .5f);
}
// Win64 CRT (win32/math.c). Encode once per clear, before GPU or CPU fill.
extern double pow(double, double);
static unsigned tex_rgb(float v, int srgb) {
    if (!srgb || !(v > 0) || v >= 1) return tex_unorm(v);
    double encoded = v <= .0031308 ? 12.92 * v : 1.055 * pow(v, 1.0 / 2.4) - .055;
    return tex_unorm((float)encoded);
}
static void d3d_clear(void *ctx, void *rtv, const float rgba[4]) {
    D3DView *v = rtv;
    Object *device = d3d_context_device(ctx);
    if (!rgba || !v || v->base.methods != tex_view_methods || v->texture->device != device) return;
    CpuSurface *s = v->texture->storage;
    if (!tex_acquire(s, TEX_RENDER)) return;
    unsigned linear = dx_linear_format(s->desc.format);
    int srgb = linear != s->desc.format;
    unsigned low = linear == DX_RGBA8 ? 0 : 2;
    // Clear to opaque X for BGRX. Raw update and copy preserve all bytes.
    unsigned alpha = linear == DX_BGRX8 ? 255 : tex_unorm(rgba[3]);
    uint32_t pixel = (alpha << 24) | (tex_rgb(rgba[2 - low], srgb) << 16) |
                     (tex_rgb(rgba[1], srgb) << 8) | tex_rgb(rgba[low], srgb);
    GFX_COUNT(d3d_uses_gpu(device) ? GS_D3D_CLEAR_GPU : GS_D3D_CLEAR_CPU);
    if (d3d_uses_gpu(device)) {
        // Some adapters accept at most 4 MiB per grid. Include row padding
        // in that budget and keep each rectangle relative to its own buffer.
        unsigned rows = (4u << 20) / s->pitch;
        for (unsigned y = 0; y < s->desc.height; y += rows) {
            unsigned n = s->desc.height - y;
            if (n > rows) n = rows;
            int rect[4] = {0, 0, (int)s->desc.width, (int)n};
            uint32_t *start = (uint32_t *)(s->pixels + y * s->pitch);
            if (WxeGpuFill(start, s->pitch, n, rect, pixel) != 1) {
                d3d_gpu_error(device);
                break;
            }
        }
    } else {
        for (unsigned y = 0; y < s->desc.height; ++y) {
            uint32_t *row = (uint32_t *)(s->pixels + y * s->pitch);
            for (unsigned x = 0; x < s->desc.width; ++x) row[x] = pixel;
        }
    }
    tex_finish(s, TEX_RENDER);
}
