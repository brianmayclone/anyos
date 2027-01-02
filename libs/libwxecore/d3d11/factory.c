// SPDX-License-Identifier: MIT
// IDXGIFactory2 to IDXGIFactory5. No stereo display, no shared resources and no occlusion
// notifications. An application then has to present without them.
#include "factory.h"
#include "card.h"
#include "device.h"
#include "driver_cards.h"
#include "swap_create.h"
#include "../graphics_stats.h"

static const Guid factory = {0x7b7166ec,0x21c7,0x44ae,{0xb2,0x1a,0xc9,0xae,0x32,0x1a,0xe3,0x69}};
static const Guid factory1 = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
static const Guid factory3 = {0x25483823,0xcd46,0x4c7d,{0x86,0xca,0x47,0xaa,0x95,0xb8,0x37,0xbd}};
static const Guid factory4 = {0x1bc6ea02,0xef36,0x464f,{0xbf,0x0c,0x21,0xca,0x39,0xe5,0x16,0x8a}};
static const Guid factory5 = {0x7632e1f5,0xee65,0x4dca,{0x87,0xfd,0x84,0xcd,0x75,0xf8,0x83,0x8d}};
static const Guid factory2 = {0x50c83a1c,0xe072,0x4c48,{0x87,0xb0,0x36,0x30,0xfa,0x36,0xa6,0xd0}};
Hr factory_query(Object *f, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    if (!guid_equal(iid, &iid_unknown) && !guid_equal(iid, &iid_dxgi_object) &&
        !guid_equal(iid, &factory) && !guid_equal(iid, &factory1) && !guid_equal(iid, &factory2) &&
        !guid_equal(iid, &factory3) && !guid_equal(iid, &factory4) && !guid_equal(iid, &factory5))
        return NO_INTERFACE;
    com_retain(f);
    *out = f;
    return 0;
}
// The flags switch off reactions to Alt+Enter, Print Screen and mode changes.
// WXE has none of these reactions, so only the window is remembered.
static uintptr_t associated;
static Hr associate(Object *f, uintptr_t hwnd, unsigned flags) {
    (void)f;
    if (flags > 7 || (!hwnd && flags)) return INVALID_CALL;
    __atomic_store_n(&associated,hwnd,__ATOMIC_RELAXED);
    return 0;
}
static Hr association(Object *f, uintptr_t *out) {
    (void)f;
    if (!out) return INVALID_CALL;
    *out = __atomic_load_n(&associated,__ATOMIC_RELAXED);
    return 0;
}
static Hr software(Object *f, uintptr_t module, void **out) {
    (void)f; (void)module;
    if (!out) return INVALID_CALL;
    *out = NULL;
    return UNSUPPORTED;
}
static int current(Object *f) {
    (void)f;
    return 1; // No hotplug-capable adapter provider in WXE yet.
}
static int factory_stereo(Object *f) { (void)f; return 0; }
static void factory_ignore(Object *f, unsigned cookie) { (void)f; (void)cookie; }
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
#define FACTORY2_METHODS factory_stereo, swap_for_window, com_unsupported, com_unsupported, \
    com_unsupported, com_unsupported, factory_ignore, com_unsupported, com_unsupported, \
    factory_ignore, swap_for_composition, factory_flags, factory_by_luid, factory_warp, factory_feature
static Hr dx_factory_enum(Object *f, unsigned index, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index) return NOT_FOUND;
    DxBackend *backend = (DxBackend *)((char *)f - offsetof(DxBackend, factory));
    return dx_adapter_query(&backend->adapter, &dx_adapter_id, out);
}
const void *const dx_factory_methods[] = {
    factory_query, com_retain, dx_backend_release, com_set_data, com_set_interface, com_get_data, com_no_parent,
    dx_factory_enum, associate, association, factory_swapchain, software, dx_factory_enum, current,
    FACTORY2_METHODS
};

typedef struct {
    Object base;
    unsigned count;
    DxBackend adapters[2 + VENUS_SLOTS + DRIVER_CARDS];
    AdapterDesc cards[DRIVER_CARDS];
} AdapterList;
static Hr list_adapter(AdapterList *list, unsigned index, void **out) {
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (index >= list->count) return NOT_FOUND;
    return dx_adapter_query(&list->adapters[index].adapter,&dx_adapter1_id,out);
}
static const void *const list_methods[] = {
    factory_query, com_retain, com_release, com_set_data, com_set_interface, com_get_data, com_no_parent,
    list_adapter, associate, association, factory_swapchain, software, list_adapter, current,
    FACTORY2_METHODS
};
__declspec(dllexport) Hr CreateDXGIFactory1(const Guid *id, void **out) {
    GFX_COUNT(GS_DXGI_FACTORY);
    if (!out) return INVALID_CALL;
    *out = NULL;
    if (!id) return INVALID_CALL;
    AdapterList *list = HeapAlloc(GetProcessHeap(),8,sizeof *list);
    if (!list) return NO_MEMORY;
    list->base = (Object){list_methods,1};
    Hr hr = factory_query(&list->base,id,out);
    if (!hr) {
        card_find();
        for (unsigned i = 0; i < VENUS_SLOTS; ++i) {
            const AdapterDesc *venus = dx_venus_adapter(i);
            if (venus) list->adapters[list->count++].venus = venus;
        }
        const unsigned venus = list->count;
        list->count += d3d_gpu_available() ? 2 : 1;
        const unsigned software = list->count - 1;
        // Last, because Direct3D 11 makes no device on them.
        if (!venus)
            for (unsigned i = 0, more = driver_cards(list->cards); i < more; ++i)
                list->adapters[list->count++].venus = &list->cards[i];
        for (unsigned i = 0; i < list->count; ++i) {
            DxBackend *b = list->adapters+i;
            b->adapter.methods = dx_adapter_methods;
            b->gpu = i != software;
            b->parent = &list->base;
        }
    }
    com_release(&list->base);
    return hr;
}
// The only flag asks for the debug layer, which WXE does not have.
__declspec(dllexport) Hr CreateDXGIFactory2(unsigned flags, const Guid *id, void **out) {
    if (flags & ~1u) return INVALID_CALL;
    return CreateDXGIFactory1(id,out);
}
