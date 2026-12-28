// SPDX-License-Identifier: MIT
// Shared ARM64 ntdll / vcruntime140 ABI. The accessor addresses must stay
// stable even if a nested exception replaces the current record.
#pragma once
#include <stdint.h>

typedef struct CxxLevel CxxLevel;
typedef struct {
    void *record, *context;
    int processing;
    CxxLevel *top;
} CxxRuntime;
_Static_assert(sizeof(CxxRuntime) == 32, "private TEB slot before CxxThread");

static inline CxxRuntime *cxx_runtime(void) {
    uint8_t *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return (CxxRuntime *)(teb + 0x1fb0);
}
