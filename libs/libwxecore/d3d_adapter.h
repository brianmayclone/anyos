// SPDX-License-Identifier: MIT
// DXGI discovery for WXE offscreen renderers and active Vulkan adapters.
// Venus discovery does not imply a Direct3D backend on that device.
#pragma once

// IDXGIFactory2 to IDXGIFactory5. No stereo display, no shared resources and no occlusion
// notifications. An application then has to present without them.
static Hr d3d_unsupported(Object *, ...);
static int factory_stereo(Object *);
static void factory_ignore(Object *, unsigned);
static Hr swap_for_window(), swap_for_composition();
static unsigned factory_flags(Object *);
static Hr factory_by_luid(Object *, uint64_t, const Guid *, void **);
static Hr factory_warp(Object *, const Guid *, void **);
static Hr factory_feature(Object *, unsigned, void *, unsigned);
#define FACTORY2_METHODS factory_stereo, swap_for_window, d3d_unsupported, d3d_unsupported, \
    d3d_unsupported, d3d_unsupported, factory_ignore, d3d_unsupported, d3d_unsupported, \
    factory_ignore, swap_for_composition, factory_flags, factory_by_luid, factory_warp, factory_feature

static const Guid dx_device1 = {0x77db970f,0x6276,0x48ba,{0xba,0x28,7,1,0x43,0xb4,0x39,0x2c}};
static const Guid dx_device2 = {0x05008617,0xfbfd,0x4051,{0xa7,0x90,0x14,0x48,0x84,0xb4,0xf6,0xa9}};
static const Guid dx_device3 = {0x6007896c,0x3244,0x4afd,{0xbf,0x18,0xa6,0xd3,0xbe,0xda,0x50,0x23}};
static const Guid dx_device_id = {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}};
static const Guid dx_adapter_id = {0x2411e7e1,0x12ac,0x4ccf,{0xbd,0x14,0x97,0x98,0xe8,0x53,0x4d,0xc0}};
static const Guid dx_adapter1_id = {0x29038f61,0x3839,0x4626,{0x91,0xfd,0x08,0x68,0x79,0x01,0x1a,0x05}};

typedef struct {
    uint16_t name[128];
    unsigned vendor, device, subsystem, revision;
    size_t video, system, shared;
    uint64_t luid;
} AdapterDesc;
typedef struct { AdapterDesc desc; unsigned flags; } AdapterDesc1;
_Static_assert(sizeof(AdapterDesc) == 304 && sizeof(AdapterDesc1) == 312 &&
               offsetof(AdapterDesc1, flags) == 304, "DXGI Win64 adapter layout");

// An application can outlive its device with either the factory or adapter
// retained. Keep their immutable topology in the DLL, with independent COM
// identities and counts. No retained device and no circular parent ownership.
typedef struct {
    Object adapter, factory;
    int gpu;
    Object *parent;
    const AdapterDesc *venus;
} DxBackend;
static const void *const dx_adapter_methods[11];
static const void *const dx_factory_methods[29];
static DxBackend dx_backends[] = {
    {{dx_adapter_methods, 0}, {dx_factory_methods, 0}, 0},
    {{dx_adapter_methods, 0}, {dx_factory_methods, 0}, 1},
};
static unsigned dx_backend_release(Object *o) {
    return __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
}
// A directly created factory embeds a snapshot of the usable adapters.
// Each outstanding adapter reference pins its factory. The factory owns no
// adapter references, so releasing the final adapter can free both objects.
static unsigned dx_adapter_retain(Object *o) {
    Object *parent = ((DxBackend *)o)->parent;
    if (parent) retain(parent);
    return retain(o);
}
static unsigned dx_adapter_release(Object *o) {
    Object *parent = ((DxBackend *)o)->parent;
    unsigned n = dx_backend_release(o);
    if (parent) release(parent);
    return n;
}
static Object *dx_factory_of(DxBackend *backend) {
    return backend->parent ? backend->parent : &backend->factory;
}
static Hr dx_adapter_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!matches(iid, &unknown) && !matches(iid, &object) &&
        !matches(iid, &dx_adapter_id) && !matches(iid, &dx_adapter1_id)) return NO_INTERFACE;
    dx_adapter_retain(o);
    *out = o;
    return 0;
}
static Hr dx_adapter_parent(DxBackend *backend, const Guid *iid, void **out) {
    return query(dx_factory_of(backend), iid, out);
}
static Hr dx_adapter_desc(DxBackend *backend, AdapterDesc *out) {
    if (!out) return INVALID_CALL;
    if (backend->venus) {
        *out = *backend->venus;
        return 0;
    }
    *out = (AdapterDesc){0};
    const char *name = backend->gpu ? "anyOS WXE GPU compute" : "anyOS WXE software renderer";
    for (unsigned i = 0; name[i]; ++i) out->name[i] = (uint16_t)name[i];
    // Stable identifiers for the logical WXE adapters, independent of the
    // process address space. Do not copy the host's physical adapter IDs.
    out->luid = 0x5758450000000001ull + backend->gpu;
    return 0;
}
static Hr dx_adapter_desc1(DxBackend *backend, AdapterDesc1 *out) {
    if (!out) return INVALID_CALL;
    out->flags = backend->gpu ? 0 : 2; // DXGI_ADAPTER_FLAG_SOFTWARE
    return dx_adapter_desc(backend, &out->desc);
}
static Hr dx_driver_support(Object *o, const Guid *id, uint64_t *version) {
    (void)o;
    if (version) *version = 0;
    // Programs ask with IDXGIDevice for the version of the display driver.
    if (!id || !matches(id, &dx_device_id)) return UNSUPPORTED;
    if (version) *version = 1ull << 48;
    return 0;
}
static Hr dx_factory_enum(Object *f, unsigned index, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index) return NOT_FOUND;
    DxBackend *backend = (DxBackend *)((char *)f - offsetof(DxBackend, factory));
    return dx_adapter_query(&backend->adapter, &dx_adapter_id, out);
}
static const void *const dx_adapter_methods[] = {
    dx_adapter_query, dx_adapter_retain, dx_adapter_release, private_data, private_interface,
    read_data, dx_adapter_parent, enumerate, dx_adapter_desc, dx_driver_support, dx_adapter_desc1
};
static const void *const dx_factory_methods[] = {
    query, retain, dx_backend_release, private_data, private_interface, read_data, parent,
    dx_factory_enum, associate, association, swapchain, software, dx_factory_enum, current,
    FACTORY2_METHODS
};

