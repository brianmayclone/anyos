// SPDX-License-Identifier: MIT
// Subscriptions to network changes leave the memory next to them alone.
#include <stdint.h>
#define API __declspec(dllimport)
typedef uint16_t W;
API void ExitProcess(unsigned);
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API uintptr_t GetProcessHeap(void);
API void *HeapAlloc(uintptr_t, unsigned, uintptr_t);
API int HeapFree(uintptr_t, unsigned, void *);
API void Sleep(unsigned);
API int PeekMessageW(void *, uintptr_t, unsigned, unsigned, unsigned);

typedef struct { void *const *methods; unsigned refs; } Handler;
static unsigned query(Handler *h, const void *id, void **out) { (void)h; (void)id; *out = 0; return 0x80004002; }
static unsigned addref(Handler *h) { return ++h->refs; }
static unsigned release(Handler *h) { return --h->refs; }
static unsigned invoke(Handler *h, void *sender) { (void)h; (void)sender; return 0; }

enum { COUNT = 48, WORDS = 8 };
static uint64_t *blocks[COUNT];
static int64_t tokens[COUNT];

static int harmed(void) {
    for (unsigned i = 0; i < COUNT; ++i)
        for (unsigned j = 0; j < WORDS; ++j)
            if (blocks[i][j] != 0x1122334455667788ull) return 1;
    return 0;
}

void mainCRTStartup(void) {
    static void *const methods[] = {query, addref, release, invoke};
    static const unsigned id[] = {0x5074f851, 0x4165950d, 0x5636159c, 0xea1e4819};
    static const W text[] = L"Windows.Networking.Connectivity.NetworkInformation";
    Handler handler = {methods, 1};
    uintptr_t lib = LoadLibraryA("combase.dll");
    unsigned (*start)(unsigned) = (unsigned (*)(unsigned))GetProcAddress(lib, "RoInitialize");
    unsigned (*make)(const W *, unsigned, void **) =
        (unsigned (*)(const W *, unsigned, void **))GetProcAddress(lib, "WindowsCreateString");
    unsigned (*factory)(void *, const void *, void **) =
        (unsigned (*)(void *, const void *, void **))GetProcAddress(lib, "RoGetActivationFactory");
    void *name = 0, *net = 0;
    uintptr_t msg[8];
    if (!start || !make || !factory || start(1) > 1) ExitProcess(1);
    if (make(text, sizeof text / 2 - 1, &name) || factory(name, id, &net) || !net) ExitProcess(2);
    unsigned (*subscribe)(void *, void *, int64_t *) = (*(unsigned (***)(void *, void *, int64_t *))net)[12];
    // Each subscription gets a gap between two blocks.
    static void *gaps[COUNT];
    for (unsigned i = 0; i < COUNT; ++i) {
        gaps[i] = HeapAlloc(GetProcessHeap(), 0, WORDS * 8);
        blocks[i] = HeapAlloc(GetProcessHeap(), 0, WORDS * 8);
        if (!gaps[i] || !blocks[i]) ExitProcess(3);
        for (unsigned j = 0; j < WORDS; ++j) blocks[i][j] = 0x1122334455667788ull;
    }
    for (unsigned i = 0; i < COUNT; ++i) HeapFree(GetProcessHeap(), 0, gaps[i]);
    for (unsigned i = 0; i < COUNT; ++i)
        if (subscribe(net, &handler, &tokens[i])) ExitProcess(4);
    if (harmed()) ExitProcess(5);
    Sleep(300); // the next look at the queue reads the state again
    for (unsigned i = 0; i < COUNT + 2; ++i) PeekMessageW(msg, 0, 0, 0, 0);
    ExitProcess(harmed() ? 6 : 0);
}
