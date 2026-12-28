// SPDX-License-Identifier: MIT
// Handle 1 is the kernel-backed process heap. The other handles point at
// independent, page-backed heaps tracked by the shared Windows allocator.
#include <stddef.h>
#include <stdint.h>
typedef U8 u8;
IMPORT const void *WxeRawNext(const void *);
void OutputDebugStringA(const char *);
void ExitProcess(U32);
U32 GetCurrentThreadId(void);

static Critical heap_gate = {.count = -1};
static void lock_heaps(void) { EnterCriticalSection(&heap_gate); }
static void unlock_heaps(void) { LeaveCriticalSection(&heap_gate); }
#include "private_native.h"

EXPORT uintptr_t GetProcessHeap(void) { return 1; }
EXPORT U32 GetProcessHeaps(U32 capacity, uintptr_t *out) {
    lock_heaps();
    U32 count = 1;
    for (PrivateHeap *h = heaps; h; h = h->next) ++count;
    if (out && capacity >= count) {
        *out++ = GetProcessHeap();
        for (PrivateHeap *h = heaps; h; h = h->next) *out++ = (word)h;
    }
    unlock_heaps();
    return count;
}

static const void *process_next(const void *after, size_t *bytes) {
    lock_heaps();
    const void *p = WxeRawNext(after);
    *bytes = p ? WxeRawSize(p) : 0;
    unlock_heaps();
    return p;
}
#include "../win32/heap_walk.h"

// One recursive gate, with an explicit lock count per heap. A mismatched
// unlock must not release another heap's lock or an internal critical section.
static U32 process_locks;
static U32 *depth(word heap) {
    if (heap == GetProcessHeap()) return &process_locks;
    PrivateHeap *h = *find_heap(heap);
    return h ? &h->locks : NULL;
}
EXPORT int HeapLock(word heap) {
    lock_heaps();
    U32 *locks = depth(heap);
    if (!locks) {
        unlock_heaps();
        SetLastError(6);
        return 0;
    }
    ++*locks;
    return 1;
}
EXPORT int HeapUnlock(word heap) {
    if ((word)__atomic_load_n(&heap_gate.owner, __ATOMIC_RELAXED) != GetCurrentThreadId()) {
        SetLastError(158);
        return 0;
    }
    U32 *locks = depth(heap);
    if (!locks || !*locks) {
        SetLastError(locks ? 158 : 6);
        return 0;
    }
    --*locks;
    unlock_heaps();
    return 1;
}

EXPORT void *HeapAlloc(word heap, U32 flags, size_t bytes) {
    if (heap != GetProcessHeap()) return private_resize(heap, NULL, bytes, flags);
    lock_heaps();
    void *p = WxeRawAlloc(bytes);
    unlock_heaps();
    return p;
}
EXPORT void *HeapReAlloc(word heap, U32 flags, void *p, size_t bytes) {
    if (!p) { SetLastError(87); return NULL; }
    if (heap != GetProcessHeap()) return private_resize(heap, p, bytes, flags);
    lock_heaps();
    // In-place-only cannot fall through to the moving kernel reallocator.
    void *next = flags & 16 ? (WxeRawSize(p) == (bytes ? bytes : 1) ? p : NULL)
                            : WxeRawRealloc(p, bytes);
    unlock_heaps();
    return next;
}
EXPORT int HeapFree(word heap, U32 flags, void *p) {
    (void)flags;
    int ok;
    if (heap == GetProcessHeap()) {
        lock_heaps();
        ok = WxeRawFree(p);
        unlock_heaps();
    } else {
        ok = private_free(heap, p);
    }
    if (!ok) {
        SetLastError(87);
        heap_damaged();
    }
    return ok;
}
EXPORT size_t HeapSize(word heap, U32 flags, const void *p) {
    size_t n = 0;
    if (!(flags & ~1u)) {
        if (heap == GetProcessHeap()) {
            lock_heaps();
            n = WxeRawSize(p);
            unlock_heaps();
        } else {
            n = wxe_private_size(heap, p);
        }
    }
    if (!n) SetLastError(87);
    return n ? n : SIZE_MAX;
}
EXPORT int HeapValidate(word heap, U32 flags, const void *p) {
    if (p) return HeapSize(heap, flags, p) != SIZE_MAX;
    lock_heaps();
    int valid = !(flags & ~1u);
    if (valid && heap != GetProcessHeap()) {
        PrivateHeap *h = *find_heap(heap);
        valid = h && h->used <= h->maximum;
        // Check the accounting and each live block against its region
        // chunk. The decreasing byte count also bounds a cyclic list.
        size_t remaining = h ? h->used : 0;
        for (unsigned i = 0; valid && i < 64; ++i) {
            for (HeapBlock *b = h->blocks[i]; b; b = b->next) {
                Chunk *c = (Chunk *)b - 1;
                if (bucket(h, b + 1) != h->blocks + i || !b->bytes || b->bytes > remaining ||
                    !c->taken || c->bytes < sizeof *c + sizeof *b ||
                    b->bytes > c->bytes - sizeof *c - sizeof *b) {
                    valid = 0;
                    break;
                }
                remaining -= b->bytes;
            }
        }
        valid = valid && !remaining;
    }
    unlock_heaps();
    if (!valid) SetLastError(87);
    return valid;
}
EXPORT int HeapSetInformation(word heap, U32 kind, const U32 *value, size_t bytes) {
    if (kind == 1 && !value && !bytes) {
        __atomic_store_n(&heap_strict, 1, __ATOMIC_RELAXED);
        return 1;
    }
    if (!HeapValidate(heap, 0, NULL)) { SetLastError(6); return 0; }
    // Only the process allocator pools small blocks by size class.
    if (!kind && value && bytes == 4 && *value == 2 && heap == GetProcessHeap()) return 1;
    SetLastError(87);
    return 0;
}
EXPORT int HeapQueryInformation(word heap, U32 kind, U32 *value, size_t bytes, size_t *required) {
    if (kind || !HeapValidate(heap, 0, NULL)) { SetLastError(87); return 0; }
    if (required) *required = sizeof(U32);
    if (!value || bytes < sizeof(U32)) { SetLastError(122); return 0; }
    *value = heap == GetProcessHeap() ? 2 : 0;
    return 1;
}
