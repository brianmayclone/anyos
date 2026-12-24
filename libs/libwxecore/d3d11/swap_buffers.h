// SPDX-License-Identifier: MIT
// The buffers of a swap chain: allocation, rotation and resizing.
#pragma once
#include "swapchain.h"

int swap_flips(const Swap *s);
void swap_drop_ring(Swap *s);
void swap_drop_real(Swap *s);
Hr swap_real_turn(Swap *s);
void swap_attach(D3DTexture *texture, CpuSurface *store);
Hr swap_buffer(Swap *s, unsigned index, const Guid *iid, void **out);
Hr swap_allocate(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt);
Hr swap_resize(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags);
Hr swap_resize1(Swap *s, unsigned buffers, unsigned w, unsigned h, unsigned fmt, unsigned flags,
                       const unsigned *nodes, void *const *queues);
