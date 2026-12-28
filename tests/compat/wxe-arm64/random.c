// SPDX-License-Identifier: MIT
// Exercise both DLL entry points across the kernel's 256-byte draw limit.
typedef unsigned U32;
#define IMPORT __declspec(dllimport)
IMPORT U32 BCryptGenRandom(unsigned long long, void *, U32, U32);
IMPORT unsigned char SystemFunction036(void *, U32);
IMPORT __declspec(noreturn) void ExitProcess(U32);

void mainCRTStartup(void) {
    static unsigned char first[514], second[514];
    first[513] = second[513] = 0xa5;
    if (BCryptGenRandom(0, first, 513, 2)) ExitProcess(61);
    if (!SystemFunction036(second, 513)) ExitProcess(62);
    if (first[513] != 0xa5 || second[513] != 0xa5) ExitProcess(63);
    U32 a = 0, b = 0, different = 0;
    for (U32 i = 0; i < 513; ++i) {
        a |= first[i];
        b |= second[i];
        different |= first[i] ^ second[i];
    }
    if (!a || !b || !different) ExitProcess(64);
    if (BCryptGenRandom(0x81, second, 32, 0)) ExitProcess(65);
    if (BCryptGenRandom(1, first, 32, 2) != 0xc000000d ||
        BCryptGenRandom(0, first, 32, 0) != 0xc0000008 ||
        SystemFunction036(0, 1)) ExitProcess(66);
    ExitProcess(42);
}
