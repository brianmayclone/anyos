// SPDX-License-Identifier: MIT
// ID3D11Device: creation, capabilities and lifetime.
#include "card.h"
#include "device.h"
#include "adapter.h"
#include "context.h"
#include "cpu_surface.h"
#include "device10.h"
#include "dxgi_device.h"
#include "provider.h"
#include "state.h"
#include "texture.h"
#include "view.h"
#include "../graphics_stats.h"

const Guid d3d_device_id = {0xdb6f6ddb,0xac77,0x4e88,{0x82,0x53,0x81,0x9d,0xf9,0xbb,0xf1,0x40}};
const Guid d3d_child_id = {0x1841e5c8,0x16b0,0x489b,{0xbc,0xc8,0x44,0xcf,0xb0,0xd5,0xde,0xae}};

Object *d3d_context_device(void *ctx) {
    return (Object *)((unsigned char *)ctx - offsetof(D3DDevice, immediate));
}
int d3d_uses_gpu(Object *device) { return ((D3DDevice *)device)->gpu; }
unsigned d3d_max_edge(Object *device) { return ((D3DDevice *)device)->edge; }
void d3d_gpu_error(Object *device) {
    __atomic_store_n(&((D3DDevice *)device)->error, 0x887a0020u, __ATOMIC_RELEASE);
}
Hr device_error(D3DDevice *device) {
    return __atomic_load_n(&device->error, __ATOMIC_ACQUIRE);
}
int is_ten(const Object *dev) { return dev->methods == d3d10_device_methods; }
int ten_iid(const Guid *iid, unsigned code) {
    const Guid id = {0x9b7e4c00 + code, 0x342c, 0x4106, {0xa1,0x9f,0x4f,0x27,4,0xf6,0x89,0xf0}};
    return guid_equal(iid, &id);
}

Hr device_query(Object *dev, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (guid_equal(iid, &iid_unknown) || (is_ten(dev)
        ? ten_iid(iid, 0x0f) || ten_iid(iid, 0x8f)
        : guid_equal(iid, &d3d_device_id))) *out = dev;
    else if (is_ten(dev) && ten_iid(iid, 0x200))
        *out = &((D3DDevice *)dev)->threading;
    else if (guid_equal(iid, &dx_device_id) || guid_equal(iid, &iid_dxgi_object) ||
             (!is_ten(dev) && (guid_equal(iid, &dx_device1) || guid_equal(iid, &dx_device2) ||
                               guid_equal(iid, &dx_device3))))
        *out = &((D3DDevice *)dev)->dxgi;
    else return NO_INTERFACE;
    com_retain(dev);
    return 0;
}
static void device_context(D3DDevice *dev, Object **out) {
    if (out) {
        ctx_retain(&dev->immediate);
        *out = &dev->immediate;
    }
}
Hr device_format(Object *dev, unsigned format, unsigned *out) {
    (void)dev;
    if (!out) return 0x80070057;
    // TEXTURE2D, RENDER_TARGET and CPU_LOCKABLE. No shaders or blending.
    *out = dx_color_format(format) ? 0x24020 : 0;
    return 0;
}
Hr device_samples(Object *dev, unsigned format, unsigned samples, unsigned *out) {
    (void)dev;
    if (!out || !samples || samples > 32) return 0x80070057;
    *out = dx_color_format(format) && samples == 1;
    return 0;
}
unsigned device_level(Object *dev) { (void)dev; return 0x9100; }
unsigned device_flags(D3DDevice *dev) { return dev->flags; }
static Hr d3d_feature(Object *o, unsigned feature, void *data, unsigned size) {
    (void)o; (void)feature; (void)data; (void)size;
    return 0x80070057;
}
void d3d_cleanup(Object *o) {
    if (o->methods != d3d_device_methods && !is_ten(o)) return;
    D3DDevice *d = (D3DDevice *)o;
    if (d->bound) blend_drop_locked(d->bound);
    dx_adapter_release(d->adapter);
}

// Unsupported slots are callable through the unified Win64 ABI. Resource
// creation and feature requests must fail until their backend exists.
const void *const d3d_device_methods[43] = {
    device_query, com_retain, com_release, [3 ... 4] = com_unsupported,
    [5] = d3d_texture, [6] = com_unsupported, [7] = d3d_srv,
    [8] = com_unsupported, [9] = d3d_rtv,
    [10 ... 19] = com_unsupported, [20] = make_blend, [21 ... 28] = com_unsupported,
    [29] = device_format, [30] = device_samples,
    [31 ... 32] = com_unsupported, [33] = d3d_feature, [34] = com_get_data,
    [35] = com_set_data, [36] = com_set_interface, [37] = device_level,
    [38] = device_flags, [39] = device_error, [40] = device_context,
    [41] = com_unsupported, [42] = com_zero
};

int d3d_gpu_available(void) {
    // Exercise submission and readback through the active kernel adapter.
    const int rect[4] = {0, 0, 1, 1};
    uint32_t pixel = 0;
    return WxeGpuFill(&pixel, 4, 1, rect, 0xff3569ac) == 1 && pixel == 0xff3569ac;
}

// BUILTIN: the caller needs a device of this library, whose pixels it can reach.
Hr d3d_create(void *adapter, unsigned driver, uintptr_t module,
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
        driver = ((DxBackend *)adapter)->gpu ? 1 : 5;
    } else if (driver != 1 && driver != 5) return UNSUPPORTED;
    if (flags & 2) return 0x887a002d; // SDK component missing
    CreateDevice *real = builtin || !real_wanted(levels, count) ? NULL : real_provider();
    if (real) {
        int card = WxeVulkanCard();
        if (card) card_find();
        // Its IDXGIDevice returns this adapter, and through it this factory.
        Hr hr = real(adapter ? adapter : card_adapter(), 0, 0, flags, levels, count, sdk,
                     device, selected, context);
        // A card without everything that Direct3D 11 needs. Later devices of
        // this program then stay on the processor as well.
        if (hr >> 31 && card) {
            card_use(0);
            hr = real(adapter ? adapter : card_adapter(), 0, 0, flags, levels, count, sdk,
                      device, selected, context);
            if (hr >> 31) card_use(1);
        }
        if (!(hr >> 31)) return hr;
    }
    if (adapter && ((DxBackend *)adapter)->venus) return UNSUPPORTED;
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
        else com_release(&d->base);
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
