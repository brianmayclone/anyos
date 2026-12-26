// SPDX-License-Identifier: MIT
// The process heap of PE32 programs, without a system call for most blocks.
//
// Blocks up to SMALL_MAX come from areas with slots of one size, blocks up to
// MEDIUM_MAX from areas that hand out whole pages. Larger blocks are mappings
// of the kernel heap with an exact end. As under Windows, memory goes on behind
// a block below that size: some programs read a little past their data.
//
// Records of the blocks lie apart from them, behind the readable tail of the
// area. New memory is zero. A block that is used again is cleared.
#pragma once

typedef struct Area {
    struct Area *next, *prev; // areas of the class with room, or unused areas
    uintptr_t base;
    u32 bytes, whole;         // the part with blocks, and the whole mapping
    u32 class, stride, slots;
    u32 used;                 // slots that were in use at least once
    u32 head;                 // small: first free slot plus one
    u32 live;
    u32 widest;               // medium: no free run is longer
    int listed;
    u32 *records;             // requested bytes, or FREE_SLOT plus the next slot
    u16 *runs, *ends;         // medium: length at the first page, and at the last of a free run
} Area;

enum {
    HEAP_PAGE = 4096, GRANULE = 1 << 16, GRANULES = 1 << 16,
    SMALL_MAX = 32 << 10, MEDIUM_MAX = 512 << 10,
    MEDIUM = 40, CLASSES = MEDIUM + 1,
    MEDIUM_BYTES = 4 << 20
};
#define FREE_SLOT 0x80000000u

typedef struct {
    u32 busy;
    u32 empty; // areas without a block; one stays for the next blocks
    Area *room;
} __attribute__((aligned(64))) HeapClass;
static HeapClass classes[CLASSES];
static Area **owners;    // the area of each 64 KiB of the address space
static Area *spare;      // records of areas for later use
static u32 areas_busy, owners_made;

static void heap_enter(u32 *busy) {
    for (unsigned spins = 0; __atomic_load_n(busy, __ATOMIC_RELAXED) || __atomic_exchange_n(busy, 1, __ATOMIC_ACQUIRE);) {
        // The owner may have a lower priority than all that wait for it.
        if (++spins % 256) __asm__ volatile("pause");
        else Sleep(1);
    }
}
static void heap_leave(u32 *busy) { __atomic_store_n(busy, 0, __ATOMIC_RELEASE); }

// 16 to 128 in steps of 16, then four sizes for each doubling.
static u32 size_class(u32 n) {
    if (n <= 128) return n ? (n - 1) / 16 : 0;
    u32 top = 31 - __builtin_clz(n - 1);
    return 8 + (top - 7) * 4 + ((n - 1) >> (top - 2) & 3);
}
static u32 class_size(u32 c) {
    if (c < 8) return (c + 1) * 16;
    u32 top = (c - 8) / 4 + 7;
    return (1u << top) + ((c - 8) % 4 + 1) * (1u << (top - 2));
}

static void clear(void *p, size_t n) {
    __asm__ volatile("rep stosb" : "+D"(p), "+c"(n) : "a"(0) : "memory");
}

static Area *area_of(const void *p) {
    Area **map = __atomic_load_n(&owners, __ATOMIC_ACQUIRE);
    return map ? __atomic_load_n(&map[(uintptr_t)p / GRANULE % GRANULES], __ATOMIC_ACQUIRE) : NULL;
}

static void room_add(HeapClass *k, Area *a) {
    if (a->listed) return;
    a->listed = 1, a->prev = NULL, a->next = k->room;
    if (k->room) k->room->prev = a;
    k->room = a;
}
static void room_drop(HeapClass *k, Area *a) {
    if (!a->listed) return;
    a->listed = 0;
    if (a->next) a->next->prev = a->prev;
    if (a->prev) a->prev->next = a->next;
    else k->room = a->next;
}

static Area *area_record(void) {
    if (!spare) {
        enum { COUNT = GRANULE / sizeof(Area) };
        Area *more = VirtualAlloc(NULL, GRANULE, 0x3000, 4);
        if (!more) return NULL;
        for (unsigned i = 0; i < COUNT; i++) more[i].next = spare, spare = more + i;
    }
    Area *a = spare;
    spare = a->next;
    return a;
}

