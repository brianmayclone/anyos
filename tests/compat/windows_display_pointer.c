// SPDX-License-Identifier: MIT
// Private data with the address of memory of this program, for the driver of a card
// (#3105). Only for tests/drivers/nt/gpusim.c, which reads and writes there as it is
// asked to. The last letter of the command
// line is the case. 80: the driver saw what it should. 81: the call failed, as it has to
// with a bad address. With an exclamation mark the driver expects that. Otherwise the number of the failed check.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport) U __stdcall
API D3DKMTEnumAdapters2(void *);
API D3DKMTEscape(void *);
API SuspendThread(void *);
API GetCurrentThreadId(void);
__declspec(dllimport) void *__stdcall OpenThread(U, int, U);
API GetCurrentProcessId(void);
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) void __stdcall Sleep(U);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, P, U, U);
__declspec(dllimport) int __stdcall VirtualFree(void *, P, U);
__declspec(dllimport) void *__stdcall CreateThread(void *, P, U (__stdcall *)(void *), void *, U, U *);

#define WIDE (sizeof(void *) == 8)
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))
enum { READ = 1, WRITE = 2, SLOW = 3, CRASH = 4, TEXT = 5, BLIND = 6, BYTES = 16, PAGE = 4096, MAGIC = 0x5649454a };
static U8 _Alignas(8) d[128];
static struct { U magic, what; U64 at, bytes; U8 data[BYTES]; } ask;
static const U8 fixed[PAGE] = "only to be read";
// Nobody reads this page before the driver does.
static const U8 _Alignas(PAGE) text[2 * PAGE] = "a text that is not in the memory yet";
static U8 changed[2 * PAGE] = "may be written";
static U adapter, code, guarded;
static U8 *volatile spare;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)

static U call(U what, U64 at, U64 bytes) {
    for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0;
    ask.magic = MAGIC, ask.what = what | guarded << 8, ask.at = at, ask.bytes = bytes;
    AT(U, 0, 0) = adapter, AT(P, 16, 16) = (P)&ask, AT(U, 24, 20) = sizeof ask;
    return D3DKMTEscape(d);
}
static int same(const volatile U8 *at) {
    for (U i = 0; i < BYTES; i++) if (at[i] != ask.data[i]) return 0;
    return 1;
}
static void fill(U8 from) { for (U i = 0; i < BYTES; i++) ask.data[i] = (U8)(from + 7 * i); }
static U caller;
static U __stdcall suspend(void *unused) {
    (void)unused;
    Sleep(1000);
    SuspendThread(OpenThread(2, 0, caller));
    // Longer than any watch waits for a driver
    Sleep(14000);
    ExitProcess(80);
    return 0;
}
static U __stdcall leave(void *end) {
    Sleep(1000);
    if (end) ExitProcess(80);
    VirtualFree(spare, 0, 0x8000);
    return 0;
}

#ifdef _WIN64
static volatile U done;
// The end of the stack of this thread. A driver takes higher addresses for wrong ones.
static U __stdcall stack(void *unused) {
    (void)unused;
    U64 top;
    __asm__("movq %%gs:8, %0" : "=r"(top));
    done = !(top <= 0x7fffffff0000ull && !call(READ, top - BYTES, BYTES) && same((U8 *)(top - BYTES)));
    return done;
}
#endif

