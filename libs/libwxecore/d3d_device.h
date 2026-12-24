// SPDX-License-Identifier: MIT
// Win64 D3D11 immediate device. Both backends use the same resource ABI.
// The context lives inside the device. Each public context reference pins
// the parent, so an application can release its device before its context.
#pragma once
typedef struct Blend Blend;
typedef struct {
    Object base;
    Object immediate;
    Object dxgi;
    Object threading;
    uint64_t thread_lock[5];
    unsigned protected;
    Object *adapter;
    unsigned flags, latency, edge; // edge: largest width and height of a texture
    int gpu;
    unsigned error;
    Blend *blends, *bound;
    unsigned state_lock, sample_mask, topology;
    float factor[4];
} D3DDevice;

static Object *d3d_context_device(void *ctx) {
    return (Object *)((unsigned char *)ctx - offsetof(D3DDevice, immediate));
}
static int d3d_uses_gpu(Object *device) { return ((D3DDevice *)device)->gpu; }
static unsigned d3d_max_edge(Object *device) { return ((D3DDevice *)device)->edge; }
static void d3d_gpu_error(Object *device) {
    __atomic_store_n(&((D3DDevice *)device)->error, 0x887a0020u, __ATOMIC_RELEASE);
}
static Hr device_error(D3DDevice *device) {
    return __atomic_load_n(&device->error, __ATOMIC_ACQUIRE);
}
static const void *const d3d10_device_methods[101], *const tex10_methods[13];
static int is_ten(const Object *dev) { return dev->methods == d3d10_device_methods; }
static int ten_iid(const Guid *iid, unsigned code) {
    const Guid id = {0x9b7e4c00 + code, 0x342c, 0x4106, {0xa1,0x9f,0x4f,0x27,4,0xf6,0x89,0xf0}};
    return matches(iid, &id);
}
#include "d3d_surface.h"

static const Guid d3d_device_id = {0xdb6f6ddb,0xac77,0x4e88,{0x82,0x53,0x81,0x9d,0xf9,0xbb,0xf1,0x40}};
static const Guid d3d_context_id = {0xc0bfa96c,0xe089,0x44fb,{0x8e,0xaf,0x26,0xf8,0x79,0x61,0x90,0xda}};
static const Guid d3d_child_id = {0x1841e5c8,0x16b0,0x489b,{0xbc,0xc8,0x44,0xcf,0xb0,0xd5,0xde,0xae}};

static unsigned ctx_retain(Object *ctx) {
    retain(d3d_context_device(ctx));
    return retain(ctx);
}
static unsigned ctx_release(Object *ctx) {
    unsigned n = __atomic_sub_fetch(&ctx->refs, 1, __ATOMIC_ACQ_REL);
    release(d3d_context_device(ctx));
    return n;
}
static Hr ctx_query(Object *ctx, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid,&unknown) && !matches(iid,&d3d_context_id) && !matches(iid,&d3d_child_id))
        return NO_INTERFACE;
    ctx_retain(ctx);
    *out = ctx;
    return 0;
}
static Hr device_query(Object *dev, const Guid *iid, void **out);
#include "d3d_adapter.h"

static Hr device_query(Object *dev, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (matches(iid, &unknown) || (is_ten(dev)
        ? ten_iid(iid, 0x0f) || ten_iid(iid, 0x8f)
        : matches(iid, &d3d_device_id))) *out = dev;
    else if (is_ten(dev) && ten_iid(iid, 0x200))
        *out = &((D3DDevice *)dev)->threading;
    else if (matches(iid, &dx_device_id) || matches(iid, &object) ||
             (!is_ten(dev) && (matches(iid, &dx_device1) || matches(iid, &dx_device2) ||
                               matches(iid, &dx_device3))))
        *out = &((D3DDevice *)dev)->dxgi;
    else return NO_INTERFACE;
    retain(dev);
    return 0;
}
static void ctx_device(Object *ctx, Object **out) {
    if (out) {
        *out = d3d_context_device(ctx);
        retain(*out);
    }
}
static void device_context(D3DDevice *dev, Object **out) {
    if (out) {
        ctx_retain(&dev->immediate);
        *out = &dev->immediate;
    }
}
static Hr device_format(Object *dev, unsigned format, unsigned *out) {
    (void)dev;
    if (!out) return 0x80070057;
    // TEXTURE2D, RENDER_TARGET and CPU_LOCKABLE. No shaders or blending.
    *out = dx_color_format(format) ? 0x24020 : 0;
    return 0;
}
static Hr device_samples(Object *dev, unsigned format, unsigned samples, unsigned *out) {
    (void)dev;
    if (!out || !samples || samples > 32) return 0x80070057;
    *out = dx_color_format(format) && samples == 1;
    return 0;
}
static unsigned device_level(Object *dev) { (void)dev; return 0x9100; }
static unsigned device_flags(D3DDevice *dev) { return dev->flags; }
static unsigned d3d_zero(Object *o) { (void)o; return 0; }
static Hr d3d_unsupported(Object *o, ...) { (void)o; return 0x80004001; }
static Hr d3d_feature(Object *o, unsigned feature, void *data, unsigned size) {
    (void)o; (void)feature; (void)data; (void)size;
    return 0x80070057;
}
static const void *const d3d_device_methods[43];
#include "d3d_blend.h"

