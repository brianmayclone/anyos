// SPDX-License-Identifier: MIT
// Optional WXE probe. RCpc permits LDAPR, but crossing a 16-byte boundary
// also depends on the processor and OS alignment policy.
#include <stdint.h>
__declspec(dllimport) int IsProcessorFeaturePresent(uint32_t);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(uint32_t);

static _Alignas(64) unsigned char storage[128];

static __declspec(noinline) int round_trip(unsigned offset, uint32_t value) {
    unsigned char *p = storage + offset;
    p[-1] = 0x5a;
    p[4] = 0xa5;
    uint32_t result;
    __asm__ volatile(".arch_extension rcpc\n"
                     "stlr %w1, [%2]\n"
                     "ldapr %w0, [%2]\n"
                     : "=r"(result) : "r"(value), "r"(p) : "memory");
    return result == value && p[-1] == 0x5a && p[4] == 0xa5 &&
           p[0] == (uint8_t)value && p[1] == (uint8_t)(value >> 8) &&
           p[2] == (uint8_t)(value >> 16) && p[3] == (uint8_t)(value >> 24);
}

void mainCRTStartup(void) {
    if (!IsProcessorFeaturePresent(45)) ExitProcess(77); // PF_ARM_V83_LRCPC
    __try {
        if (!round_trip(14, 0x1234abcd)) ExitProcess(51);
        if (!round_trip(62, 0x89abcdef)) ExitProcess(52);
    } __except (_exception_code() == 0x80000002u) {
        ExitProcess(78); // STATUS_DATATYPE_MISALIGNMENT
    }
    ExitProcess(42);
}
