// SPDX-License-Identifier: MIT
// PE32 private heaps. Keep allocation lists separate from the process heap:
// the address exposed to the caller is past our header, never the address
// used by the native allocator. Validate membership before reading a header.
typedef struct HeapBlock {
    struct HeapBlock *next;
    u32 bytes;
} HeapBlock;

typedef struct PrivateHeap {
    struct PrivateHeap *next;
    u32 flags, maximum, used;
    HeapBlock *blocks[64];
} PrivateHeap;

static PrivateHeap *heaps;
static u32 heaps_busy;
static void lock_heaps(void) {
    while (__atomic_exchange_n(&heaps_busy, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void unlock_heaps(void) { __atomic_store_n(&heaps_busy, 0, __ATOMIC_RELEASE); }

static PrivateHeap **find_heap(u32 handle) {
    PrivateHeap **link = &heaps;
    while (*link && U(*link) != handle)
        link = &(*link)->next;
    return link;
}

static HeapBlock **bucket(PrivateHeap *h, const void *p) {
    return &h->blocks[((U(p) >> 4) ^ (U(p) >> 12)) & 63];
}

static HeapBlock **find_block(PrivateHeap *h, const void *p) {
    HeapBlock **link = bucket(h, p);
    while (*link && *link + 1 != p)
        link = &(*link)->next;
    return link;
}

u32 WIN(HeapCreate, 12) HeapCreate(u32 flags, u32 initial, u32 maximum) {
    // Backing storage is committed on demand. A fixed heap also has a
    // page-rounded upper bound on the total live payload.
    if (flags & ~1u) {
        SetLastError(50); // No SEH allocation failures or executable heaps.
        return 0;
    }
    if ((maximum && initial > maximum) || maximum > UINT32_MAX - 4095) {
        SetLastError(87);
        return 0;
    }
    PrivateHeap *h = calloc(1, sizeof *h);
    if (!h) {
        SetLastError(8);
        return 0;
    }
    h->flags = flags;
    h->maximum = maximum ? (maximum + 4095) & ~4095u : UINT32_MAX;
    lock_heaps();
    h->next = heaps;
    heaps = h;
    unlock_heaps();
    return U(h);
}

int WIN(HeapDestroy, 4) HeapDestroy(u32 handle) {
    lock_heaps();
    PrivateHeap **link = find_heap(handle);
    PrivateHeap *h = *link;
    if (h)
        *link = h->next;
    unlock_heaps();
    if (!h) {
        SetLastError(6);
        return 0;
    }
    for (unsigned i = 0; i < 64; ++i) {
        HeapBlock *b = h->blocks[i];
        while (b) {
            HeapBlock *next = b->next;
            free(b);
            b = next;
        }
    }
    free(h);
    return 1;
}

// Both allocation and reallocation use the native zero-filled allocator.
// A failed resize must leave the old allocation and its accounting intact.
static void *private_resize(u32 handle, void *p, u32 n, u32 flags) {
    lock_heaps();
    PrivateHeap *h = *find_heap(handle);
    HeapBlock **link = h && p ? find_block(h, p) : NULL;
    HeapBlock *old = link ? *link : NULL;
    if (!h || (p && !old)) {
        unlock_heaps();
        SetLastError(87);
        return NULL;
    }
    if (!n)
        n = 1;
    if (flags & 16) {
        int fits = old && old->bytes == n;
        unlock_heaps();
        return fits ? p : NULL;
    }
    u32 other = h->used - (old ? old->bytes : 0);
    if (n <= h->maximum - other && n <= UINT32_MAX - sizeof(HeapBlock)) {
        HeapBlock *next = old ? old->next : NULL;
        HeapBlock *b = realloc(old, n + sizeof *b);
        if (b) {
            if (link)
                *link = next;
            HeapBlock **head = bucket(h, b + 1);
            b->bytes = n;
            b->next = *head;
            *head = b;
            h->used = other + n;
            unlock_heaps();
            return b + 1;
        }
    }
    unlock_heaps();
    SetLastError(8);
    return NULL;
}

static int private_free(u32 handle, void *p) {
    lock_heaps();
    PrivateHeap *h = *find_heap(handle);
    HeapBlock **link = h ? find_block(h, p) : NULL;
    HeapBlock *b = link ? *link : NULL;
    if (b) {
        *link = b->next;
        h->used -= b->bytes;
    }
    unlock_heaps();
    if (!b && (p || !h)) {
        SetLastError(87);
        return 0;
    }
    free(b);
    return 1;
}

u32 wxe_private_size(u32 handle, const void *p) {
    lock_heaps();
    PrivateHeap *h = *find_heap(handle);
    HeapBlock *b = h ? *find_block(h, p) : NULL;
    u32 n = b ? b->bytes : 0;
    unlock_heaps();
    return n;
}
