// SPDX-License-Identifier: MIT
#include "resource_write.h"
#include <stddef.h>
#ifdef _M_IX86
size_t __stdcall VirtualQuery(const void *, void *, size_t);
int __stdcall VirtualProtect(void *, size_t, uint32_t, uint32_t *);
#else
__declspec(dllimport) size_t VirtualQuery(const void *, void *, size_t);
__declspec(dllimport) int VirtualProtect(void *, size_t, uint32_t, uint32_t *);
#endif

typedef struct {
    uintptr_t base, allocation;
    uint32_t allocation_protect;
    size_t size;
    uint32_t state, protect, type;
} ResourceRegion;
_Static_assert(sizeof(ResourceRegion) == (sizeof(void *) == 8 ? 48 : 28), "MEMORY_BASIC_INFORMATION");

int wxe_make_resource_writable(uint32_t code, uintptr_t kind, uintptr_t address) {
    enum { WRITE = 1, COMMITTED = 0x1000, IMAGE = 0x1000000, READ_ONLY = 2, READ_WRITE = 4, RESOURCES = 2 };
    ResourceRegion r;
    if (code != 0xc0000005u || kind != WRITE || !VirtualQuery((void *)address, &r, sizeof r) ||
        r.state != COMMITTED || r.type != IMAGE || r.protect != READ_ONLY)
        return 0;
    const uint8_t *image = (const uint8_t *)r.allocation;
    if (*(const uint16_t *)image != 0x5a4d) return 0;
    const uint8_t *header = image + *(const uint32_t *)(image + 60) + 24;
    const uint32_t *place = (const uint32_t *)(header + (*(const uint16_t *)header == 0x20b ? 112 : 96)) + 2 * RESOURCES;
    uintptr_t offset = address - r.allocation;
    uint32_t old;
    return place[0] && offset >= place[0] && offset - place[0] < place[1] &&
           VirtualProtect((void *)address, 1, READ_WRITE, &old);
}
