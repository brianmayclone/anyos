// SPDX-License-Identifier: MIT
// Win64 CRT aligned allocations share the process heap. Keep the original
// pointer in a naturally aligned slot immediately before the payload.
#include <stdint.h>
#include <stddef.h>

__declspec(dllimport) void *GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(void *, unsigned, size_t);
__declspec(dllimport) int HeapFree(void *, unsigned, void *);

__declspec(dllexport) void *_aligned_malloc(size_t size, size_t alignment) {
    // Legacy msvcrt allows a freeable allocation for an empty buffer.
    if (!size) size = 1;
    if (!alignment || (alignment & (alignment - 1))) return NULL;
    if (alignment < sizeof(void *)) alignment = sizeof(void *);
    size_t extra = sizeof(void *) + alignment - 1;
    if (size > SIZE_MAX - extra) return NULL;
    void *base = HeapAlloc(GetProcessHeap(), 0, size + extra);
    if (!base) return NULL;
    void **ptr = (void **)(((uintptr_t)base + extra) & ~(alignment - 1));
    ptr[-1] = base;
    return ptr;
}

__declspec(dllexport) void _aligned_free(void *ptr) {
    if (ptr) HeapFree(GetProcessHeap(), 0, ((void **)ptr)[-1]);
}
