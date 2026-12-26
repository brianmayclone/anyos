// SPDX-License-Identifier: MIT
// The caches of the processor as Windows describes them, for PE32 and PE32+.
// The memory management of .NET takes its size of a generation from here, and
// with no cache at all it cleans up after every 256 KB.
#pragma once
#include <stdint.h>

// CACHE_DESCRIPTOR. The part up to `kind` also begins a CACHE_RELATIONSHIP.
typedef struct {
    uint8_t level, ways; // 0xff: fully associative
    uint16_t line;
    uint32_t size, kind;
} CacheDescriptor;
_Static_assert(sizeof(CacheDescriptor) == 12, "CACHE_DESCRIPTOR ABI");
enum { CACHE_UNIFIED, CACHE_CODE, CACHE_DATA };
enum { CACHE_LIMIT = 8 };
typedef struct {
    CacheDescriptor is;
    unsigned share; // logical processors with a part in one of these
} ProcessorCache;

static inline void cache_cpuid(uint32_t leaf, uint32_t index, uint32_t r[4]) {
    __asm__ volatile("cpuid" : "=a"(r[0]), "=b"(r[1]), "=c"(r[2]), "=d"(r[3]) : "a"(leaf), "c"(index));
}

// Intel leaf 4 and AMD leaf 0x8000001d have the same layout.
static inline unsigned listed_caches(uint32_t leaf, ProcessorCache *out) {
    unsigned n = 0;
    for (uint32_t i = 0; n < CACHE_LIMIT && i < 16; ++i) {
        uint32_t r[4];
        cache_cpuid(leaf, i, r);
        uint32_t type = r[0] & 31;
        if (!type) break;
        if (type > 3) continue;
        uint32_t line = (r[1] & 0xfff) + 1, parts = (r[1] >> 12 & 0x3ff) + 1, ways = (r[1] >> 22) + 1;
        uint64_t size = (uint64_t)line * parts * ways * ((uint64_t)r[2] + 1);
        if (!size || size > UINT32_MAX) continue;
        out[n++] = (ProcessorCache){{(uint8_t)(r[0] >> 5 & 7), (r[0] & 1 << 9) || ways > 254 ? 0xff : (uint8_t)ways, (uint16_t)line,
                                     (uint32_t)size, type == 1 ? CACHE_DATA : type == 2 ? CACHE_CODE : CACHE_UNIFIED},
                                    (r[0] >> 14 & 0xfff) + 1};
    }
    return n;
}

// Ways of a level 2 or 3 cache in the older leaves of AMD.
static inline uint8_t amd_ways(uint32_t code) {
    static const uint8_t ways[16] = {0, 1, 2, 3, 4, 6, 8, 0, 16, 0, 32, 48, 64, 96, 128, 0xff};
    return ways[code & 15];
}

// Returns how many caches there are, 0 if the processor does not tell.
static inline unsigned processor_caches(ProcessorCache out[CACHE_LIMIT]) {
    uint32_t r[4], highest, extended;
    unsigned n;
    cache_cpuid(0, 0, r);
    highest = r[0];
    const int amd = r[2] == 0x444d4163 || r[2] == 0x656e6975; // AuthenticAMD, HygonGenuine
    if (!amd) return highest >= 4 ? listed_caches(4, out) : 0;
    cache_cpuid(0x80000000u, 0, r);
    extended = r[0];
    if (extended >= 0x8000001du) {
        cache_cpuid(0x80000001u, 0, r);
        if (r[2] & 1 << 22 && (n = listed_caches(0x8000001du, out))) return n; // TopologyExtensions
    }
    if (extended < 0x80000006u) return 0;
    n = 0;
    cache_cpuid(0x80000005u, 0, r);
    if (r[2] >> 24) out[n++] = (ProcessorCache){{1, (uint8_t)(r[2] >> 16), r[2] & 0xff, (r[2] >> 24) << 10, CACHE_DATA}, 1};
    if (r[3] >> 24) out[n++] = (ProcessorCache){{1, (uint8_t)(r[3] >> 16), r[3] & 0xff, (r[3] >> 24) << 10, CACHE_CODE}, 1};
    cache_cpuid(0x80000006u, 0, r);
    if (r[2] >> 16) out[n++] = (ProcessorCache){{2, amd_ways(r[2] >> 12), r[2] & 0xff, (r[2] >> 16) << 10, CACHE_UNIFIED}, 1};
    if (r[3] >> 18) out[n++] = (ProcessorCache){{3, amd_ways(r[3] >> 12), r[3] & 0xff, (r[3] >> 18) << 19, CACHE_UNIFIED}, ~0u};
    return n;
}

// Every processor counts as a core of its own here, so the caches of a core
// belong to one processor. Only the last level is shared, by neighbours.
static inline unsigned cache_width(const ProcessorCache *cache, unsigned processors) {
    unsigned share = cache->is.level < 3 ? 1 : cache->share;
    return share < processors ? share : processors;
}

// Takes the next `width` processors out of `*rest`.
static inline uintptr_t next_processors(uintptr_t *rest, unsigned width) {
    uintptr_t taken = 0;
    for (; width && *rest; --width) {
        taken |= *rest & -*rest;
        *rest &= *rest - 1;
    }
    return taken;
}

static inline unsigned cache_rows(const ProcessorCache *caches, unsigned n, unsigned processors) {
    unsigned rows = 0;
    for (unsigned i = 0; i < n; ++i) {
        unsigned width = cache_width(caches + i, processors);
        rows += (processors + width - 1) / width;
    }
    return rows;
}