// A process may use several Venus instances on the same virtual GPU.
// Keep immutable snapshots, even after the registering ICD has unloaded.
// No host adapter handles, pointers into the ICD or process IDs are exposed.
enum { VENUS_SLOTS = 8 };
static struct {
    unsigned state;
    AdapterDesc desc;
} venus_adapters[VENUS_SLOTS];

__declspec(dllexport) uint64_t WxeVenusAdapter(unsigned index, unsigned vendor,
    unsigned device, const char *name, uint64_t local_bytes) {
    if (index >= VENUS_SLOTS || !name || !*name) return 0;
    AdapterDesc *desc = &venus_adapters[index].desc;
    unsigned *state = &venus_adapters[index].state;
    unsigned empty = 0;
    if (__atomic_compare_exchange_n(state, &empty, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        for (unsigned i = 0; i < 127 && name[i]; ++i)
            desc->name[i] = (unsigned char)name[i];
        desc->vendor = vendor;
        desc->device = device;
        desc->video = local_bytes;
        // The ordinal is local to the same virtual display's enumeration.
        desc->luid = 0x5758455600000001ull + index;
        __atomic_store_n(state, 2, __ATOMIC_RELEASE);
    } else {
        while (__atomic_load_n(state, __ATOMIC_ACQUIRE) == 1) __builtin_ia32_pause();
    }
    if (desc->vendor != vendor || desc->device != device) return 0;
    return desc->luid;
}

typedef struct {
    Object base;
    unsigned count;
    DxBackend adapters[2 + VENUS_SLOTS];
} AdapterList;
static Hr list_adapter(AdapterList *list, unsigned index, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index >= list->count) return NOT_FOUND;
    return dx_adapter_query(&list->adapters[index].adapter,&dx_adapter1_id,out);
}
static const void *const list_methods[] = {
    query, retain, release, private_data, private_interface, read_data, parent,
    list_adapter, associate, association, swapchain, software, list_adapter, current,
    FACTORY2_METHODS
};
static unsigned factory_flags(Object *f) { (void)f; return 0; }
// Walk the adapters of either kind of factory.
static Hr factory_pick(Object *f, int warp, uint64_t luid, const Guid *iid, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    for (unsigned i = 0;; ++i) {
        void *adapter = NULL;
        Hr hr = ((Hr (*)(Object *, unsigned, void **))f->methods[12])(f,i,&adapter);
        if (hr) return hr;
        AdapterDesc1 desc;
        dx_adapter_desc1(adapter,&desc);
        int found = warp ? (desc.flags & 2) != 0 : desc.desc.luid == luid;
        if (found) hr = dx_adapter_query(adapter,iid,out);
        dx_adapter_release(adapter);
        if (found) return hr;
    }
}
static Hr factory_by_luid(Object *f, uint64_t luid, const Guid *iid, void **out) {
    return factory_pick(f,0,luid,iid,out);
}
static Hr factory_warp(Object *f, const Guid *iid, void **out) {
    return factory_pick(f,1,0,iid,out);
}
static Hr factory_feature(Object *f, unsigned feature, void *data, unsigned bytes) {
    (void)f;
    // DXGI_FEATURE_PRESENT_ALLOW_TEARING: frames always go through the compositor.
    if (feature || !data || bytes != sizeof(int)) return INVALID_CALL;
    *(int *)data = 0;
    return 0;
}
int d3d_gpu_available(void);
// Use the first registered adapter in the same order as EnumAdapters1.
uint64_t wxe_display_luid(void) {
    for (unsigned i = 0; i < VENUS_SLOTS; ++i)
        if (__atomic_load_n(&venus_adapters[i].state, __ATOMIC_ACQUIRE) == 2)
            return venus_adapters[i].desc.luid;
    AdapterDesc desc;
    dx_adapter_desc(&dx_backends[d3d_gpu_available() ? 1 : 0], &desc);
    return desc.luid;
}
__declspec(dllexport) Hr CreateDXGIFactory1(const Guid *id, void **out) {
    GFX_COUNT(GS_DXGI_FACTORY);
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!id) return INVALID_CALL;
    AdapterList *list = HeapAlloc(GetProcessHeap(),8,sizeof *list);
    if (!list) return NO_MEMORY;
    list->base = (Object){list_methods,1};
    Hr hr = query(&list->base,id,out);
    if (!hr) {
        for (unsigned i = 0; i < VENUS_SLOTS; ++i) {
            if (__atomic_load_n(&venus_adapters[i].state, __ATOMIC_ACQUIRE) != 2) continue;
            DxBackend *b = list->adapters + list->count++;
            b->venus = &venus_adapters[i].desc;
        }
        list->count += d3d_gpu_available() ? 2 : 1;
        for (unsigned i = 0; i < list->count; ++i) {
            DxBackend *b = list->adapters+i;
            b->adapter.methods = dx_adapter_methods;
            b->gpu = i+1 < list->count;
            b->parent = &list->base;
        }
    }
    release(&list->base);
    return hr;
}