// Unsupported slots are callable through the unified Win64 ABI. Resource
// creation and feature requests must fail until their backend exists.
static const void *const d3d_device_methods[43] = {
    device_query, retain, release, [3 ... 4] = d3d_unsupported,
    [5] = d3d_texture, [6] = d3d_unsupported, [7] = d3d_srv,
    [8] = d3d_unsupported, [9] = d3d_rtv,
    [10 ... 19] = d3d_unsupported, [20] = make_blend, [21 ... 28] = d3d_unsupported,
    [29] = device_format, [30] = device_samples,
    [31 ... 32] = d3d_unsupported, [33] = d3d_feature, [34] = read_data,
    [35] = private_data, [36] = private_interface, [37] = device_level,
    [38] = device_flags, [39] = device_error, [40] = device_context,
    [41] = d3d_unsupported, [42] = d3d_zero
};
static const void *const d3d_context_methods[115] = {
    ctx_query, ctx_retain, ctx_release, ctx_device, read_data, private_data, private_interface,
    [7 ... 13] = d3d_unsupported, [14] = d3d_map, [15] = d3d_unmap,
    [16 ... 23] = d3d_unsupported, [24] = set_topology, [25 ... 34] = d3d_unsupported,
    [35] = set_blend, [36 ... 45] = d3d_unsupported, [46] = d3d_copy_region,
    [47] = d3d_copy,
    [48] = d3d_update, [49] = d3d_unsupported, [50] = d3d_clear,
    [51 ... 82] = d3d_unsupported, [83] = get_topology, [84 ... 90] = d3d_unsupported,
    [91] = get_blend, [92 ... 109] = d3d_unsupported,
    [110] = clear_state, [111 ... 113] = d3d_zero, [114] = d3d_unsupported
};

int d3d_gpu_available(void) {
    // Exercise submission and readback through the active kernel adapter.
    const int rect[4] = {0, 0, 1, 1};
    uint32_t pixel = 0;
    return WxeGpuFill(&pixel, 4, 1, rect, 0xff3569ac) == 1 && pixel == 0xff3569ac;
}

#include "d3d_real.h"

// BUILTIN: the caller needs a device of this library, whose pixels it can reach.
static Hr d3d_create(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, const unsigned *levels, unsigned count, unsigned sdk,
    void **device, unsigned *selected, void **context, int builtin) {
    GFX_COUNT(GS_D3D11_CREATE);
    if (device) *device = NULL;
    if (context) *context = NULL;
    if (selected) *selected = 0;
    if (sdk != 7 || (!device && !selected && !context) || (!levels != !count) ||
        driver > 5 || (adapter && driver != 0) || (!adapter && driver == 0) ||
        ((driver == 4) != (module != 0)))
        return 0x80070057;
    if (adapter) {
        if (((Object *)adapter)->methods != dx_adapter_methods) return UNSUPPORTED;
        if (((DxBackend *)adapter)->venus) return UNSUPPORTED;
        driver = ((DxBackend *)adapter)->gpu ? 1 : 5;
    } else if (driver != 1 && driver != 5) return UNSUPPORTED;
    if (flags & 2) return 0x887a002d; // SDK component missing
    CreateDevice *real = builtin || !real_wanted(levels, count) ? NULL : real_provider();
    if (real) {
        // Its IDXGIDevice returns this adapter, and through it this factory.
        Hr hr = real(adapter ? adapter : &dx_backends[0].adapter, 0, 0, flags, levels, count, sdk,
                     device, selected, context);
        if (!(hr >> 31)) return hr;
    }
    if (flags & ~0xa9u) return UNSUPPORTED;
    int compatible = !levels;
    for (unsigned i = 0; i < count; ++i)
        if (levels[i] == 0x9100) compatible = 1;
    if (!compatible || (driver == 1 && !d3d_gpu_available())) return UNSUPPORTED;
    if (device || context) {
        D3DDevice *d = HeapAlloc(GetProcessHeap(), 8, sizeof(*d));
        if (!d) return NO_MEMORY;
        d->base = (Object){d3d_device_methods, 1};
        d->immediate = (Object){d3d_context_methods, 0};
        d->dxgi.methods = dx_device_methods;
        clear_state(&d->immediate);
        d->latency = 3;
        d->edge = 2048;
        d->flags = flags;
        d->gpu = driver == 1;
        GFX_COUNT(d->gpu ? GS_D3D_DEVICE_GPU : GS_D3D_DEVICE_CPU);
        d->adapter = adapter ? adapter : &dx_backends[d->gpu].adapter;
        dx_adapter_retain(d->adapter);
        if (context) {
            ctx_retain(&d->immediate);
            *context = &d->immediate;
        }
        if (device) *device = d;
        else release(&d->base);
    }
    if (selected) *selected = 0x9100;
    return 0;
}
__declspec(dllexport) Hr D3D11CreateDevice(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, const unsigned *levels, unsigned count, unsigned sdk,
    void **device, unsigned *selected, void **context) {
    return d3d_create(adapter, driver, module, flags, levels, count, sdk, device, selected, context, 0);
}
// The software device on which Direct2D keeps bitmaps of its own.
Hr wxe_builtin_device(void **device) {
    return d3d_create(NULL, 5, 0, 0x20, NULL, 0, 7, device, NULL, NULL, 1);
}
