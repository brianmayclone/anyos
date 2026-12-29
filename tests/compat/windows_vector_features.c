// SPDX-License-Identifier: MIT
// Build without -mavx. Only enter the vector code after checking the guest.
#include <windows.h>
#include <cpuid.h>
#include <stdio.h>

static int agrees(unsigned id, int expected) {
    const volatile unsigned char *features = (const volatile unsigned char *)0x7ffe0274;
    return features[id] == expected && !!IsProcessorFeaturePresent(id) == expected;
}

__attribute__((target("avx"), noinline))
static int add_lanes(void) {
    float input[8] = {1, 2, 3, 4, 5, 6, 7, 8}, output[8];
    __asm__ volatile ("vmovups %1, %%ymm0\n\t"
                      "vaddps %%ymm0, %%ymm0, %%ymm0\n\t"
                      "vmovups %%ymm0, %0" : "=m"(output) : "m"(input) : "ymm0");
    for (unsigned i = 0; i < 8; ++i)
        if (output[i] != 2 * input[i]) return 0;
    return 1;
}

int main(void) {
    unsigned a, b, c, d, xcr0 = 0, extended = 0;
    if (!__get_cpuid(1, &a, &b, &c, &d)) return 1;
    int osxsave = !!(c & bit_OSXSAVE);
    if (osxsave)
        __asm__ volatile ("xgetbv" : "=a"(xcr0), "=d"(d) : "c"(0));
    int avx = (c & bit_AVX) && (xcr0 & 6) == 6;
    if (__get_cpuid_count(7, 0, &a, &b, &c, &d)) extended = b;
    int avx2 = avx && (extended & bit_AVX2);
    int avx512 = avx && (xcr0 & 0xe0) == 0xe0 && (extended & bit_AVX512F);
    char line[128];
    sprintf(line, "Vector osxsave=%d xcr0=%x avx=%d avx2=%d avx512f=%d\n",
            osxsave, xcr0, avx, avx2, avx512);
    OutputDebugStringA(line);
    if (!agrees(17, osxsave)) return 2;
    if (!agrees(39, avx)) return 3;
    if (!agrees(40, avx2)) return 4;
    if (!agrees(41, avx512)) return 5;
    if (avx && !add_lanes()) return 6;
    OutputDebugStringA(avx ? "Vector eight lanes OK\n" : "Vector AVX skipped\n");
    return 0;
}
