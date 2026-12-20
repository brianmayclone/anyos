// SPDX-License-Identifier: MIT
// D3D10.1 has no public immediate context. Commands operate on the device
// and texture directly, with the same synchronization and storage as D3D11.
#pragma once

__declspec(dllimport) void EnterCriticalSection(void *);
__declspec(dllimport) void LeaveCriticalSection(void *);

// ID3D10Multithread has the device's COM identity and lifetime. Explicit
// Enter/Leave can enclose calls which acquire the same recursive lock.
static D3DDevice *ten_owner(Object *mt) {
    return (D3DDevice *)((unsigned char *)mt - offsetof(D3DDevice, threading));
}
static Hr ten_query(Object *mt, const Guid *iid, void **out) {
    return device_query(&ten_owner(mt)->base, iid, out);
}
static unsigned ten_retain(Object *mt) { return retain(&ten_owner(mt)->base); }
static unsigned ten_release(Object *mt) { return release(&ten_owner(mt)->base); }
static void ten_enter(Object *mt) { EnterCriticalSection(ten_owner(mt)->thread_lock); }
static void ten_leave(Object *mt) { LeaveCriticalSection(ten_owner(mt)->thread_lock); }
static unsigned ten_protect(Object *mt, int value) {
    return __atomic_exchange_n(&ten_owner(mt)->protected, !!value, __ATOMIC_ACQ_REL);
}
static unsigned ten_protected(Object *mt) {
    return __atomic_load_n(&ten_owner(mt)->protected, __ATOMIC_ACQUIRE);
}
static const void *const ten_thread_methods[] = {
    ten_query, ten_retain, ten_release, ten_enter, ten_leave, ten_protect, ten_protected
};
static Object *ten_begin(D3DDevice *dev) {
    if (!ten_protected(&dev->threading)) return NULL;
    ten_enter(&dev->threading);
    return &dev->threading;
}
static void ten_end(Object **mt) { if (*mt) ten_leave(*mt); }
#define TEN_GUARD(d) Object *guard __attribute__((cleanup(ten_end))) = ten_begin(d)


typedef struct { void *data; unsigned pitch; } TenMapped;
static Hr ten_map(D3DTexture *t, unsigned sub, unsigned mode, unsigned flags, TenMapped *out) {
    D3DDevice *dev = (D3DDevice *)t->device;
    TEN_GUARD(dev);
    if (!out && !(dev->flags & 0x10)) return TEX_INVALID;
    D3DMapped mapped;
    Hr result = d3d_map(&dev->immediate, t, sub, mode, flags, &mapped);
    if (out) *out = (TenMapped){mapped.data, mapped.pitch};
    return result;
}
static void ten_unmap(D3DTexture *t, unsigned sub) {
    TEN_GUARD((D3DDevice *)t->device);
    d3d_unmap(&((D3DDevice *)t->device)->immediate, t, sub);
}
static const void *const tex10_methods[13] = {
    tex_query, retain, tex_release, tex_device, read_data, private_data, private_interface,
    tex_type, tex_set_priority, tex_priority, ten_map, ten_unmap, tex_desc
};

static void ten_clear(D3DDevice *d, void *target, const float rgba[4]) {
    TEN_GUARD(d);
    d3d_clear(&d->immediate, target, rgba);
}
static void ten_copy(D3DDevice *d, void *dst, void *src) {
    TEN_GUARD(d);
    d3d_copy(&d->immediate, dst, src);
}
static void ten_copy_region(D3DDevice *d, D3DTexture *dst, unsigned dst_sub,
                            unsigned x, unsigned y, unsigned z,
                            D3DTexture *src, unsigned src_sub, const TextureBox *box) {
    TEN_GUARD(d);
    d3d_copy_region(&d->immediate, dst, dst_sub, x, y, z, src, src_sub, box);
}
static void ten_update(D3DDevice *d, D3DTexture *dst, unsigned sub, const TextureBox *box,
                       const unsigned char *src, unsigned pitch, unsigned depth_pitch) {
    TEN_GUARD(d);
    d3d_update(&d->immediate, dst, sub, box, src, pitch, depth_pitch);
}
static void ten_reset(D3DDevice *d) { TEN_GUARD(d); clear_state(&d->immediate); }
static void ten_topology(D3DDevice *d, unsigned value) { TEN_GUARD(d); set_topology(&d->immediate, value); }
static void ten_read_topology(D3DDevice *d, unsigned *out) { TEN_GUARD(d); get_topology(&d->immediate, out); }

static const void *const d3d10_device_methods[101] = {
    device_query, retain, release, [3 ... 17] = d3d_unsupported,
    [18] = ten_topology, [19 ... 31] = d3d_unsupported, [32] = ten_copy_region,
    [33] = ten_copy, [34] = ten_update, [35] = ten_clear,
    [36 ... 49] = d3d_unsupported, [50] = ten_read_topology,
    [51 ... 62] = d3d_unsupported, [63] = device_error,
    [64 ... 65] = d3d_unsupported, [66] = read_data,
    [67] = private_data, [68] = private_interface, [69] = ten_reset, [70] = d3d_zero,
    [71 ... 72] = d3d_unsupported, [73] = d3d_texture, [74] = d3d_unsupported,
    [75] = d3d_srv, [76] = d3d_rtv, [77 ... 89] = d3d_unsupported,
    [90] = device_format, [91] = device_samples, [92 ... 93] = d3d_unsupported,
    [94] = device_flags, [95 ... 99] = d3d_unsupported, [100] = device_level
};

// D3D10.1 has its own driver enumeration. Unlike D3D11, HARDWARE is 0,
// SOFTWARE is 3 and the caller requests a single feature level.
__declspec(dllexport) Hr D3D10CreateDevice1(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, unsigned level, unsigned sdk, void **device) {
    GFX_COUNT(GS_D3D10_CREATE);
    enum { HARDWARE = 0, SOFTWARE = 3, WARP = 5, SDK_VERSION = 0x20, KNOWN_FLAGS = 0x6bf };
    if (device) *device = NULL;
    if (!device || sdk != SDK_VERSION || (flags & ~KNOWN_FLAGS) ||
        (driver > SOFTWARE && driver != WARP) || (adapter && driver != HARDWARE) ||
        ((driver == SOFTWARE) != (module != 0)))
        return 0x80070057;
    switch (level) {
    case 0x9100: break;
    case 0x9200: case 0x9300: case 0xa000: case 0xa100:
        return UNSUPPORTED;
    default:
        return 0x80070057;
    }
    if (driver != HARDWARE && driver != WARP) return UNSUPPORTED;
    unsigned backend = driver == HARDWARE ? (adapter ? 0 : 1) : 5;
    // ALLOW_NULL_FROM_MAP is specific to the 10.x texture mapping entry point.
    Hr result = D3D11CreateDevice(adapter, backend, 0, flags & ~0x10u, &level, 1, 7,
                                  device, NULL, NULL);
    if (!result) {
        D3DDevice *d = *device;
        d->base.methods = d3d10_device_methods;
        d->flags = flags;
        d->threading.methods = ten_thread_methods;
        d->protected = !(flags & 1);
        d->thread_lock[1] = UINT32_MAX;
    }
    return result;
}
