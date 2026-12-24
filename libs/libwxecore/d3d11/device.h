// SPDX-License-Identifier: MIT
// Win64 D3D11 immediate device. Both backends use the same resource ABI.
// The context lives inside the device. Each public context reference pins
// the parent, so an application can release its device before its context.
#pragma once
#include "object.h"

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
__declspec(dllimport) unsigned WxeGpuFill(uint32_t *, unsigned, unsigned, const int *, uint32_t);
extern const Guid d3d_device_id, d3d_child_id;
extern const void *const d3d_device_methods[43];

Object *d3d_context_device(void *ctx);
int d3d_uses_gpu(Object *device);
unsigned d3d_max_edge(Object *device);
void d3d_gpu_error(Object *device);
Hr device_error(D3DDevice *device);
int is_ten(const Object *dev);
int ten_iid(const Guid *iid, unsigned code);
Hr device_query(Object *dev, const Guid *iid, void **out);
Hr device_format(Object *dev, unsigned format, unsigned *out);
Hr device_samples(Object *dev, unsigned format, unsigned samples, unsigned *out);
unsigned device_level(Object *dev);
unsigned device_flags(D3DDevice *dev);
void d3d_cleanup(Object *o);
int d3d_gpu_available(void);
Hr d3d_create(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, const unsigned *levels, unsigned count, unsigned sdk,
    void **device, unsigned *selected, void **context, int builtin);
__declspec(dllexport) Hr D3D11CreateDevice(void *adapter, unsigned driver, uintptr_t module,
    unsigned flags, const unsigned *levels, unsigned count, unsigned sdk,
    void **device, unsigned *selected, void **context);
Hr wxe_builtin_device(void **device);
