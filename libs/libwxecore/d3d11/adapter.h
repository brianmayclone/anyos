// SPDX-License-Identifier: MIT
// DXGI discovery for WXE offscreen renderers and active Vulkan adapters.
// Direct3D 11 works on a Venus adapter, see card.c. Direct3D 12
// finds its Vulkan device by the identifier in the description.
#pragma once
#include "object.h"

typedef struct {
    uint16_t name[128];
    unsigned vendor, device, subsystem, revision;
    size_t video, system, shared;
    uint64_t luid;
} AdapterDesc;
typedef struct { AdapterDesc desc; unsigned flags; } AdapterDesc1;
typedef struct { AdapterDesc desc; unsigned flags, graphics_step, compute_step; } AdapterDesc2;
typedef struct { uint64_t budget, usage, reservable, reserved; } MemoryInfo;
_Static_assert(sizeof(AdapterDesc2) == 320, "DXGI Win64 adapter layout, version 2");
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
enum { VENUS_SLOTS = 8 };
extern const Guid dx_adapter_id, dx_adapter1_id;
extern const void *const dx_adapter_methods[19];
extern DxBackend dx_backends[2]; // software, GPU compute

unsigned dx_backend_release(Object *o);
unsigned dx_adapter_retain(Object *o);
unsigned dx_adapter_release(Object *o);
Object *dx_factory_of(DxBackend *backend);
Hr dx_adapter_query(Object *o, const Guid *iid, void **out);
Hr dx_adapter_desc1(DxBackend *backend, AdapterDesc1 *out);
const AdapterDesc *dx_venus_adapter(unsigned index);
DxBackend *dx_first_venus(void);
uint64_t wxe_display_luid(void);