// IDXGIDevice is a tear-off of ID3D11Device. Both sides return the original
// ID3D11Device pointer for IUnknown and share its one lifetime.
static D3DDevice *dx_owner(Object *dx) {
    return (D3DDevice *)((char *)dx - offsetof(D3DDevice, dxgi));
}
static Hr dx_device_query(Object *dx, const Guid *iid, void **out) {
    return device_query(&dx_owner(dx)->base, iid, out);
}
static unsigned dx_device_retain(Object *dx) { return retain(&dx_owner(dx)->base); }
static unsigned dx_device_release(Object *dx) { return release(&dx_owner(dx)->base); }
static Hr dx_device_parent(Object *dx, const Guid *iid, void **out) {
    return dx_adapter_query(dx_owner(dx)->adapter, iid, out);
}
static Hr dx_get_adapter(Object *dx, void **out) {
    if (!out) return INVALID_CALL;
    return dx_device_parent(dx, &dx_adapter_id, out);
}
static Hr dx_create_surface(Object *o, const SurfaceDesc *d, unsigned count,
                            unsigned usage, const void *shared, void **out) {
    (void)o; (void)usage; (void)shared;
    if (!out || !count || !d) return INVALID_CALL;
    *out = NULL;
    return UNSUPPORTED;
}
static Hr dx_residency(Object *o, void *const *resources, unsigned *out, unsigned count) {
    (void)o; (void)resources; (void)out; (void)count;
    return UNSUPPORTED;
}
static Hr dx_set_priority(Object *dx, int priority) {
    (void)dx; (void)priority;
    return UNSUPPORTED;
}
static Hr dx_get_priority(Object *dx, int *out) {
    (void)dx;
    if (!out) return INVALID_CALL;
    *out = 0;
    return UNSUPPORTED;
}
// Both WXE backends finish drawing before returning to the caller. There
// is no queued presentation backlog or idle allocation cache to trim.
static Hr dx_set_latency(Object *dx, unsigned frames) {
    if (frames > 16) return INVALID_CALL;
    __atomic_store_n(&dx_owner(dx)->latency, frames ? frames : 3, __ATOMIC_RELAXED);
    return 0;
}
static Hr dx_get_latency(Object *dx, unsigned *out) {
    if (!out) return INVALID_CALL;
    *out = __atomic_load_n(&dx_owner(dx)->latency, __ATOMIC_RELAXED);
    return 0;
}
static Hr dx_offer(Object *dx, unsigned count, Object *const *items, unsigned priority) {
    (void)dx;
    if (!items || !count || priority < 1 || priority > 3) return INVALID_CALL;
    return UNSUPPORTED; // No pageable IDXGIResource store.
}
static Hr dx_reclaim(Object *dx, unsigned count, Object *const *items, int *discarded) {
    (void)dx; (void)discarded;
    if (!items || !count) return INVALID_CALL;
    return UNSUPPORTED;
}
__declspec(dllimport) int SetEvent(uintptr_t);
static Hr dx_signal(Object *dx, uintptr_t event) {
    (void)dx;
    return event && SetEvent(event) ? 0 : INVALID_CALL;
}
static void dx_trim(Object *dx) { (void)dx; }
static const void *const dx_device_methods[] = {
    dx_device_query, dx_device_retain, dx_device_release, private_data, private_interface,
    read_data, dx_device_parent, dx_get_adapter, dx_create_surface, dx_residency,
    dx_set_priority, dx_get_priority, dx_set_latency, dx_get_latency,
    dx_offer, dx_reclaim, dx_signal, dx_trim
};
