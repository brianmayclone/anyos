// SPDX-License-Identifier: MIT
// Run-time library bitmaps. Bit 0 is the lowest bit of the first word.
#include <stdint.h>
#ifdef _M_IX86
#define EXPORT __stdcall
#else
#define EXPORT __declspec(dllexport)
#endif

typedef struct {
    uint32_t size;
    uint32_t *words;
} Bitmap;

#ifndef _M_IX86
EXPORT void RtlInitializeBitMap(Bitmap *map, uint32_t *words, uint32_t size) { *map = (Bitmap){size, words}; }

static void fill(Bitmap *map, uint32_t at, uint32_t count, int set) {
    if (at >= map->size) return;
    if (count > map->size - at) count = map->size - at;
    while (count) {
        uint32_t shift = at % 32, bits = 32 - shift < count ? 32 - shift : count;
        uint32_t mask = (bits == 32 ? ~0u : (1u << bits) - 1) << shift;
        if (set) map->words[at / 32] |= mask;
        else map->words[at / 32] &= ~mask;
        at += bits;
        count -= bits;
    }
}
EXPORT void RtlSetBits(Bitmap *map, uint32_t at, uint32_t count) { fill(map, at, count, 1); }
EXPORT void RtlClearBits(Bitmap *map, uint32_t at, uint32_t count) { fill(map, at, count, 0); }
EXPORT void RtlSetAllBits(Bitmap *map) { fill(map, 0, map->size, 1); }
EXPORT void RtlClearAllBits(Bitmap *map) { fill(map, 0, map->size, 0); }
#endif

EXPORT uint32_t RtlNumberOfSetBits(const Bitmap *map) {
    uint32_t total = 0;
    for (uint32_t i = 0; i < map->size / 32; ++i) total += (uint32_t)__builtin_popcount(map->words[i]);
    if (map->size % 32) total += (uint32_t)__builtin_popcount(map->words[map->size / 32] << (32 - map->size % 32));
    return total;
}

// The first position at or after `at` whose bit differs from `skip`.
static uint32_t advance(const Bitmap *map, uint32_t at, uint32_t skip) {
    while (at < map->size) {
        uint32_t word = (map->words[at / 32] ^ (skip ? ~0u : 0)) >> (at % 32);
        if (word) {
            at += (uint32_t)__builtin_ctz(word);
            return at < map->size ? at : map->size;
        }
        uint32_t step = 32 - at % 32;
        if (step >= map->size - at) return map->size;
        at += step;
    }
    return map->size;
}

EXPORT uint32_t RtlFindNextForwardRunClear(const Bitmap *map, uint32_t from, uint32_t *start) {
    uint32_t first = advance(map, from, 1);
    if (first >= map->size) {
        *start = from;
        return 0;
    }
    *start = first;
    return advance(map, first, 0) - first;
}

#ifndef _M_IX86
// The first run of `count` clear bits at or after the byte of `hint`, then
// from the start. A search for no bits succeeds at the hint itself.
EXPORT uint32_t RtlFindClearBits(const Bitmap *map, uint32_t count, uint32_t hint) {
    uint32_t from = hint < map->size ? hint & ~7u : 0;
    if (!count) return from;
    for (uint32_t at = from; at < map->size;) {
        uint32_t start, run = RtlFindNextForwardRunClear(map, at, &start);
        if (!run) break;
        if (run >= count) return start;
        at = start + run;
    }
    return from ? RtlFindClearBits(map, count, 0) : ~0u;
}
EXPORT uint32_t RtlFindClearBitsAndSet(Bitmap *map, uint32_t count, uint32_t hint) {
    uint32_t at = RtlFindClearBits(map, count, hint);
    if (at != ~0u) fill(map, at, count, 1);
    return at;
}
#endif
