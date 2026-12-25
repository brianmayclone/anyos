// SPDX-License-Identifier: MIT
// Dividing 64 by 32 bits. The PE32 runtime has no helper of the compiler.
#pragma once

// Leaves the quotient in *value and returns the rest.
static inline u32 divide(uint64_t *value, u32 by) {
#ifdef _M_IX86
    u32 high = (u32)(*value >> 32), rest = high % by, low;
    __asm__("divl %4" : "=a"(low), "=d"(rest) : "0"((u32)*value), "1"(rest), "rm"(by));
    *value = (uint64_t)(high / by) << 32 | low;
    return rest;
#else
    u32 rest = (u32)(*value % by);
    *value /= by;
    return rest;
#endif
}
