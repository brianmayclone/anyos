// SPDX-License-Identifier: MIT
// Win64 D3D11 textures. Each texture, its IDXGISurface and its views share
// exactly one pixel store.
#pragma once
#include "cpu_surface.h"
#include "device.h"

typedef struct {
    unsigned width, height, mips, slices, format, samples, quality;
    unsigned usage, bind, cpu, misc;
} D3DTextureDesc;
typedef struct { const void *data; unsigned pitch, slice_pitch; } D3DInitial;
typedef struct { void *data; unsigned pitch, depth_pitch; } D3DMapped;
_Static_assert(sizeof(D3DTextureDesc) == 44 && sizeof(D3DInitial) == 16 && sizeof(D3DMapped) == 16,
               "D3D11 resource ABI");

enum {
    TEX_INVALID = 0x80070057, TEX_SRV = 8, TEX_RTV = 0x20, TEX_WRITE = 0x10000, TEX_READ = 0x20000,
    TEX_DEFAULT = 0, TEX_IMMUTABLE = 1, TEX_DYNAMIC = 2, TEX_STAGING = 3,
    TEX_DXGI_MAP = 1, TEX_D3D_MAP, TEX_RENDER, TEX_D2D_MAP
};

typedef struct {
    Object base;
    Object *device;
    Surface dxgi;
    CpuSurface *storage;
    D3DTextureDesc desc;
    unsigned priority;
} D3DTexture;
// Both generations pass a D3D_BOX of unsigned, half-open coordinates.
// Source data starts at the origin of the update, not at the destination
// offset. The depth pitch is unused for a two-dimensional texture.
typedef struct { unsigned left, top, front, right, bottom, back; } TextureBox;
extern const Guid tex_id;
extern const void *const tex_methods[11], *const tex_dxgi_methods[11];

D3DTexture *tex_owner(Surface *s);
Hr tex_query(D3DTexture *t, const Guid *iid, void **out);
unsigned tex_release(D3DTexture *t);
void tex_device(D3DTexture *t, Object **out);
void tex_type(D3DTexture *t, unsigned *out);
void tex_set_priority(D3DTexture *t, unsigned p);
unsigned tex_priority(D3DTexture *t);
void tex_desc(D3DTexture *t, D3DTextureDesc *out);
int tex_acquire(CpuSurface *s, unsigned owner);
Hr tex_finish(CpuSurface *s, unsigned owner);
int tex_access(D3DTexture *t, unsigned mode);
Hr tex_d2d_map(Surface *s, MappedRect *out);
void tex_upload(CpuSurface *dst, const unsigned char *data, unsigned pitch);
Hr d3d_texture(Object *device, const D3DTextureDesc *d, const D3DInitial *initial, void **out);
int tex_owned(const D3DTexture *t, Object *device);
