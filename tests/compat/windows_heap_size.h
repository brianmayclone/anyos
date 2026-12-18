// SPDX-License-Identifier: MIT
// Verify native block lengths, not page-aligned reservation sizes.
#pragma once
#include <stdint.h>
#include <stddef.h>
__declspec(dllimport) void *malloc(size_t);
__declspec(dllimport) void *realloc(void *, size_t);
__declspec(dllimport) void free(void *);
__declspec(dllimport) size_t _msize(void *);
__declspec(dllimport) uintptr_t __stdcall GetProcessHeap(void);
__declspec(dllimport) void *__stdcall HeapAlloc(uintptr_t, unsigned, size_t);
__declspec(dllimport) void *__stdcall HeapReAlloc(uintptr_t, unsigned, void *, size_t);
__declspec(dllimport) size_t __stdcall HeapSize(uintptr_t, unsigned, const void *);
__declspec(dllimport) int __stdcall HeapFree(uintptr_t, unsigned, void *);

static int test_heap_size(void) {
    uintptr_t heap = GetProcessHeap();
    unsigned char *block = malloc(4081);
    if (!block || _msize(block) != 4081 || HeapSize(heap, 1, block) != 4081)
        return 2331;
    block[0] = 15;
    block = realloc(block, 48);
    if (!block || _msize(block) != 48 || block[0] != 15)
        return 2332;
    free(block);
    block = HeapAlloc(heap, 0, 27);
    if (!block || HeapSize(heap, 0, block) != 27 ||
        HeapSize(0, 0, block) != SIZE_MAX || HeapSize(heap, 2, block) != SIZE_MAX ||
        HeapSize(heap, 0, NULL) != SIZE_MAX || HeapSize(heap, 0, block + 1) != SIZE_MAX)
        return 2333;
    block = HeapReAlloc(heap, 0, block, 8195);
    if (!block || HeapSize(heap, 0, block) != 8195 || _msize(block) != 8195 ||
        !HeapFree(heap, 0, block))
        return 2334;
    // More live allocations than fit on one page. Release alternate
    // slots and verify their reuse cannot corrupt a live neighbor.
    unsigned char *slots[257];
    unsigned shared = 0;
    for (unsigned i = 0; i < 257; ++i) {
        slots[i] = HeapAlloc(heap, 8, 113);
        if (!slots[i] || ((uintptr_t)slots[i] & 15) || HeapSize(heap, 0, slots[i]) != 113)
            return 2336;
        if (i && (uintptr_t)slots[i] / 4096 == (uintptr_t)slots[i-1] / 4096)
            ++shared;
        slots[i][112] = (unsigned char)(i + 1);
    }
    if (!shared)
        return 2337;
    for (unsigned i = 0; i < 257; i += 2)
        HeapFree(heap, 0, slots[i]);
    for (unsigned i = 0; i < 257; i += 2) {
        slots[i] = HeapAlloc(heap, 8, 125);
        if (!slots[i] || slots[i][112] || _msize(slots[i]) != 125)
            return 2338;
    }
    for (unsigned i = 0; i < 257; ++i) {
        if ((i & 1) && slots[i][112] != (unsigned char)(i + 1))
            return 2339;
        if (!HeapFree(heap, 0, slots[i]))
            return 2340;
    }
    *_errno() = 0;
    if (_msize(NULL) != SIZE_MAX || *_errno() != 22)
        return 2335;
    return 0;
}
