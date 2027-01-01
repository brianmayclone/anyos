// SPDX-License-Identifier: MIT
// A Windows program reserves addresses of a card without memory, and lets changes of them
// wait for fences (#3105), in the order in which Vulkan drivers do it while they make a
// device. Then the card copies through the new addresses, and the program looks. The
// commands are those of tests/drivers/nt/gpusim.c, so this is only for that driver.
// Exit 0: all right. Otherwise the number of the failed check.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport) U __stdcall
#define CALL(name) API D3DKMT##name(void *);
CALL(EnumAdapters2) CALL(CreateDevice) CALL(DestroyDevice) CALL(CreateContextVirtual) CALL(CreatePagingQueue)
CALL(CreateAllocation) CALL(DestroyAllocation2) CALL(MakeResident) CALL(MapGpuVirtualAddress)
CALL(ReserveGpuVirtualAddress) CALL(FreeGpuVirtualAddress) CALL(CreateSynchronizationObject2)
CALL(SubmitCommand) CALL(SignalSynchronizationObjectFromGpu) CALL(WaitForSynchronizationObjectFromCpu)
CALL(WaitForSynchronizationObjectFromGpu) CALL(Lock2) CALL(UpdateGpuVirtualAddress) CALL(SignalSynchronizationObjectFromGpu2)
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) void __stdcall Sleep(U);

#define WIDE (sizeof(void *) == 8)
#define INVALID 0xc000000du
enum { PAGE = 4096, COPY = 4, ZERO = 4, NOTHING = 8 };
enum { MAP, CLEAR, MOVE };
static U span = 1;
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)

// One structure at a time. Places as in d3dkmthk.h, for 64 and 32 bits.
static U8 _Alignas(8) d[512];
static void clear(void) { for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0; }
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))

typedef struct { U kind, count; U64 a, b, c; } Line;
static U adapter, device, context, queue, fence, turn;
static volatile U64 *paged, *seen, *turned;
static U64 value;
typedef struct { U handle; U64 at; volatile U *points; } Memory;

