// SPDX-License-Identifier: MIT
#pragma once
#include <stddef.h>
#include <stdint.h>

// A compiled module contains only the bounded anyOS dispatch program.
// Pipelines retain a copy after the client destroys the original module.
struct anyos_vk_program {
    uint32_t words[31];
    unsigned count;
};

// The grid ABI is unchanged. Each of its 14 two-word instructions can
// contain one literal. Relocation records remain entirely in user space.
enum { ANYOS_VK_PUSH_WORDS = 32, ANYOS_VK_LITERALS = 14 };
struct anyos_vk_push {
    uint32_t mask;
    unsigned count;
    struct { uint8_t slot, word; } refs[ANYOS_VK_LITERALS];
};
struct anyos_vk_module {
    struct anyos_vk_program program;
    struct anyos_vk_push push;
    unsigned spec_count;
    struct { uint32_t id, word; } specs[ANYOS_VK_LITERALS];
};

struct anyos_vk_adapter {
    uint32_t vendor, device, is_virtual;
};

int anyos_vk_available(struct anyos_vk_adapter *adapter);
int anyos_vk_compile(struct anyos_vk_module *out, const uint32_t *spirv, size_t byte_count);
int anyos_vk_fits(const struct anyos_vk_program *p, size_t data_bytes, uint32_t groups_x);
int anyos_vk_dispatch(const struct anyos_vk_program *p, void *data, size_t data_bytes,
                      uint32_t groups_x);
