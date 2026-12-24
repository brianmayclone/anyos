// SPDX-License-Identifier: MIT
// Render target and shader resource views of textures.
#pragma once
#include "texture.h"

typedef struct {
    Object base;
    D3DTexture *texture;
} D3DView;
typedef struct { unsigned format, dimension, mip, first, count; } D3DViewDesc;
// D3D11_SHADER_RESOURCE_VIEW_DESC has a 16-byte union, unlike the
// smaller render target descriptor. Expose one color mip per resource.
typedef struct { unsigned format, dimension, mip, levels, reserved[2]; } ShaderViewDesc;
_Static_assert(sizeof(D3DViewDesc) == 20, "D3D11 view ABI");
extern const void *const tex_view_methods[9];

Hr d3d_rtv(Object *device, void *resource, const D3DViewDesc *d, void **out);
Hr d3d_srv(Object *device, D3DTexture *t, const ShaderViewDesc *d, void **out);
