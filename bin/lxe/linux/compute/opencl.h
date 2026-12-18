// SPDX-License-Identifier: MIT
#pragma once
#include "../vulkan/compute.h"

// Lower one named, one-dimensional SPIR-V Kernel entry. Only the single
// uint buffer indexed by global ID is supported. Offset must be zero.
// On failure the output is cleared and must not be submitted.
int anyos_cl_compile(struct anyos_vk_program *out, const uint32_t *words,
                     size_t bytes, const char *entry, unsigned local);

// For queue clients that stage narrow data. Returns element bytes (1/2/4)
// or zero on failure. Grid still requires a full word per work item.
unsigned anyos_cl_compile_buffer(struct anyos_vk_program *out, const uint32_t *words,
                                size_t bytes, const char *entry, unsigned local);
