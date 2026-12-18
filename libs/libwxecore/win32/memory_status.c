// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ system memory queries. The kernel reports KiB.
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
