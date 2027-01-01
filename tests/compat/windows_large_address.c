// SPDX-License-Identifier: MIT
// The address space of a 32-bit program: 4 GiB for a large-address aware one
// (LARGE), 2 GiB for every other one. What it is told must match.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef struct { uint32_t cpu, page; uint8_t *least, *most; uint32_t rest[5]; } SystemInfo;
typedef struct { uint32_t length, load; uint64_t total, available, commit, commit_free, space, unallocated, extended; } MemoryStatus;
typedef struct { uint8_t *base, *start; uint32_t initial, size, state, protection, type; } Region;
API uint8_t *VirtualAlloc(void *, uint32_t, uint32_t, uint32_t);
API int VirtualFree(void *, uint32_t, uint32_t);
API uint32_t VirtualQuery(const void *, Region *, uint32_t);
API void GetSystemInfo(SystemInfo *);
API int GlobalMemoryStatusEx(MemoryStatus *);
API uint32_t NtQuerySystemInformation(uint32_t, void *, uint32_t, uint32_t *);
API void ExitProcess(uint32_t);
enum { BLOCK = 16 << 20, RESERVE = 0x2000, COMMIT = 0x1000, RELEASE = 0x8000 };
static uint8_t *blocks[256];

void mainCRTStartup(void) {
    const uint32_t end = LARGE ? 0xffff0000u : 0x7fff0000u;
    SystemInfo info;
    GetSystemInfo(&info);
    if ((uint32_t)info.most != end - 1) ExitProcess(1);
    uint32_t basic[11], used = 0;
    if (NtQuerySystemInformation(0, basic, sizeof basic, &used) || used != sizeof basic ||
        basic[8] != end - 1) ExitProcess(11);
    unsigned n = 0;
    uint8_t *top = 0;
    while (n < 256 && (blocks[n] = VirtualAlloc(0, BLOCK, RESERVE, 4))) {
        if ((uint32_t)blocks[n] > end - BLOCK) ExitProcess(2);
        if ((uintptr_t)blocks[n] > (uintptr_t)top) top = blocks[n];
        ++n;
    }
    // Images, stacks and the runtime take some of it.
    if (n < (LARGE ? 230 : 100)) ExitProcess(3);
    if (LARGE && (uint32_t)top < 0xf0000000u) ExitProcess(4);
    // The system reads and writes there as well.
    if (!VirtualAlloc(top, BLOCK, COMMIT, 4)) ExitProcess(5);
    for (uint32_t i = 0; i < BLOCK; i += 4096) top[i] = (uint8_t)(i >> 12);
    for (uint32_t i = 0; i < BLOCK; i += 4096)
        if (top[i] != (uint8_t)(i >> 12)) ExitProcess(6);
    MemoryStatus *status = (void *)(top + BLOCK - sizeof *status);
    status->length = sizeof *status;
    if (!GlobalMemoryStatusEx(status) || status->space != (LARGE ? 0xfffe0000u : 0x7ffe0000u)) ExitProcess(7);
    Region *region = (void *)top;
    if (VirtualQuery(top + 4096, region, sizeof *region) != sizeof *region || region->start != top ||
        region->state != COMMIT) ExitProcess(8);
    if (!VirtualFree(top, 0, RELEASE) || VirtualAlloc(top, BLOCK, RESERVE, 4) != top) ExitProcess(9);
    for (unsigned i = 0; i < n; ++i)
        if (!VirtualFree(blocks[i], 0, RELEASE)) ExitProcess(10);
    ExitProcess(0);
}
