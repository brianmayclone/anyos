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
    struct Region *regions;
} PrivateHeap;

// A heap for code takes its blocks from pages that may be executed. The
// native allocator never hands out such memory. Each region is a row of
// chunks up to its end, and neighbouring free chunks merge during a search.
typedef struct Chunk {
    u32 bytes, taken; // bytes include this header
} Chunk;
typedef struct Region {
    struct Region *next;
    u32 bytes;
} Region;
enum { ENABLE_EXECUTE = 0x40000, REGION = 0x10000 };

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

void *__stdcall VirtualAlloc(void *, u32, u32, u32);
int __stdcall VirtualFree(void *, u32, u32);

// The heap list is locked during these calls.
static HeapBlock *code_alloc(PrivateHeap *h, u32 payload) {
    if (payload > 0x7fff0000)
        return NULL;
    u32 need = (payload + sizeof(HeapBlock) + sizeof(Chunk) + 7) & ~7u;
    for (;;) {
        for (Region *r = h->regions; r; r = r->next) {
            u8 *end = (u8 *)r + r->bytes;
            for (Chunk *c = (Chunk *)(r + 1); (u8 *)c < end; c = (Chunk *)((u8 *)c + c->bytes)) {
                if (c->taken)
                    continue;
                for (Chunk *n; (u8 *)(n = (Chunk *)((u8 *)c + c->bytes)) < end && !n->taken;)
                    c->bytes += n->bytes;
                if (c->bytes < need)
                    continue;
                if (c->bytes - need >= 32) {
                    Chunk *rest = (Chunk *)((u8 *)c + need);
                    *rest = (Chunk){c->bytes - need, 0};
                    c->bytes = need;
                }
                c->taken = 1;
                return (HeapBlock *)(c + 1);
            }
        }
        u32 bytes = (need + sizeof(Region) + REGION - 1) & ~(REGION - 1u);
        Region *r = VirtualAlloc(NULL, bytes, 0x3000, 0x40); // PAGE_EXECUTE_READWRITE
        if (!r)
            return NULL;
        *r = (Region){h->regions, bytes};
        *(Chunk *)(r + 1) = (Chunk){bytes - sizeof *r, 0};
        h->regions = r;
    }
}
static void block_free(PrivateHeap *h, HeapBlock *b) {
    if (h->flags & ENABLE_EXECUTE)
        ((Chunk *)b - 1)->taken = 0;
    else
        free(b);
}
static HeapBlock *block_resize(PrivateHeap *h, HeapBlock *old, u32 n) {
    if (!(h->flags & ENABLE_EXECUTE))
        return realloc(old, n + sizeof *old);
    HeapBlock *b = code_alloc(h, n);
    if (!b)
        return NULL;
    u32 kept = old ? old->bytes < n ? old->bytes : n : 0;
    for (u32 i = 0; i < kept; ++i)
        ((u8 *)(b + 1))[i] = ((u8 *)(old + 1))[i];
    for (u32 i = kept; i < n; ++i)
        ((u8 *)(b + 1))[i] = 0;
    if (old)
        block_free(h, old);
    return b;
}

u32 WIN(HeapCreate, 12) HeapCreate(u32 flags, u32 initial, u32 maximum) {
    // Backing storage is committed on demand. A fixed heap also has a
    // page-rounded upper bound on the total live payload.
    if (flags & ~(1u | ENABLE_EXECUTE)) {
        SetLastError(50); // No SEH allocation failures.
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
    for (Region *r = h->regions; r;) {
        Region *next = r->next;
        VirtualFree(r, 0, 0x8000);
        r = next;
    }
    for (unsigned i = 0; i < 64 && !(h->flags & ENABLE_EXECUTE); ++i) {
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
        HeapBlock *b = block_resize(h, old, n);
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
        block_free(h, b);
    }
    unlock_heaps();
    if (!b && (p || !h)) {
        SetLastError(87);
        return 0;
    }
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
