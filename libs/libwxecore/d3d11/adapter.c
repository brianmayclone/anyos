// SPDX-License-Identifier: MIT
// IDXGIAdapter up to version 4 for the renderers of WXE and for Vulkan adapters.
#include "adapter.h"
#include "dxgi_device.h"
#include "factory.h"
#include "device.h"
#include "output.h"

__declspec(dllimport) int GlobalMemoryStatusEx(void *);

const Guid dx_adapter_id = {0x2411e7e1,0x12ac,0x4ccf,{0xbd,0x14,0x97,0x98,0xe8,0x53,0x4d,0xc0}};
const Guid dx_adapter1_id = {0x29038f61,0x3839,0x4626,{0x91,0xfd,0x08,0x68,0x79,0x01,0x1a,0x05}};
static const Guid later_ids[] = {
    {0x0aa1ae0a,0xfa0e,0x4b84,{0x86,0x44,0xe0,0x5f,0xf8,0xe5,0xac,0xb5}}, // IDXGIAdapter2
    {0x645967a4,0x1392,0x4310,{0xa7,0x98,0x80,0x53,0xce,0x3e,0x93,0xfd}}, // 3
    {0x3c8d99d1,0x4fbf,0x4181,{0xa8,0x2c,0xaf,0x66,0xbf,0x7b,0xd2,0x4e}}, // 4
};
DxBackend dx_backends[] = {
    {{dx_adapter_methods, 0}, {dx_factory_methods, 0}, 0, NULL, NULL},
    {{dx_adapter_methods, 0}, {dx_factory_methods, 0}, 1, NULL, NULL},
};
unsigned dx_backend_release(Object *o) {
    return __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
}
// A directly created factory embeds a snapshot of the usable adapters.
// Each outstanding adapter reference pins its factory. The factory owns no
// adapter references, so releasing the final adapter can free both objects.
unsigned dx_adapter_retain(Object *o) {
    Object *parent = ((DxBackend *)o)->parent;
    if (parent) com_retain(parent);
    return com_retain(o);
}
unsigned dx_adapter_release(Object *o) {
    Object *parent = ((DxBackend *)o)->parent;
    unsigned n = dx_backend_release(o);
    if (parent) com_release(parent);
    return n;
}
Object *dx_factory_of(DxBackend *backend) {
    return backend->parent ? backend->parent : &backend->factory;
}
Hr dx_adapter_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    int known = guid_equal(iid, &iid_unknown) || guid_equal(iid, &iid_dxgi_object) ||
                guid_equal(iid, &dx_adapter_id) || guid_equal(iid, &dx_adapter1_id);
    for (unsigned i = 0; !known && i < 3; ++i) known = guid_equal(iid, &later_ids[i]);
    if (!known) return NO_INTERFACE;
    dx_adapter_retain(o);
    *out = o;
    return 0;
}
static Hr dx_adapter_parent(DxBackend *backend, const Guid *iid, void **out) {
    return factory_query(dx_factory_of(backend), iid, out);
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
Hr dx_adapter_desc1(DxBackend *backend, AdapterDesc1 *out) {
    if (!out) return INVALID_CALL;
    out->flags = backend->gpu ? 0 : 2; // DXGI_ADAPTER_FLAG_SOFTWARE
    return dx_adapter_desc(backend, &out->desc);
}
static Hr dx_driver_support(Object *o, const Guid *id, uint64_t *version) {
    if (version) *version = 0;
    // Programs ask with IDXGIDevice for the version of the display driver.
    if (!id || !guid_equal(id, &dx_device_id)) return UNSUPPORTED;
    // A card shows its maker's name, and programs keep lists of old drivers per
    // maker. The Vulkan driver has no version in the numbers of Windows, so a
    // card reports the highest one. 1.0.0.0 would count as an outdated driver.
    if (version) *version = ((DxBackend *)o)->venus ? ~0ull : 1ull << 48;
    return 0;
}
// The two later descriptions have the same fields. How finely the renderer can
// be interrupted is not known, and 0 stands for the coarsest step.
static Hr dx_adapter_desc2(DxBackend *backend, AdapterDesc2 *out) {
    if (!out) return INVALID_CALL;
    AdapterDesc1 one;
    dx_adapter_desc1(backend, &one);
    *out = (AdapterDesc2){one.desc, one.flags, 0, 0};
    return 0;
}

// Memory of the adapter (group 0) and memory it shares with the processor (1).
// The renderer does not say how much a program uses, so the usage stays 0. The
// budget never changes, therefore nobody has to be told about a change.
enum { MEMORY_GROUPS = 2 };
static uint64_t reserved[MEMORY_GROUPS];
static uint64_t memory_budget(const DxBackend *backend, unsigned group) {
    if (!group) return backend->venus ? backend->venus->video : 0;
    struct { unsigned size, load; uint64_t total, rest[6]; } memory = {.size = sizeof memory};
    return GlobalMemoryStatusEx(&memory) ? memory.total / 2 : 0;
}
static Hr memory_info(DxBackend *backend, unsigned node, unsigned group, MemoryInfo *out) {
    if (!out || node || group >= MEMORY_GROUPS) return INVALID_CALL;
    uint64_t budget = memory_budget(backend, group);
    *out = (MemoryInfo){budget, 0, budget / 2, __atomic_load_n(&reserved[group], __ATOMIC_RELAXED)};
    return 0;
}
static Hr reserve_memory(DxBackend *backend, unsigned node, unsigned group, uint64_t bytes) {
    if (node || group >= MEMORY_GROUPS || bytes > memory_budget(backend, group) / 2) return INVALID_CALL;
    __atomic_store_n(&reserved[group], bytes, __ATOMIC_RELAXED);
    return 0;
}
static Hr watch_budget(Object *o, void *event, unsigned *cookie) {
    (void)o;
    if (!event || !cookie) return INVALID_CALL;
    *cookie = 1;
    return 0;
}
static Hr watch_protection(Object *o, void *event, unsigned *cookie) {
    (void)o; (void)event;
    if (cookie) *cookie = 0;
    return UNSUPPORTED;
}
static void unwatch(Object *o, unsigned cookie) { (void)o; (void)cookie; }

const void *const dx_adapter_methods[] = {
    dx_adapter_query, dx_adapter_retain, dx_adapter_release, com_set_data, com_set_interface,
    com_get_data, dx_adapter_parent, dx_output_of, dx_adapter_desc, dx_driver_support, dx_adapter_desc1,
    dx_adapter_desc2, watch_protection, unwatch, memory_info, reserve_memory, watch_budget, unwatch,
    dx_adapter_desc2
};

// A process may use several Venus instances on the same virtual GPU.
// Keep immutable snapshots, even after the registering ICD has unloaded.
// No host adapter handles, pointers into the ICD or process IDs are exposed.
static struct {
    unsigned state;
    AdapterDesc desc;
    DxBackend backend;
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
        // A later registration in a lower slot must not retarget a device
        // that already holds this adapter. Publish both objects together.
        venus_adapters[index].backend = (DxBackend){
            {dx_adapter_methods, 0}, {dx_factory_methods, 0}, 1, NULL, desc
        };
        __atomic_store_n(state, 2, __ATOMIC_RELEASE);
    } else {
        while (__atomic_load_n(state, __ATOMIC_ACQUIRE) == 1) __builtin_ia32_pause();
    }
    if (desc->vendor != vendor || desc->device != device) return 0;
    return desc->luid;
}
const AdapterDesc *dx_venus_adapter(unsigned index) {
    if (index >= VENUS_SLOTS || __atomic_load_n(&venus_adapters[index].state, __ATOMIC_ACQUIRE) != 2) return NULL;
    return &venus_adapters[index].desc;
}
// Use the first registered adapter in the same order as EnumAdapters1.
DxBackend *dx_first_venus(void) {
    for (unsigned i = 0; i < VENUS_SLOTS; ++i)
        if (dx_venus_adapter(i)) return &venus_adapters[i].backend;
    return NULL;
}
uint64_t wxe_display_luid(void) {
    DxBackend *first = dx_first_venus();
    if (first) return first->venus->luid;
    AdapterDesc desc;
    dx_adapter_desc(&dx_backends[d3d_gpu_available() ? 1 : 0], &desc);
    return desc.luid;
}
