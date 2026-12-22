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
    const uint32_t *words;
} Bitmap;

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
