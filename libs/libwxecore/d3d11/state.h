// SPDX-License-Identifier: MIT
// Blend states and the primitive topology of the immediate context.
#pragma once
#include "device.h"

typedef struct {
    unsigned enabled, src, dst, op, src_alpha, dst_alpha, op_alpha;
    uint8_t mask, padding[3];
} BlendTarget;
typedef struct { unsigned coverage, independent; BlendTarget target[8]; } BlendDesc;
_Static_assert(sizeof(BlendDesc) == 264, "D3D11_BLEND_DESC ABI");

unsigned blend_drop_locked(Blend *s);
Hr make_blend(D3DDevice *d, const BlendDesc *desc, Blend **out);
void set_blend(Object *ctx, Blend *s, const float *factors, unsigned mask);
void get_blend(Object *ctx, Blend **out, float *factors, unsigned *mask);
void set_topology(Object *ctx, unsigned type);
void get_topology(Object *ctx, unsigned *out);
void clear_state(Object *ctx);
