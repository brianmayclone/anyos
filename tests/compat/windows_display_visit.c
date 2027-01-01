// SPDX-License-Identifier: MIT
// A program hands a driver private data that names memory of the program, and ends
// while the driver has not read it yet (#3105). The driver is the model of
// tests/drivers/nt/gpusim.c, in a kernel with display-escape-test. Its private data
// is `Visit`: it waits, then reads the memory, answers with the sum of the bytes and
// keeps that sum for the next one who asks.
// With LEAVE: exit 79, in the middle of the call. Otherwise it has other contents at the same
// address and asks what the driver has read before. Exit 77: all right.
// Otherwise the number of the failed check.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
#define API __declspec(dllimport)
API U __stdcall D3DKMTEnumAdapters2(void *);
API U __stdcall D3DKMTEscape(void *);
API void __stdcall ExitProcess(U);
API void __stdcall Sleep(U);
API void *__stdcall VirtualAlloc(void *, U64, U, U);
API void *__stdcall CreateThread(void *, U64, U (__stdcall *)(void *), void *, U, U *);

enum { READ = 1, LAST = 2, PART = 16 * 4096 };
// So much that the computer runs out of memory if ended programs keep theirs
#define ALL (512ull << 20)
#define PLACE ((U8 *)0x100000000ull)
typedef struct { U magic, kind; U64 at; U bytes, wait_ms; U64 sum; } Visit;
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)

static U8 value(U64 i, U salt) { return (U8)(i * 7 + (i >> 12) + salt); }
static U adapter;
static U visit(Visit *v) {
    static U8 _Alignas(8) d[64];
    for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0;
    *(U *)d = adapter, *(U64 *)(d + 16) = (U64)v, *(U *)(d + 24) = sizeof *v;
    return D3DKMTEscape(d);
}
#ifdef LEAVE
static U __stdcall leave(void *unused) {
    (void)unused;
    Sleep(500);
    ExitProcess(79);
    return 0;
}
#else
static U64 sum(U salt) {
    U64 all = 0;
    for (U i = 0; i < PART; i++) all += value(i, salt);
    return all;
}
#endif

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    static U64 d[2];
    *(U *)d = 16, d[1] = (U64)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && *(U *)d == 1);                    // 1
    adapter = list[0].handle;
    volatile U8 *mine = VirtualAlloc(PLACE, ALL, 0x3000, 4);
    EXPECT(mine == PLACE);                                              // 2
#ifdef LEAVE
    // The part that the driver reads ends up last in memory.
    for (U64 i = PART; i < ALL; i += 4096) mine[i] = 1;
    for (U i = 0; i < PART; i++) mine[i] = value(i, 1);
    EXPECT(CreateThread(0, 0, leave, 0, 0, 0));                         // 3
    Visit v = {0x31525450, READ, (U64)PLACE, PART, 3000, 0};
    visit(&v);
    Sleep(5000);
    ExitProcess(4);
#else
    for (U i = 0; i < PART; i++) mine[i] = value(i, 2);
    Visit last = {0x31525450, LAST, 0, 0, 0, 0};
    EXPECT(!visit(&last));                                              // 3
    EXPECT(last.sum == sum(1));                                         // 4
    Visit own = {0x31525450, READ, (U64)PLACE, PART, 0, 0};
    EXPECT(!visit(&own));                                               // 5
    EXPECT(own.sum == sum(2));                                          // 6
    ExitProcess(77);
#endif
}
