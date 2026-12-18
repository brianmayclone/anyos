// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ processor and memory queries. The kernel reports KiB.
#include "dispatcher.h"

typedef struct {
    uint64_t installed, managed, free, used, load;
} Stats;
#ifdef _M_IX86
static u32 WxeMemoryStats(Stats *s, u32 size) { return wxe_call(0x2b0, U(s), size, 0, 0); }
#else
DISPATCH_IMPORT u32 WxeMemoryStats(Stats *, u32);
#endif

typedef struct {
    u32 length, load;
    uint64_t total, available, commit_limit, commit_free, space, unallocated, extended;
} MemoryStatus;
_Static_assert(sizeof(MemoryStatus) == 64, "MEMORYSTATUSEX");

int WIN(GlobalMemoryStatusEx, 4) GlobalMemoryStatusEx(MemoryStatus *out) {
    if (!out || out->length != sizeof *out) {
        SetLastError(87);
        return 0;
    }
    Stats s = {0};
    if (!WxeMemoryStats(&s, sizeof s) || !s.managed) {
        SetLastError(5);
        return 0;
    }
    // Same bounds as GetSystemInfo. Page accounting is an estimate for
    // virtual space, since it excludes reservations without physical pages.
    uint64_t space = (sizeof(void *) == 4 ? 0x80000000ULL : 0x800000000000ULL) - 0x20000;
    uint64_t used = s.used << 10;
    uint64_t available = s.free << 10, total = s.managed << 10;
    *out = (MemoryStatus){sizeof *out, (u32)s.load, total, available, total, available,
                          space, used < space ? space - used : 0, 0};
    return 1;
}

int WIN(GetPhysicallyInstalledSystemMemory, 4) GetPhysicallyInstalledSystemMemory(uint64_t *kib) {
    if (!kib) {
        SetLastError(87);
        return 0;
    }
    Stats memory = {0};
    if (!WxeMemoryStats(&memory, sizeof memory) || !memory.installed || memory.installed < memory.managed) {
        SetLastError(13); // missing or inconsistent firmware data
        return 0;
    }
    *kib = memory.installed;
    return 1;
}

int WIN(GetSystemPowerStatus, 4) GetSystemPowerStatus(u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    // No battery telemetry or battery-saver policy is available yet.
    out[0] = 0x00ffffff; // AC, battery flags and percentage unknown
    out[1] = out[2] = UINT32_MAX;
    return 1;
}

int WIN(IsProcessorFeaturePresent, 4) IsProcessorFeaturePresent(u32 id) {
    u32 a, b, c, d;
    __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1));
    switch (id) {
    case 2:
        return (d >> 8) & 1; // CMPXCHG8B
    case 3:
        return (d >> 23) & 1; // MMX
    case 6:
        return (d >> 25) & 1; // SSE
    case 8:
        return (d >> 4) & 1; // TSC
    case 9:
        return 1; // PAE is required by long mode
    case 10:
        return (d >> 26) & 1; // SSE2
    case 13:
        return c & 1; // SSE3
    case 17:
        return (c >> 27) & 1; // OSXSAVE
    case 28:
        return (c >> 30) & 1; // RDRAND
    case 36:
        return (c >> 9) & 1; // SSSE3
    case 37:
        return (c >> 19) & 1; // SSE4.1
    case 38:
        return (c >> 20) & 1; // SSE4.2
    default:
        return 0;
    }
}
