// SPDX-License-Identifier: MIT
// HeapWalk names every block in use once, in the process heap and in one of
// its own. Without arguments the test ends with 0. With "damage" the program
// releases a block twice after HeapEnableTerminationOnCorruption, which ends
// it with 0xc0000374.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U; typedef uintptr_t H;
typedef struct { void *data; U bytes; uint8_t overhead, region; uint16_t flags; uintptr_t handle; U reserved[3]; } Entry;
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(H) GetProcessHeap(void);
API(H) HeapCreate(U, uintptr_t, uintptr_t);
API(int) HeapDestroy(H);
API(void *) HeapAlloc(H, U, uintptr_t);
API(int) HeapFree(H, U, void *);
API(int) HeapLock(H);
API(int) HeapUnlock(H);
API(int) HeapWalk(H, Entry *);
API(int) HeapSetInformation(H, U, void *, uintptr_t);
API(const char *) GetCommandLineA(void);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static const U sizes[] = {1, 16, 100, 4000, 70000, 3000000};
enum { COUNT = sizeof sizes / sizeof *sizes };

static void walk(H heap, void *const *blocks, U gone, U base) {
    Entry e;
    U seen[COUNT] = {0}, steps = 0;
    e.data = 0;
    CHECK(base, HeapLock(heap));
    while (HeapWalk(heap, &e)) {
        CHECK(base + 1, ++steps < 100000);
        for (U i = 0; i < COUNT; ++i)
            if (e.data == blocks[i]) {
                CHECK(base + 2, e.flags & 4); // PROCESS_HEAP_ENTRY_BUSY
                CHECK(base + 3, e.bytes == sizes[i]);
                ++seen[i];
            }
    }
    CHECK(base + 4, GetLastError() == 259); // ERROR_NO_MORE_ITEMS
    CHECK(base + 5, HeapUnlock(heap));
    for (U i = 0; i < COUNT; ++i) CHECK(base + 6, seen[i] == (i != gone));
}
static void check(H heap, U base) {
    void *blocks[COUNT];
    for (U i = 0; i < COUNT; ++i) CHECK(base, (blocks[i] = HeapAlloc(heap, 0, sizes[i])) != 0);
    walk(heap, blocks, COUNT, base + 1);
    CHECK(base + 8, HeapFree(heap, 0, blocks[2]));
    walk(heap, blocks, 2, base + 9);
    for (U i = 0; i < COUNT; ++i)
        if (i != 2) CHECK(base + 16, HeapFree(heap, 0, blocks[i]));
}
void start(void) {
    const char *args = GetCommandLineA();
    while (*args) ++args;
    H own = HeapCreate(0, 0, 0);
    CHECK(1, own);
    if (args[-2] == 'g') { // "damage"
        void *block = HeapAlloc(GetProcessHeap(), 0, 40);
        CHECK(2, HeapSetInformation(0, 1, 0, 0) && HeapFree(GetProcessHeap(), 0, block));
        HeapFree(GetProcessHeap(), 0, block);
        ExitProcess(3);
    }
    Entry e = {0};
    CHECK(4, !HeapWalk(0, &e) && !HeapWalk(own, 0));
    check(GetProcessHeap(), 10);
    check(own, 40);
    CHECK(5, HeapDestroy(own));
    ExitProcess(0);
}
