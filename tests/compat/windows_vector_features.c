// SPDX-License-Identifier: MIT
// Build without -mavx. Only enter the vector code after checking the guest.
#include <windows.h>
#include <cpuid.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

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

// The 256-bit integer addition requires AVX2. Use a separate function
// for the 512-bit variant so either path can be skipped independently.
__attribute__((target("avx2"), noinline))
static int add_integers(void) {
    unsigned input[8] = {1, 2, 3, 4, 5, 6, 7, 8}, output[8];
    __asm__ volatile ("vmovdqu %1, %%ymm0\n\t"
                      "vpaddd %%ymm0, %%ymm0, %%ymm0\n\t"
                      "vmovdqu %%ymm0, %0" : "=m"(output) : "m"(input) : "ymm0");
    for (unsigned i = 0; i < 8; ++i)
        if (output[i] != 2 * input[i]) return 0;
    return 1;
}

__attribute__((target("avx512f"), noinline))
static int add_wide(void) {
    unsigned input[16], output[16];
    for (unsigned i = 0; i < 16; ++i) input[i] = i + 1;
    __asm__ volatile ("vmovdqu32 %1, %%zmm0\n\t"
                      "vpaddd %%zmm0, %%zmm0, %%zmm0\n\t"
                      "vmovdqu32 %%zmm0, %0" : "=m"(output) : "m"(input) : "zmm0");
    for (unsigned i = 0; i < 16; ++i)
        if (output[i] != 2 * input[i]) return 0;
    return 1;
}

// On a single vCPU the first arrival must be descheduled before the
// other thread can overwrite the same physical register. No calls between
// load and store. The counter is monotonic across successive rounds.
static unsigned arrivals;
static int wide;
#define RENDEZVOUS \
    "lock incl %[arrivals]\n\t" \
    "1: pause\n\t" \
    "cmpl %[goal], %[arrivals]\n\t" \
    "jae 2f\n\t" \
    "decl %[budget]\n\t" \
    "jnz 1b\n\t" \
    "2: "

// Exercise each AVX-512 state component together. Only 64-bit programs
// can address ZMM16 through ZMM31.
__attribute__((target("avx512f"), noinline))
static DWORD hold_wide(unsigned seed, unsigned goal) {
    unsigned values[16], budget = 20000000;
    uint16_t expected = (uint16_t)((seed >> 5) * 40503u), mask = expected;
    for (unsigned i = 0; i < 16; ++i) values[i] = seed + i;
#ifdef _WIN64
    unsigned high[16];
    for (unsigned i = 0; i < 16; ++i) high[i] = ~(seed + i);
#endif
    __asm__ volatile ("vmovdqu32 %[values], %%zmm0\n\t"
                      "kmovw %[mask], %%k5\n\t"
#ifdef _WIN64
                      "vmovdqu32 %[high], %%zmm29\n\t"
#endif
                      RENDEZVOUS
                      "vmovdqu32 %%zmm0, %[values]\n\t"
                      "kmovw %%k5, %[mask]\n\t"
#ifdef _WIN64
                      "vmovdqu32 %%zmm29, %[high]\n\t"
#endif
                      : [budget] "+&r"(budget), [arrivals] "+m"(arrivals),
                        [values] "+m"(values), [mask] "+m"(mask)
#ifdef _WIN64
                        , [high] "+m"(high)
#endif
                      : [goal] "r"(goal)
                      : "zmm0", "k5", "memory", "cc"
#ifdef _WIN64
                        , "zmm29"
#endif
    );
    if (!budget) return 11;
    if (mask != expected) return 16;
    for (unsigned i = 0; i < 16; ++i) {
        if (values[i] != seed + i) return 12;
#ifdef _WIN64
        if (high[i] != ~(seed + i)) return 17;
#endif
    }
    return 0;
}

__attribute__((target("avx"), noinline))
static DWORD WINAPI hold_register(void *arg) {
    for (unsigned round = 1; round <= 8; ++round) {
        unsigned values[8], goal = 2 * round, budget = 20000000;
        unsigned seed = (arg ? 0x10000 : 0x20000) + 32 * round;
        if (wide) {
            DWORD error = hold_wide(seed, goal);
            if (error) return error;
            continue;
        }
        for (unsigned i = 0; i < 8; ++i) values[i] = seed + i;
        __asm__ volatile ("vmovups %[values], %%ymm0\n\t"
                          RENDEZVOUS
                          "vmovups %%ymm0, %[values]"
                          : [budget] "+&r"(budget), [arrivals] "+m"(arrivals), [values] "+m"(values)
                          : [goal] "r"(goal) : "ymm0", "memory", "cc");
        if (!budget) return 11;
        for (unsigned i = 0; i < 8; ++i)
            if (values[i] != seed + i) return 12;
    }
    return 0;
}

static int switch_test(int avx512) {
    SYSTEM_INFO info = {0};
    GetSystemInfo(&info);
    if (info.dwNumberOfProcessors != 1) return 9;
    wide = avx512;
    HANDLE peer = CreateThread(NULL, 0, hold_register, &info, 0, NULL);
    if (!peer) return 10;
    DWORD local = hold_register(NULL), other;
    if (WaitForSingleObject(peer, 15000) != WAIT_OBJECT_0 ||
        !GetExitCodeThread(peer, &other) || !CloseHandle(peer)) return 13;
    if (local == 12 || other == 12) return 12;
    if (local == 16 || other == 16) return 16;
    if (local == 17 || other == 17) return 17;
    if (local || other || arrivals != 16) return 11;
    if (wide) OutputDebugStringA(sizeof(void *) == 8 ? "Vector K5 ZMM29 OK\n" : "Vector K5 OK\n");
    OutputDebugStringA(wide ? "Vector ZMM0 rounds=8 OK\n" : "Vector YMM0 rounds=8 OK\n");
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 2 || (argc == 2 && strcmp(argv[1], "switch"))) return 14;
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
    if (avx2 && !add_integers()) return 7;
    OutputDebugStringA(avx2 ? "Vector AVX2 eight integers OK\n" : "Vector AVX2 skipped\n");
    if (avx512 && !add_wide()) return 8;
    OutputDebugStringA(avx512 ? "Vector AVX512F sixteen integers OK\n" : "Vector AVX512F skipped\n");
    if (argc == 2) return avx ? switch_test(avx512) : 15;
    return 0;
}
