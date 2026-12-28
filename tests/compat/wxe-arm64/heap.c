// SPDX-License-Identifier: MIT
// Native ARM64 heap membership, private limits, enumeration and teardown.
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t Heap;
typedef uint32_t U32;
typedef struct {
    void *data;
    U32 bytes;
    uint8_t overhead, region;
    uint16_t flags;
    uintptr_t handle;
    U32 reserved[3];
} Entry;
_Static_assert(sizeof(Entry) == 40 && offsetof(Entry, flags) == 14, "PROCESS_HEAP_ENTRY");

#define I __declspec(dllimport)
I Heap GetProcessHeap(void);
I U32 GetProcessHeaps(U32, Heap *);
I Heap HeapCreate(U32, size_t, size_t);
I int HeapDestroy(Heap);
I void *HeapAlloc(Heap, U32, size_t);
I void *HeapReAlloc(Heap, U32, void *, size_t);
I int HeapFree(Heap, U32, void *);
I int HeapValidate(Heap, U32, const void *);
I size_t HeapSize(Heap, U32, const void *);
I int HeapLock(Heap);
I int HeapUnlock(Heap);
I int HeapWalk(Heap, Entry *);
I int HeapSetInformation(Heap, U32, const U32 *, size_t);
I int HeapQueryInformation(Heap, U32, U32 *, size_t, size_t *);
I U32 GetLastError(void);
I __declspec(noreturn) void ExitProcess(U32);
#define CHECK(n, ok) do { if (!(ok)) ExitProcess(n); } while (0)

static void walk(Heap heap, const void *owned, size_t bytes, const void *foreign) {
    Entry entry = {0};
    unsigned hits = 0, steps = 0;
    CHECK(30, HeapLock(heap) && HeapLock(heap));
    CHECK(31, HeapUnlock(heap));
    while (HeapWalk(heap, &entry)) {
        CHECK(32, ++steps < 100000 && (entry.flags & 4) && entry.data != foreign);
        if (entry.data == owned) {
            CHECK(33, entry.bytes == bytes);
            ++hits;
        }
    }
    CHECK(34, GetLastError() == 259 && hits == 1);
    CHECK(35, HeapUnlock(heap));
    CHECK(36, !HeapUnlock(heap) && GetLastError() == 158);
}

void mainCRTStartup(void) {
    Heap process = GetProcessHeap();
    U32 count = GetProcessHeaps(0, NULL);
    CHECK(1, count && count < 14 && !HeapDestroy(process));
    CHECK(2, !HeapCreate(0, 4097, 4096) && GetLastError() == 87);
    Heap a = HeapCreate(0, 0, 0), b = HeapCreate(1, 0, 4096);
    CHECK(3, a && b && a != b && a != process && b != process);
    Heap list[16];
    CHECK(4, GetProcessHeaps(16, list) == count + 2 && list[0] == process);
    unsigned found = 0;
    for (U32 i = 1; i < count + 2; ++i) found |= list[i] == a ? 1 : list[i] == b ? 2 : 0;
    CHECK(5, found == 3);

    U32 mode = 2;
    size_t required = 0;
    CHECK(6, HeapSetInformation(process, 0, &mode, sizeof mode));
    CHECK(7, HeapQueryInformation(a, 0, &mode, sizeof mode, &required) && required == 4 && !mode);
    uint8_t *p = HeapAlloc(a, 8, 41), *q = HeapAlloc(b, 8, 4096);
    void *r = HeapAlloc(process, 8, 77);
    CHECK(8, p && q && r && !(((uintptr_t)p | (uintptr_t)q) & 15));
    CHECK(9, HeapValidate(a, 0, p) && !HeapValidate(process, 0, p) && !HeapValidate(a, 0, q));
    CHECK(10, HeapSize(a, 0, p) == 41 && HeapSize(b, 0, p) == SIZE_MAX);
    CHECK(11, !HeapFree(b, 0, p) && !HeapReAlloc(a, 0, q, 12));
    CHECK(12, !HeapAlloc(b, 0, 1) && !HeapReAlloc(b, 0, q, 4097) && HeapSize(b, 0, q) == 4096);
    p[40] = 91;
    CHECK(13, HeapReAlloc(a, 16, p, 41) == p && !HeapReAlloc(a, 16, p, 120000));
    p = HeapReAlloc(a, 8, p, 120000);
    CHECK(14, p && p[40] == 91 && !p[41] && !p[119999]);
    walk(a, p, 120000, q);
    walk(process, r, 77, p);

    CHECK(15, HeapFree(a, 0, p) && !HeapFree(a, 0, p));
    CHECK(16, HeapDestroy(b) && !HeapValidate(b, 0, NULL) && !HeapFree(b, 0, q));
    CHECK(17, HeapDestroy(a) && GetProcessHeaps(0, NULL) == count);
    CHECK(18, HeapFree(process, 0, r));
    ExitProcess(42);
}
