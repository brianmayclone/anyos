// SPDX-License-Identifier: MIT
#include "dxgi_device.h"
#include "../dxgi_surface.h"
#include "adapter.h"

const Guid dx_device1 = {0x77db970f,0x6276,0x48ba,{0xba,0x28,7,1,0x43,0xb4,0x39,0x2c}};
const Guid dx_device2 = {0x05008617,0xfbfd,0x4051,{0xa7,0x90,0x14,0x48,0x84,0xb4,0xf6,0xa9}};
const Guid dx_device3 = {0x6007896c,0x3244,0x4afd,{0xbf,0x18,0xa6,0xd3,0xbe,0xda,0x50,0x23}};
const Guid dx_device_id = {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}};

// IDXGIDevice is a tear-off of ID3D11Device. Both sides return the original
// ID3D11Device pointer for IUnknown and share its one lifetime.
D3DDevice *dx_owner(Object *dx) {
    return (D3DDevice *)((char *)dx - offsetof(D3DDevice, dxgi));
}
static Hr dx_device_query(Object *dx, const Guid *iid, void **out) {
    return device_query(&dx_owner(dx)->base, iid, out);
}
static unsigned dx_device_retain(Object *dx) { return com_retain(&dx_owner(dx)->base); }
static unsigned dx_device_release(Object *dx) { return com_release(&dx_owner(dx)->base); }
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
const void *const dx_device_methods[] = {
    dx_device_query, dx_device_retain, dx_device_release, com_set_data, com_set_interface,
    com_get_data, dx_device_parent, dx_get_adapter, dx_create_surface, dx_residency,
    dx_set_priority, dx_get_priority, dx_set_latency, dx_get_latency,
    dx_offer, dx_reclaim, dx_signal, dx_trim
};