static void good(void) {
    volatile U8 local[BYTES];
    for (U i = 0; i < BYTES; i++) local[i] = (U8)(i * 3 + 1);
    EXPECT(!call(READ, (P)local, BYTES) && same(local));                 // 2: the stack
    EXPECT(!call(READ, (P)fixed, BYTES) && same(fixed));                 // 3: a page that nobody may write to
    U8 *fresh = VirtualAlloc(0, 16 * PAGE, 0x3000, 4);
    EXPECT(fresh);                                                       // 4
    fill(9);
    EXPECT(!call(READ, (P)fresh, BYTES));                                // 5: never used before
    for (U i = 0; i < BYTES; i++) if (ask.data[i]) ExitProcess(6);
    code++;
    fill(20);
    EXPECT(!call(WRITE, (P)fresh + 4 * PAGE, BYTES) && same(fresh + 4 * PAGE)); // 7
    fill(30);
    EXPECT(!call(WRITE, (P)fresh + 8 * PAGE - 5, BYTES) && same(fresh + 8 * PAGE - 5)); // 8: two pages
    fill(40);
    EXPECT(!call(WRITE, (P)changed + PAGE - 8, BYTES) && same(changed + PAGE - 8)); // 9: of the file until now
    EXPECT(!call(READ, ~0ull, 0));                                       // 10: no bytes, so no address
    // A function of the kernel reads for the driver, in pages that are not there yet.
    EXPECT(!call(TEXT, (P)text, 0) && *(U64 *)ask.data == 36);           // 11
    EXPECT(!call(TEXT, (P)fresh + 12 * PAGE, 0) && !*(U64 *)ask.data);   // 12
#ifdef _WIN64
    EXPECT(!stack(0));                                                   // 13
    done = 2;
    EXPECT(CreateThread(0, 0, stack, 0, 0, 0));                          // 14
    for (U i = 0; done == 2 && i < 500; i++) Sleep(10);
    EXPECT(!done);                                                       // 15: of a second thread
#endif
}
// Two of these at once: the same address, other contents
static void beside(void) {
    U8 *own = VirtualAlloc((void *)0x100000000ull, PAGE, 0x3000, 4);
    U number = GetCurrentProcessId();
    EXPECT(own == (void *)0x100000000ull);                                   // 2
    for (U turn = 0; turn < 400; turn++) {
        for (U i = 0; i < BYTES; i++) own[i] = (U8)(number * 31 + turn + i);
        EXPECT(!call(READ, (P)own, BYTES) && same(own));
        fill((U8)(number + turn));
        EXPECT(!call(WRITE, (P)own + 64, BYTES) && same(own + 64));
    }
}

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    AT(U, 0, 0) = 16, AT(P, 8, 4) = (P)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && AT(U, 0, 0) == 1);                 // 1
    adapter = list[0].handle;
    char *line = GetCommandLineA(), letter = 0;
    for (; *line; line++) if (*line == '!') guarded = 1; else if (*line > ' ') letter = *line;
    U status = 0;
    switch (letter) {
    case 'g': good(); ExitProcess(80);
    // Page faults all the time, beside the others and for ever
    case 'z':
        for (;;) {
            volatile U8 *all = VirtualAlloc(0, 64 * PAGE, 0x3000, 4);
            for (U i = 0; all && i < 64; i++) all[i * PAGE] = 1;
            VirtualFree((void *)all, 0, 0x8000);
        }
    case 'p': beside(); ExitProcess(80);
    // Killed from outside, with the page that the driver reads, and with a missing one
    case 'r': call(SLOW, (P)changed, BYTES); ExitProcess(95);
    case 'q': call(SLOW, (P)VirtualAlloc(0, PAGE, 0x3000, 4), BYTES); ExitProcess(96);
    // The page is missing when the driver reads it. A program that ends itself still brings it.
    case 'm':
        CreateThread(0, 0, leave, (void *)1, 0, 0);
        call(SLOW, (P)VirtualAlloc(0, PAGE, 0x3000, 4), BYTES);
        ExitProcess(94);
    case 's':
        caller = GetCurrentThreadId();
        CreateThread(0, 0, suspend, 0, 0, 0);
        call(SLOW, (P)VirtualAlloc(0, PAGE, 0x3000, 4), BYTES);
        Sleep(20000);
        ExitProcess(93);
    case 'd': CreateThread(0, 0, leave, (void *)1, 0, 0); call(SLOW, (P)changed, BYTES); ExitProcess(90);
    case 'f':
        spare = VirtualAlloc(0, PAGE, 0x3000, 4);
        spare[0] = 1;
        CreateThread(0, 0, leave, 0, 0, 0);
        status = call(SLOW, (P)spare, BYTES);
        break;
    case 'k': status = call(READ, WIDE ? 0xffffffff80100000ull : 0x100001000ull, BYTES); break;
    case 'x': status = call(WRITE, WIDE ? 0xffffffff80100000ull : 0x100001000ull, BYTES); break;
    case 'o': status = call(READ, ~0ull - 4, BYTES); break;
    case 'e': status = call(READ, WIDE ? 0x7ffffffefff8ull : 0xfffffff8ull, BYTES); break;
    case 'n': status = call(READ, 0x12345000, BYTES); break;
    case 'w': status = call(WRITE, (P)fixed, BYTES); break;
    // The same function with an address where nothing is, and with an empty one
    case 't': status = call(TEXT, 0x12345000, 0); break;
    case 'u': status = call(TEXT, 0, 0); break;
    // One that no processor can have
    case 'y': status = call(TEXT, 0x12345678ull << 32, 0); break;
    // In the half of the system, where nothing is: for that function, and for the driver itself
    case 'a': status = call(TEXT, 0xffff900000000000ull, 0); break;
    case 'b': status = call(BLIND, 0xffff900000000000ull, 0); break;
    case 'c': status = call(CRASH, 0, 0); break;
    default: ExitProcess(91);
    }
    ExitProcess(status >> 31 ? 81 : 92);
}
