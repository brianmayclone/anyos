// SPDX-License-Identifier: MIT
// Win64 DXGI discovery and offscreen Direct3D resources. Explicit adapter
// enumeration and presentation require additional DXGI interfaces.
#include <stdint.h>
#include <stddef.h>
#include "dxgi_surface.h"

typedef uint32_t Hr;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct {
    const void *const *methods;
    unsigned refs;
} Object;

__declspec(dllimport) uintptr_t GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(uintptr_t, unsigned, size_t);
__declspec(dllimport) int HeapFree(uintptr_t, unsigned, void *);

enum {
    POINTER = 0x80004003, NO_INTERFACE = 0x80004002, NO_MEMORY = 0x8007000e,
    INVALID_CALL = 0x887a0001, NOT_FOUND = 0x887a0002, UNSUPPORTED = 0x887a0004,
};
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static const Guid object = {0xaec22fb8,0x76f3,0x4639,{0x9b,0xe0,0x28,0xeb,0x43,0xa6,0x7a,0x2e}};
static const Guid factory = {0x7b7166ec,0x21c7,0x44ae,{0xb2,0x1a,0xc9,0xae,0x32,0x1a,0xe3,0x69}};
static const Guid factory1 = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
static int matches(const Guid *a, const Guid *b) {
    return !__builtin_memcmp(a, b, sizeof(*a));
}
static unsigned retain(Object *f) {
    return __atomic_add_fetch(&f->refs, 1, __ATOMIC_RELAXED);
}
static void d3d_cleanup(Object *);
static unsigned release(Object *f) {
    unsigned n = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        d3d_cleanup(f);
        HeapFree(GetProcessHeap(), 0, f);
    }
    return n;
}
static Hr query(Object *f, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &object) &&
        !matches(iid, &factory) && !matches(iid, &factory1))
        return NO_INTERFACE;
    retain(f);
    *out = f;
    return 0;
}
static Hr private_data(Object *f, const Guid *id, unsigned size, const void *data) {
    (void)f; (void)id; (void)size; (void)data;
    return UNSUPPORTED;
}
static Hr private_interface(Object *f, const Guid *id, void *data) {
    return private_data(f, id, sizeof(data), data);
}
static Hr read_data(Object *f, const Guid *id, unsigned *size, void *data) {
    (void)f; (void)data;
    if (!size || !id) return INVALID_CALL;
    *size = 0;
    return NOT_FOUND;
}
static Hr parent(Object *f, const Guid *id, void **out) {
    (void)f; (void)id;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return NO_INTERFACE;
}
static Hr enumerate(Object *f, unsigned index, void **out) {
    (void)f; (void)index;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return NOT_FOUND;
}
static Hr associate(Object *f, uintptr_t hwnd, unsigned flags) {
    (void)f; (void)hwnd; (void)flags;
    return UNSUPPORTED;
}
static Hr association(Object *f, uintptr_t *out) {
    (void)f;
    if (!out) return INVALID_CALL;
    *out = 0;
    return 0;
}
static Hr software(Object *f, uintptr_t module, void **out) {
    (void)f; (void)module;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return UNSUPPORTED;
}
static Hr swapchain(Object *, void *, void *, void **);
static int current(Object *f) {
    (void)f;
    return 1; // No hotplug-capable adapter provider in WXE yet.
}
static const void *const methods[] = {
    query, retain, release, private_data, private_interface, read_data, parent,
    enumerate, associate, association, swapchain, software, enumerate, current
};

__declspec(dllexport) Hr CreateDXGIFactory1(const Guid *id, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!id) return INVALID_CALL;
    Object *f = HeapAlloc(GetProcessHeap(), 0, sizeof(*f));
    if (!f) return NO_MEMORY;
    *f = (Object){methods, 1};
    Hr hr = query(f, id, out);
    release(f);
    return hr;
}

// D3D10.1 has its own driver enumeration. Unlike D3D11, HARDWARE is 0,
// SOFTWARE is 3 and the caller requests a single feature level.
__declspec(dllexport) Hr D3D10CreateDevice1(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, unsigned level, unsigned sdk, void **device) {
    enum { HARDWARE = 0, SOFTWARE = 3, WARP = 5, SDK_VERSION = 0x20, KNOWN_FLAGS = 0x6bf };
    if (device) *device = NULL;
    if (!device || sdk != SDK_VERSION || (flags & ~KNOWN_FLAGS) ||
        (driver > SOFTWARE && driver != WARP) || (adapter && driver != HARDWARE) ||
        ((driver == SOFTWARE) != (module != 0)))
        return 0x80070057;
    switch (level) {
    case 0x9100: case 0x9200: case 0x9300: case 0xa000: case 0xa100:
        return UNSUPPORTED;
    default:
        return 0x80070057;
    }
}

// CPU-accessible backing store, also available to standalone D2D targets.
typedef struct {
    Object base;
    SurfaceDesc desc;
    unsigned pitch, mapped;
    unsigned char pixels[];
} CpuSurface;

static const Guid surface_id = {0xcafcb56c,0x6ac3,0x4889,{0xbf,0x47,0x9e,0x23,0xbb,0xd2,0x60,0xec}};
static const Guid subobject_id = {0x3d3e0379,0xf9de,0x4d58,{0xbb,0x6c,0x18,0xd6,0x29,0x92,0xf1,0xa6}};

static Hr surface_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &object) &&
        !matches(iid, &subobject_id) && !matches(iid, &surface_id))
        return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static Hr get_desc(CpuSurface *s, SurfaceDesc *out) {
    if (!out) return INVALID_CALL;
    *out = s->desc;
    return 0;
}
static Hr map(CpuSurface *s, MappedRect *out, unsigned flags) {
    if (!out || (flags != MAP_READ && flags != MAP_WRITE && flags != (MAP_READ | MAP_WRITE) &&
                 flags != (MAP_WRITE | MAP_DISCARD)))
        return INVALID_CALL;
    if (__atomic_exchange_n(&s->mapped, 1, __ATOMIC_ACQUIRE)) return INVALID_CALL;
    out->pitch = (int32_t)s->pitch;
    out->bits = s->pixels;
    return 0;
}
static Hr unmap(CpuSurface *s) {
    return __atomic_exchange_n(&s->mapped, 0, __ATOMIC_RELEASE) ? 0 : INVALID_CALL;
}
static const void *const surface_methods[] = {
    surface_query, retain, release, private_data, private_interface, read_data,
    parent, parent, get_desc, map, unmap
};
__declspec(dllexport) Hr WxeCreateSoftwareSurface(const SurfaceDesc *desc, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!desc || !desc->width || !desc->height || desc->width > 8192 || desc->height > 8192)
        return INVALID_CALL;
    if (desc->format != 87 || desc->samples != 1 || desc->quality)
        return UNSUPPORTED;
    unsigned pitch = (desc->width * 4 + 63) & ~63u;
    CpuSurface *s = HeapAlloc(GetProcessHeap(), 8, sizeof(*s) + (size_t)pitch * desc->height);
    if (!s) return NO_MEMORY;
    s->base = (Object){surface_methods, 1};
    s->desc = *desc;
    s->pitch = pitch;
    *out = s;
    return 0;
}

#include "d3d_device.h"
#include "d3d_swap.h"