// `own`: memory that the program already has, else 0
static int create(Memory *m, U pages, void *own) {
    // The driver's own: size, and the segments: 1 on the card, 2 the program's pages
    static U64 private[2];
    static U8 _Alignas(8) info[40];
    for (U i = 0; i < sizeof info; i++) ((volatile U8 *)info)[i] = 0;
    private[0] = (U64)pages * PAGE, private[1] = own ? 2 : 1;
    *(P *)(info + (WIDE ? 8 : 4)) = (P)own;
    *(P *)(info + (WIDE ? 16 : 8)) = (P)private;
    *(U *)(info + (WIDE ? 24 : 12)) = sizeof private;
    clear();
    AT(U, 0, 0) = device, AT(U, 44, 28) = 1, AT(P, 48, 32) = (P)info;
    if (D3DKMTCreateAllocation(d)) return 0;
    m->handle = *(U *)info;
    clear();
    AT(U, 0, 0) = queue, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&m->handle;
    if (D3DKMTMakeResident(d) || AT(U64, 32, 24) > *paged) return 0;
    clear();
    AT(U, 0, 0) = queue, AT(U, 32, 32) = m->handle, AT(U64, 48, 48) = pages, AT(U64, 56, 56) = 1;
    if (D3DKMTMapGpuVirtualAddress(d) || AT(U64, 96, 96) > *paged) return 0;
    m->at = AT(U64, 88, 88);
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = m->handle;
    if (D3DKMTLock2(d)) return 0;
    m->points = (volatile U *)AT(P, 16, 12);
    return m->at && m->points;
}
static int work(const Memory *commands, U kind, U64 from, U64 to, U64 with) {
    volatile Line *line = (volatile Line *)commands->points;
    line->kind = kind, line->count = span, line->a = from, line->b = to, line->c = with;
    clear();
    AT(U64, 0, 0) = commands->at, AT(U, 8, 8) = sizeof *line, AT(U, 24, 24) = 1, AT(U, 28, 28) = context;
    if (D3DKMTSubmitCommand(d)) return 0;
    value++;
    clear();
    AT(U, 0, 0) = context, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 16) = (P)&value;
    if (D3DKMTSignalSynchronizationObjectFromGpu(d)) return 0;
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 12) = (P)&value;
    return !D3DKMTWaitForSynchronizationObjectFromCpu(d) && *seen == value;
}
static U monitored(volatile U64 **where) {
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = 5;
    if (D3DKMTCreateSynchronizationObject2(d)) return 0;
    *where = (volatile U64 *)AT(P, 24, 24);
    return AT(U, 88, 88);
}
// Addresses that the program has, without memory
static U aside(U64 at, U pages, U kind) {
    clear();
    AT(U, 0, 0) = queue, AT(U64, 8, 8) = at, AT(U64, 48, 48) = pages, AT(U64, 56, 56) = kind, AT(U64, 64, 64) = 0x10000001;
    U status = D3DKMTMapGpuVirtualAddress(d);
    return status ? status : AT(U64, 88, 88) != at || AT(U64, 96, 96) > *paged;
}
static U64 change[2][8];
static void entry(U i, U64 kind, U64 a, U64 bytes, U64 c) {
    for (U n = 0; n < 8; n++) ((volatile U64 *)change[i])[n] = 0;
    change[i][0] = kind, change[i][1] = a, change[i][2] = bytes, change[i][3] = c;
}
// When the fence has the value `after`, it gets one more.
static U update(U count, U64 after, U at_once) {
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = context, AT(U, 8, 8) = turn, AT(U, 12, 12) = count;
    AT(P, 16, 16) = (P)change, AT(U64, 40, 32) = after, AT(U, 48, 40) = at_once;
    return D3DKMTUpdateGpuVirtualAddress(d);
}
// By so many of the contexts together
static U contexts[2];
static U raise_with(U count, U64 to) {
    static U64 next;
    next = to;
    clear();
    AT(U, 0, 0) = 1, AT(P, 8, 4) = (P)&turn, AT(U, 20, 12) = count, AT(P, 24, 16) = (P)contexts, AT(P, 32, 24) = (P)&next;
    return D3DKMTSignalSynchronizationObjectFromGpu2(d);
}
static U raise(U64 to) { return raise_with(1, to); }
static int comes(U64 to) {
    static U64 until;
    until = to;
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&turn, AT(P, 16, 12) = (P)&until;
    return !D3DKMTWaitForSynchronizationObjectFromCpu(d) && *turned == to;
}

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    static Memory commands, source, target;
    AT(U, 0, 0) = 16, AT(P, 8, 4) = (P)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && AT(U, 0, 0) == 1);                 // 1
    adapter = list[0].handle;
    clear();
    AT(U, 0, 0) = adapter;
    EXPECT(!D3DKMTCreateDevice(d) && (device = AT(U, 12, 8)));           // 2
    clear();
    AT(U, 0, 0) = device;
    EXPECT(!D3DKMTCreateContextVirtual(d) && (context = AT(U, 32, 28))); // 3
    clear();
    AT(U, 0, 0) = device;
    EXPECT(!D3DKMTCreatePagingQueue(d) && (queue = AT(U, 8, 8)));        // 4
    paged = (volatile U64 *)AT(P, 16, 16);
    contexts[0] = context;
    EXPECT((fence = monitored(&seen)) && (turn = monitored(&turned)));   // 5
    EXPECT(create(&commands, 1, 0) && create(&source, 2, 0) && create(&target, 1, 0)); // 6
    source.points[0] = 0x1111, source.points[1024] = 0x2222;
    clear();
    AT(U, 0, 0) = adapter, AT(U64, 32, 32) = 64 * PAGE;
    EXPECT(!D3DKMTReserveGpuVirtualAddress(d) && AT(U64, 56, 56));       // 7
    U64 at = AT(U64, 56, 56);

    // Only then is there something at these addresses.
    EXPECT(!aside(at, 32, NOTHING));                                     // 8
    EXPECT(!raise(1));                                                   // 9
    entry(0, MAP, at, 2 * PAGE, source.handle);
    EXPECT(!update(1, 1, 0) && comes(2));                                // 10
    EXPECT(work(&commands, COPY, at + PAGE, target.at, 0) && target.points[0] == 0x2222); // 11
    entry(0, MOVE, at, PAGE, at + 9 * PAGE);
    entry(1, CLEAR, at, PAGE, ZERO);
    EXPECT(!update(2, 3, 0));                                            // 12
    Sleep(200);
    EXPECT(*turned == 2);                                                // 13
    EXPECT(!raise(3) && comes(4));                                       // 14
    EXPECT(work(&commands, COPY, at + 9 * PAGE, target.at, 0) && target.points[0] == 0x1111); // 15
    EXPECT(work(&commands, COPY, at, target.at, 0) && target.points[0] == 0); // 16
    EXPECT(!aside(at, 32, ZERO));                                        // 17
    target.points[0] = 1;
    EXPECT(work(&commands, COPY, at + 9 * PAGE, target.at, 0) && target.points[0] == 0); // 18

    // Nothing beyond its own, and then nothing of it happens.
    entry(0, MAP, at, PAGE, source.handle);
    entry(1, MAP, at + 64 * PAGE, PAGE, source.handle);
    EXPECT(update(2, 0, 1));                                             // 19
    entry(1, MAP, at + PAGE, PAGE, fence);
    EXPECT(update(2, 0, 1) == INVALID);                                  // 20
    entry(1, MAP, at + PAGE, 3 * PAGE, source.handle);
    EXPECT(update(2, 0, 1) == INVALID);                                  // 21
    target.points[0] = 1;
    EXPECT(work(&commands, COPY, at, target.at, 0) && target.points[0] == 0); // 22
    EXPECT(*turned == 4);                                                // 23

    // What is to be there instead may be left open. Then it is nothing.
    entry(0, CLEAR, at + PAGE, PAGE, 0);
    EXPECT(!update(1, 4, 0) && comes(5));                                // 24

    // Memory that goes while a change waits for it
    EXPECT(!update(1, 9, 0));                                            // 25
    clear();
    AT(U, 0, 0) = device, AT(P, 8, 8) = (P)&source.handle, AT(U, 16, 12) = 1;
    EXPECT(!D3DKMTDestroyAllocation2(d) && !raise(9) && comes(10));      // 26
    clear();
    AT(U, 0, 0) = adapter, AT(U64, 8, 8) = at, AT(U64, 16, 16) = 64 * PAGE;
    EXPECT(!D3DKMTFreeGpuVirtualAddress(d));                             // 27
    // The program ends while another change waits. The system cleans up.
    clear();
    AT(U, 0, 0) = adapter, AT(U64, 32, 32) = 16 * PAGE;
    EXPECT(!D3DKMTReserveGpuVirtualAddress(d));                          // 28
    entry(0, CLEAR, AT(U64, 56, 56), PAGE, NOTHING);
    EXPECT(!update(1, 99, 0));                                           // 29

    // Two contexts signal together, so it takes both.
    clear();
    AT(U, 0, 0) = device;
    EXPECT(!D3DKMTCreateContextVirtual(d) && (contexts[1] = AT(U, 32, 28))); // 30
    static U64 later = 1;
    U ready = fence;
    later += *seen;
    clear();
    AT(U, 0, 0) = contexts[1], AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&ready, AT(P, 16, 16) = (P)&later;
    EXPECT(!D3DKMTWaitForSynchronizationObjectFromGpu(d));               // 31
    EXPECT(!raise_with(2, 20));                                          // 32
    Sleep(200);
    EXPECT(*turned == 10);                                               // 33
    clear();
    AT(U, 0, 0) = context, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&ready, AT(P, 16, 16) = (P)&later;
    EXPECT(!D3DKMTSignalSynchronizationObjectFromGpu(d) && comes(20));   // 34
    ExitProcess(0);
}
