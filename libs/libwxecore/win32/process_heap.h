// SPDX-License-Identifier: MIT
// Process-local Win64 small blocks. All CRT, Rtl and Win32 routes share
// this DLL instance. Large blocks, full bins and bootstrap allocations
// use the kernel heap. The PE32 address space keeps its existing allocator.
#pragma once

DISPATCH_IMPORT void *VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int VirtualFree(void *, size_t, u32);
DISPATCH_IMPORT void *WxeRawAlloc(size_t);
DISPATCH_IMPORT size_t WxeRawFree(void *);
DISPATCH_IMPORT size_t WxeRawSize(const void *);
DISPATCH_IMPORT void *WxeRawRealloc(void *, size_t);
DISPATCH_IMPORT void *memcpy(void *, const void *, size_t);

// Each size class has the same virtual extent. VirtualAlloc supplies
// zero-filled pages on demand. Physical storage grows with the high-water
// mark of each class, including the out-of-line slot records.
enum { BIN_BYTES = 64 << 20, CHUNK = 1 << 20, MIN_BLOCK = 32, BIN_COUNT = 10,
       MAX_BLOCK = MIN_BLOCK << (BIN_COUNT - 1) };
#define FREE_SLOT 0x80000000u
typedef struct {
    u32 busy, next, head;
} __attribute__((aligned(64))) HeapBin;

typedef struct {
    uint8_t bytes[BIN_COUNT][BIN_BYTES];
    HeapBin bins[BIN_COUNT];
    // Live slots store their requested byte count. A free slot stores
    // FREE_SLOT plus the one-based index of the next slot (0 ends the list).
    // Each successive class has half as many slots as its predecessor.
    u32 records[2 * (BIN_BYTES / MIN_BLOCK)];
} SmallHeap;

static u32 *slot_records(SmallHeap *heap, u32 cls) {
    const u32 total = 2 * (BIN_BYTES / MIN_BLOCK);
    return heap->records + (total - (total >> cls));
}

static SmallHeap *small_heap;
static u32 creating_heap;

static void lock_bin(HeapBin *bin) {
    unsigned spins = 0;
    while (__atomic_load_n(&bin->busy, __ATOMIC_RELAXED) ||
           __atomic_exchange_n(&bin->busy, 1, __ATOMIC_ACQUIRE)) {
        // A preempted owner may have a lower scheduling priority than all
        // its waiters. Stop competing for a timeslice after a short spin.
        if (++spins == 256) {
            Sleep(1);
            spins = 0;
        } else {
            __asm__ volatile ("pause");
        }
    }
}

static void unlock_bin(HeapBin *bin) {
    __atomic_store_n(&bin->busy, 0, __ATOMIC_RELEASE);
}

static SmallHeap *heap_for(const void *p) {
    SmallHeap *heap = __atomic_load_n(&small_heap, __ATOMIC_ACQUIRE);
    if (!heap || (uintptr_t)p - (uintptr_t)heap >= sizeof heap->bytes)
        return NULL;
    return heap;
}

// Inspect and optionally update a live slot under its own bin lock. A
// zero resize is a query. WXE normalizes zero-byte allocations to one.
static size_t slot_size(SmallHeap *heap, const void *p, int drop, size_t resize) {
    size_t off = (uintptr_t)p - (uintptr_t)heap;
    u32 cls = off / BIN_BYTES, stride = MIN_BLOCK << cls;
    if (off % stride)
        return 0;
    u32 slot = (off % BIN_BYTES) / stride;
    HeapBin *bin = &heap->bins[cls];
    u32 *records = slot_records(heap, cls);
    lock_bin(bin);
    u32 size = records[slot];
    if (size & FREE_SLOT)
        size = 0;
    if (drop && size) {
        records[slot] = FREE_SLOT | bin->head;
        bin->head = slot + 1;
    } else if (size && resize && resize <= stride) {
        records[slot] = (u32)resize;
    }
    unlock_bin(bin);
    return size;
}

CRT size_t PoolSize(const void *p) {
    SmallHeap *heap = heap_for(p);
    return heap ? slot_size(heap, p, 0, 0) : WxeRawSize(p);
}

