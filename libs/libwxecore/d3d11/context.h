// SPDX-License-Identifier: MIT
// ID3D11DeviceContext of the built-in device. Direct3D 10 calls the same functions.
#pragma once
#include "texture.h"

extern const void *const d3d_context_methods[115];

unsigned ctx_retain(Object *ctx);
Hr d3d_map(void *ctx, void *resource, unsigned sub, unsigned mode,
                  unsigned flags, D3DMapped *out);
void d3d_unmap(void *ctx, void *resource, unsigned sub);
void d3d_copy(void *ctx, void *dst, void *src);
void d3d_update(void *ctx, D3DTexture *dst, unsigned sub, const TextureBox *box,
                       const unsigned char *src, unsigned pitch, unsigned depth_pitch);
void d3d_copy_region(void *ctx, D3DTexture *dst, unsigned dst_sub,
                            unsigned x, unsigned y, unsigned z,
                            D3DTexture *src, unsigned src_sub, const TextureBox *box);
void d3d_clear(void *ctx, void *rtv, const float rgba[4]);
