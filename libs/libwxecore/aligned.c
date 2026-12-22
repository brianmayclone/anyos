// SPDX-License-Identifier: MIT
// CRT aligned allocations share the process heap. Keep the original
// pointer in a naturally aligned slot immediately before the payload.
#include <stdint.h>
#include <stddef.h>

typedef struct { size_t size; void *base; } Aligned;

#ifdef _M_IX86
#define IMPORT(type) type __stdcall
#else
#define IMPORT(type) __declspec(dllimport) type
#endif
IMPORT(void *) GetProcessHeap(void);
IMPORT(void *) HeapAlloc(void *, unsigned, size_t);
IMPORT(int) HeapFree(void *, unsigned, void *);

__declspec(dllexport) void *_aligned_malloc(size_t size, size_t alignment) {
    // Legacy msvcrt allows a freeable allocation for an empty buffer.
    if (!size) size = 1;
    if (!alignment || (alignment & (alignment - 1))) return NULL;
    if (alignment < sizeof(void *)) alignment = sizeof(void *);
    size_t extra = sizeof(Aligned) + alignment - 1;
    if (size > SIZE_MAX - extra) return NULL;
    void *base = HeapAlloc(GetProcessHeap(), 0, size + extra);
    if (!base) return NULL;
    void **ptr = (void **)(((uintptr_t)base + extra) & ~(alignment - 1));
    ((Aligned *)ptr)[-1] = (Aligned){size, base};
    return ptr;
}

__declspec(dllexport) void _aligned_free(void *ptr) {
    if (ptr) HeapFree(GetProcessHeap(), 0, ((Aligned *)ptr)[-1].base);
}

__declspec(dllexport) void *_aligned_realloc(void *ptr, size_t size, size_t alignment) {
    if (!ptr) return _aligned_malloc(size, alignment);
    if (!size) {
        _aligned_free(ptr);
        return NULL;
    }
    void *next = _aligned_malloc(size, alignment);
    if (!next) return NULL;
    size_t old = ((Aligned *)ptr)[-1].size;
    for (size_t i = 0; i < (old < size ? old : size); ++i)
        ((unsigned char *)next)[i] = ((unsigned char *)ptr)[i];
    _aligned_free(ptr);
    return next;
}