CRT void *PoolAlloc(size_t size) {
    if (!size)
        size = 1;
    // Pool a page-sized class only if the independent mapping would
    // use just as many pages. Leave three-page allocations on their
    // own mappings to avoid reserving an unnecessary fourth page.
    if (size > MAX_BLOCK || (size > 2 * 4096 && size <= 3 * 4096))
        return WxeRawAlloc(size);
    SmallHeap *heap = __atomic_load_n(&small_heap, __ATOMIC_ACQUIRE);
    if (!heap) {
        // Do not block concurrent or reentrant calls during initialization.
        if (__atomic_exchange_n(&creating_heap, 1, __ATOMIC_ACQUIRE))
            return WxeRawAlloc(size);
        // Preserve the address layout and commit only the metadata now.
        // Slot data follows its high-water mark by one chunk at most.
        heap = VirtualAlloc(NULL, sizeof *heap, 0x2000, 4);
        if (!heap || !VirtualAlloc(heap->bins, sizeof *heap - sizeof heap->bytes, 0x1000, 4)) {
            if (heap)
                VirtualFree(heap, 0, 0x8000);
            // Allow a later call to retry after transient memory pressure.
            __atomic_store_n(&creating_heap, 0, __ATOMIC_RELEASE);
            return WxeRawAlloc(size);
        }
        __atomic_store_n(&small_heap, heap, __ATOMIC_RELEASE);
    }
    u32 cls = 0;
    while ((MIN_BLOCK << cls) < size)
        ++cls;
    u32 stride = MIN_BLOCK << cls;
    HeapBin *bin = &heap->bins[cls];
    u32 *records = slot_records(heap, cls);
    lock_bin(bin);
    u32 slot;
    if (bin->head) {
        slot = bin->head - 1;
        bin->head = records[slot] & ~FREE_SLOT;
    } else {
        if (bin->next == BIN_BYTES / stride) {
            unlock_bin(bin);
            return WxeRawAlloc(size);
        }
        slot = bin->next;
        if (slot * stride % CHUNK == 0 &&
            !VirtualAlloc(&heap->bytes[cls][slot * stride], CHUNK, 0x1000, 4)) {
            unlock_bin(bin);
            return WxeRawAlloc(size);
        }
        ++bin->next;
    }
    records[slot] = (u32)size;
    unlock_bin(bin);

    // Keep WXE's zeroing guarantee, including larger requests in a reused slot.
    uint8_t *p = &heap->bytes[cls][slot * stride];
    for (size_t j = 0; j < size; ++j)
        p[j] = 0;
    return p;
}

CRT size_t PoolFree(void *p) {
    if (!p)
        return 1;
    SmallHeap *heap = heap_for(p);
    return heap ? slot_size(heap, p, 1, 0) != 0 : WxeRawFree(p);
}

CRT void *PoolRealloc(void *p, size_t size) {
    if (!p)
        return PoolAlloc(size);
    SmallHeap *heap = heap_for(p);
    if (!heap)
        return WxeRawRealloc(p, size);
    if (!size)
        size = 1;
    size_t old = slot_size(heap, p, 0, size);
    if (!old)
        return NULL;
    // Keep shrinks and growth within a committed slot independent of
    // other bins. A later regrowth must not expose the truncated tail.
    u32 cls = ((uintptr_t)p - (uintptr_t)heap) / BIN_BYTES;
    if (size <= (MIN_BLOCK << cls)) {
        for (size_t j = old; j < size; ++j)
            ((uint8_t *)p)[j] = 0;
        return p;
    }
    void *result = PoolAlloc(size);
    if (result) {
        memcpy(result, p, old < size ? old : size);
        PoolFree(p);
    }
    return result;
}

CRT void *PoolCalloc(size_t count, size_t size) {
    return size && count > SIZE_MAX / size ? NULL : PoolAlloc(count * size);
}

CRT void *PoolHeapAlloc(uintptr_t heap, u32 flags, size_t size) {
    return PoolAlloc(size);
}

CRT void *PoolHeapRealloc(uintptr_t heap, u32 flags, void *p, size_t size) {
    return PoolRealloc(p, size);
}

CRT int PoolHeapFree(uintptr_t heap, u32 flags, void *p) {
    return PoolFree(p);
}

CRT void *PoolLocalFree(void *p) {
    return PoolFree(p) ? NULL : p;
}
