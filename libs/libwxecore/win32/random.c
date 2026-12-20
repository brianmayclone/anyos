// SPDX-License-Identifier: MIT
// Both CRT ABIs and RtlGenRandom use the capability-checked anyOS strong
// randomness syscall. A failed or short read is never a successful draw.
#include "dispatcher.h"
#ifdef _M_IX86
static u32 WxeRandomStrong(void *dest, u32 n) { return wxe_call(0x2af, U(dest), n, 0, 0); }
#else
DISPATCH_IMPORT u32 WxeRandomStrong(void *, u32);
#define CRT __declspec(dllexport)
#endif
DISPATCH_IMPORT int *_errno(void);

int WIN(ProcessPrng, 8) ProcessPrng(void *buffer, size_t size) {
    uintptr_t start = (uintptr_t)buffer;
    if (size && (!start || size - 1 > UINTPTR_MAX - start))
        return 0;
    while (size) {
        u32 n = size > 256 ? 256 : size;
        if (WxeRandomStrong((void *)start, n) != n)
            return 0;
        start += n;
        size -= n;
    }
    return 1;
}

uint8_t WIN(SystemFunction036, 8) SystemFunction036(void *buffer, u32 size) {
    return ProcessPrng(buffer, size);
}

CRT int rand_s(u32 *out) {
    if (!out)
        return *_errno() = 22;
    if (!SystemFunction036(out, sizeof *out)) {
        *out = 0;
        return *_errno() = 12;
    }
    return 0;
}

#ifndef _M_IX86
// The traditional CRT generator is repeatable and unrelated to rand_s.
// Encode the initial seed of 1 as zero in the Win64 per-thread TEB page,
// immediately after the CRT calendar buffer.
static u32 *crt_seed(void) {
    uintptr_t teb;
    __asm__("movq %%gs:0x30, %0" : "=r"(teb));
    return (u32 *)(teb + 0xfa4);
}

CRT void srand(u32 seed) { *crt_seed() = seed ^ 1u; }

CRT int rand(void) {
    u32 *stored = crt_seed();
    u32 value = (*stored ^ 1u) * 214013u + 2531011u;
    *stored = value ^ 1u;
    return (value >> 16) & 0x7fff;
}
#endif
