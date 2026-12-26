// SPDX-License-Identifier: MIT
// HeapWalk over the blocks in use, and the end of a process whose heap is
// damaged. Regions and free blocks are not listed.
#pragma once
typedef struct {
    void *data;
    u32 bytes;
    u8 overhead, region;
    u16 flags;
    uintptr_t handle;
    u32 reserved[3];
} HeapEntry;
enum { HEAP_ENTRY_BUSY = 4, NO_MORE_ENTRIES = 259, STATUS_HEAP_DAMAGED = 0xc0000374 };

static u32 heap_strict; // HeapEnableTerminationOnCorruption, for good
static void heap_damaged(void) {
    if (__atomic_load_n(&heap_strict, __ATOMIC_RELAXED)) {
        OutputDebugStringA("wxe heap: a block was released that is not in use\n");
        ExitProcess(STATUS_HEAP_DAMAGED);
    }
}

static HeapBlock *private_next(PrivateHeap *h, const void *after) {
    unsigned i = 0;
    if (after) {
        HeapBlock *b = *find_block(h, after);
        if (!b) return NULL;
        if (b->next) return b->next;
        i = (unsigned)(bucket(h, after) - h->blocks) + 1;
    }
    while (i < 64 && !h->blocks[i]) ++i;
    return i < 64 ? h->blocks[i] : NULL;
}

int WIN(HeapWalk, 8) HeapWalk(uintptr_t heap, HeapEntry *entry) {
    if (!heap || !entry) {
        SetLastError(87);
        return 0;
    }
    size_t bytes = 0;
    const void *at = entry->data;
    if (heap == GetProcessHeap()) {
        at = process_next(at, &bytes);
    } else {
        lock_heaps();
        PrivateHeap *h = *find_heap(heap);
        HeapBlock *b = h ? private_next(h, at) : NULL;
        at = b ? b + 1 : NULL;
        if (b) bytes = b->bytes;
        unlock_heaps();
        if (!h) {
            SetLastError(6);
            return 0;
        }
    }
    if (!at) {
        SetLastError(NO_MORE_ENTRIES);
        return 0;
    }
    *entry = (HeapEntry){.data = (void *)at, .bytes = (u32)bytes, .flags = HEAP_ENTRY_BUSY};
    return 1;
}
