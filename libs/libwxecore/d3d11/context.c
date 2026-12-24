// SPDX-License-Identifier: MIT
// The immediate context: mapping, copies and clears. Drawing needs shaders,
// which only a device of the provider has.
#include "context.h"
#include "cpu_surface.h"
#include "state.h"
#include "view.h"
#include "../graphics_stats.h"

static const Guid d3d_context_id = {0xc0bfa96c,0xe089,0x44fb,{0x8e,0xaf,0x26,0xf8,0x79,0x61,0x90,0xda}};

unsigned ctx_retain(Object *ctx) {
    com_retain(d3d_context_device(ctx));
    return com_retain(ctx);
}
static unsigned ctx_release(Object *ctx) {
    unsigned n = __atomic_sub_fetch(&ctx->refs, 1, __ATOMIC_ACQ_REL);
    com_release(d3d_context_device(ctx));
    return n;
}
static Hr ctx_query(Object *ctx, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!guid_equal(iid,&iid_unknown) && !guid_equal(iid,&d3d_context_id) && !guid_equal(iid,&d3d_child_id))
        return NO_INTERFACE;
    ctx_retain(ctx);
    *out = ctx;
    return 0;
}
static void ctx_device(Object *ctx, Object **out) {
    if (out) {
        *out = d3d_context_device(ctx);
        com_retain(*out);
    }
}

Hr d3d_map(void *ctx, void *resource, unsigned sub, unsigned mode,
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
void d3d_unmap(void *ctx, void *resource, unsigned sub) {
    D3DTexture *t = resource;
    if (!sub && tex_owned(t, d3d_context_device(ctx))) tex_finish(t->storage, TEX_D3D_MAP);
}
void d3d_copy(void *ctx, void *dst, void *src) {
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
void d3d_update(void *ctx, D3DTexture *dst, unsigned sub, const TextureBox *box,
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

void d3d_copy_region(void *ctx, D3DTexture *dst, unsigned dst_sub,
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
void d3d_clear(void *ctx, void *rtv, const float rgba[4]) {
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

const void *const d3d_context_methods[115] = {
    ctx_query, ctx_retain, ctx_release, ctx_device, com_get_data, com_set_data, com_set_interface,
    [7 ... 13] = com_unsupported, [14] = d3d_map, [15] = d3d_unmap,
    [16 ... 23] = com_unsupported, [24] = set_topology, [25 ... 34] = com_unsupported,
    [35] = set_blend, [36 ... 45] = com_unsupported, [46] = d3d_copy_region,
    [47] = d3d_copy,
    [48] = d3d_update, [49] = com_unsupported, [50] = d3d_clear,
    [51 ... 82] = com_unsupported, [83] = get_topology, [84 ... 90] = com_unsupported,
    [91] = get_blend, [92 ... 109] = com_unsupported,
    [110] = clear_state, [111 ... 113] = com_zero, [114] = com_unsupported
};
