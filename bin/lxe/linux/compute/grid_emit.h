// SPDX-License-Identifier: MIT
// Shared instruction selection for OpenCL Kernel and GLCompute SPIR-V.
#pragma once
#include "../vulkan/compute.h"

static int emit(struct anyos_vk_program *p, uint32_t op, uint32_t literal) {
    // Grid registers are immutable. Reuse an identical arithmetic result
    // before consuming one of the 14 instruction slots. Two literal slots
    // with equal defaults may have different push or specialization IDs.
    if (op) {
        for (unsigned i = 3; i < p->count; i += 2)
            if (p->words[i] == op) return 2 + (i - 3) / 2;
    }
    if (p->count + 2 > sizeof(p->words) / sizeof(p->words[0])) return -1;
    int reg = 2 + (p->count - 3) / 2;
    p->words[p->count++] = op;
    p->words[p->count++] = literal;
    return reg;
}

static int arithmetic(unsigned op) {
    switch (op) {
    case 128: return 1; // IAdd
    case 130: return 2; // ISub
    case 132: return 3; // IMul
    case 198: return 4; // BitwiseXor
    case 199: return 5; // BitwiseAnd
    case 197: return 6; // BitwiseOr
    case 196: return 7; // ShiftLeftLogical
    case 194: return 8; // ShiftRightLogical
    default: return 0;
    }
}