// The lock of the class is held.
static Area *area_new(HeapClass *k, u32 class) {
    u32 stride = class == MEDIUM ? HEAP_PAGE : class_size(class);
    u32 bytes = class == MEDIUM ? MEDIUM_BYTES : stride <= 2048 ? 256 << 10 : 1 << 20;
    u32 slots = bytes / stride, tail = class == MEDIUM || stride > 2048 ? GRANULE : 2 * HEAP_PAGE;
    u32 records = slots * (class == MEDIUM ? 8 : 4);
    u32 whole = (bytes + tail + records + GRANULE - 1) & ~(u32)(GRANULE - 1);
    heap_enter(&areas_busy);
    if (!owners_made) {
        __atomic_store_n(&owners, VirtualAlloc(NULL, GRANULES * sizeof *owners, 0x3000, 4), __ATOMIC_RELEASE);
        owners_made = 1;
    }
    Area *a = owners ? area_record() : NULL;
    uintptr_t base = a ? (uintptr_t)VirtualAlloc(NULL, whole, 0x3000, 4) : 0;
    if (!base || base % GRANULE) {
        if (base) VirtualFree((void *)base, 0, 0x8000);
        if (a) a->next = spare, spare = a;
        heap_leave(&areas_busy);
        return NULL;
    }
    heap_leave(&areas_busy);
    *a = (Area){.base = base, .bytes = bytes, .whole = whole, .class = class, .stride = stride, .slots = slots,
                .records = (u32 *)(base + bytes + tail)};
    if (class == MEDIUM) {
        a->runs = (u16 *)(a->records + slots), a->ends = a->runs + slots;
        a->runs[0] = a->ends[slots - 1] = slots, a->widest = slots;
    }
    for (u32 at = 0; at < bytes; at += GRANULE)
        __atomic_store_n(&owners[(base + at) / GRANULE], a, __ATOMIC_RELEASE);
    room_add(k, a);
    k->empty++;
    return a;
}

static void *small_alloc(u32 n) {
    u32 class = size_class(n);
    HeapClass *k = classes + class;
    heap_enter(&k->busy);
    Area *a = k->room ? k->room : area_new(k, class);
    if (!a) {
        heap_leave(&k->busy);
        return NULL;
    }
    u32 slot = a->used, again = a->head;
    if (again) slot = again - 1, a->head = a->records[slot] & ~FREE_SLOT;
    else a->used++;
    a->records[slot] = n;
    k->empty -= !a->live++;
    if (!a->head && a->used == a->slots) room_drop(k, a);
    heap_leave(&k->busy);
    void *p = (void *)(a->base + slot * a->stride);
    if (again) clear(p, n);
    return p;
}

static void run_free(Area *a, u32 at, u32 pages) {
    a->records[at] = 0;
    a->runs[at] = a->ends[at + pages - 1] = pages;
    if (pages > a->widest) a->widest = pages;
}

static void *medium_alloc(u32 n) {
    HeapClass *k = classes + MEDIUM;
    u32 need = (n + HEAP_PAGE - 1) / HEAP_PAGE;
    heap_enter(&k->busy);
    Area *a = k->room;
    u32 at = 0;
    for (; a; a = a->next) {
        if (a->widest < need) continue;
        u32 widest = 0;
        for (at = 0; at < a->slots; at += a->runs[at]) {
            if (a->records[at]) continue;
            if (a->runs[at] >= need) break;
            if (a->runs[at] > widest) widest = a->runs[at];
        }
        if (at < a->slots) break;
        a->widest = widest;
    }
    if (!a) a = area_new(k, MEDIUM), at = 0;
    if (!a) {
        heap_leave(&k->busy);
        return NULL;
    }
    u32 rest = a->runs[at] - need;
    a->ends[at + a->runs[at] - 1] = 0;
    a->runs[at] = need, a->records[at] = n;
    k->empty -= !a->live++;
    if (rest) run_free(a, at + need, rest);
    u32 old = a->used > at ? (a->used - at) * HEAP_PAGE : 0;
    if (at + need > a->used) a->used = at + need;
    heap_leave(&k->busy);
    void *p = (void *)(a->base + at * HEAP_PAGE);
    clear(p, old < n ? old : n);
    return p;
}

// The lock is held, and a block of the area is gone. Returns the area if it
// is empty and can go back.
static Area *area_less(HeapClass *k, Area *a) {
    if (--a->live) return NULL;
    if (!k->empty) return k->empty = 1, NULL;
    room_drop(k, a);
    for (u32 g = 0; g < a->bytes; g += GRANULE)
        __atomic_store_n(&owners[(a->base + g) / GRANULE], NULL, __ATOMIC_RELEASE);
    return a;
}

static void medium_free(Area *a, u32 at) {
    u32 pages = a->runs[at], next = at + pages;
    if (next < a->slots && !a->records[next]) pages += a->runs[next];
    if (at && a->ends[at - 1]) {
        u32 before = a->ends[at - 1];
        a->ends[at - 1] = 0, a->records[at] = 0;
        at -= before, pages += before;
    }
    run_free(a, at, pages);
}

// The size of a block, 0 if there is none at `p`. Frees it if asked to.
static u32 pool_block(Area *a, const void *p, int drop) {
    u32 off = (uintptr_t)p - a->base, slot = off / a->stride;
    if (off % a->stride) return 0;
    HeapClass *k = classes + a->class;
    Area *gone = NULL;
    heap_enter(&k->busy);
    u32 n = slot < a->used ? a->records[slot] : 0;
    if (n & FREE_SLOT) n = 0;
    if (n && drop) {
        if (a->class == MEDIUM) {
            medium_free(a, slot);
        } else {
            a->records[slot] = FREE_SLOT | a->head;
            a->head = slot + 1;
            room_add(k, a);
        }
        gone = area_less(k, a);
    }
    heap_leave(&k->busy);
    if (gone) {
        VirtualFree((void *)gone->base, 0, 0x8000);
        heap_enter(&areas_busy);
        gone->next = spare, spare = gone;
        heap_leave(&areas_busy);
    }
    return n;
}

// Give a block another size where it is.
static int pool_stay(Area *a, void *p, u32 old, u32 n) {
    u32 slot = ((uintptr_t)p - a->base) / a->stride;
    HeapClass *k = classes + a->class;
    int stays;
    heap_enter(&k->busy);
    if (a->class != MEDIUM) {
        stays = n <= a->stride;
    } else {
        u32 pages = a->runs[slot], next = slot + pages, need = (n + HEAP_PAGE - 1) / HEAP_PAGE;
        stays = need <= pages;
        if (!stays && next < a->slots && !a->records[next] && pages + a->runs[next] >= need) {
            u32 rest = pages + a->runs[next] - need;
            a->ends[next + a->runs[next] - 1] = 0;
            a->runs[slot] = need, stays = 1;
            if (rest) run_free(a, slot + need, rest);
            if (slot + need > a->used) a->used = slot + need;
        }
        if (n > MEDIUM_MAX) stays = 0;
    }
    if (stays) a->records[slot] = n;
    heap_leave(&k->busy);
    if (stays && n > old) clear((u8 *)p + old, n - old);
    return stays;
}

static u32 heap_size(const void *p) {
    Area *a = area_of(p);
    return a ? pool_block(a, p, 0) : raw_size(p);
}
static void *heap_alloc(u32 n) {
    if (!n) n = 1;
    void *p = n <= SMALL_MAX ? small_alloc(n) : n <= MEDIUM_MAX ? medium_alloc(n) : NULL;
    return p ? p : raw_alloc(n);
}
// Whether there was such a block.
static int heap_free(void *p) {
    Area *a = area_of(p);
    return a ? pool_block(a, p, 1) != 0 : (int)raw_free(p);
}
static void *heap_realloc(void *p, u32 n) {
    if (!p) return heap_alloc(n);
    if (!n) n = 1;
    u32 old = heap_size(p);
    if (!old) return NULL;
    Area *a = area_of(p);
    if (a && pool_stay(a, p, old, n)) return p;
    void *q = heap_alloc(n);
    if (!q) return NULL;
    __builtin_memcpy(q, p, old < n ? old : n);
    heap_free(p);
    return q;
}

// The first block behind another one, NULL to begin: the areas in the order of
// their addresses, then the blocks of the kernel heap. Nothing follows a
// pointer that is no block.
static const void *process_next(const void *after, size_t *bytes) {
    Area *from = after ? area_of(after) : NULL;
    if (from && !pool_block(from, after, 0)) return *bytes = 0, NULL;
    if (!after || from) {
        for (u32 g = after ? (uintptr_t)from->base / GRANULE : 0; owners && g < GRANULES; g++) {
            Area *a = __atomic_load_n(&owners[g], __ATOMIC_ACQUIRE);
            if (!a || a->base / GRANULE != g) continue;
            u32 slot = a == from ? (u32)((uintptr_t)after - a->base) / a->stride : 0, n = 0;
            heap_enter(&classes[a->class].busy);
            if (a->class == MEDIUM) {
                if (a == from) slot += a->runs[slot];
                while (slot < a->used && !(n = a->records[slot])) slot += a->runs[slot];
            } else {
                if (a == from) slot++;
                while (slot < a->used && (n = a->records[slot]) & FREE_SLOT) slot++;
            }
            if (slot >= a->used) n = 0;
            heap_leave(&classes[a->class].busy);
            *bytes = n;
            if (n) return (void *)(a->base + slot * a->stride);
        }
        after = NULL;
    }
    const void *raw = raw_next(after);
    *bytes = raw ? raw_size(raw) : 0;
    return raw;
}

static void pool_settle(void) {
    for (unsigned i = 0; i < CLASSES; i++) heap_enter(&classes[i].busy), heap_leave(&classes[i].busy);
}
