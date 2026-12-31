// SPDX-License-Identifier: MIT
// A Windows program lets a card work, through gdi32 and the driver in the kernel
// (#3105): memory, addresses, commands, fences, and a picture that it reads back
// point by point. The commands are those of tests/drivers/nt/gpusim.c, so this is
// only for that driver. Its card is a model in memory and proves nothing about a
// real one. Exit 0: all right, and private data is refused. 77: all right, and it
// gets to the driver, in a kernel with display-escape-test. Otherwise the number of the failed check.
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
CALL(SignalSynchronizationObjectFromCpu) CALL(Escape) CALL(Lock2) CALL(Unlock2) CALL(DestroySynchronizationObject)
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, P, U, U);
__declspec(dllimport) int __stdcall VirtualFree(void *, P, U);

#define WIDE (sizeof(void *) == 8)
#define INVALID 0xc000000du
enum { PAGE = 4096, PAGES = 100, WIDTH = 320, POINTS = PAGES * PAGE / 4, COPY = 4, FILL = 5,
       // The model shows 24 pages of the computer at once.
       FEW = 16 };
static U span = PAGES;
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)

// One structure at a time. Places as in d3dkmthk.h, for 64 and 32 bits.
static U8 _Alignas(8) d[512];
static void clear(void) { for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0; }
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))

typedef struct { U kind, count; U64 a, b, c; } Line;
static U adapter, device, context, queue, fence;
static volatile U64 *paged, *seen;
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
static U8 secret[20];
static U escape(U on, U of, U in, U flags) {
    clear();
    AT(U, 0, 0) = on, AT(U, 4, 4) = of, AT(U, 12, 12) = flags;
    AT(P, 16, 16) = (P)secret, AT(U, 24, 20) = sizeof secret, AT(U, 28, 24) = in;
    return D3DKMTEscape(d);
}
static int secrets_are(U8 changed) {
    for (U i = 0; i < sizeof secret; i++)
        if (secret[i] != (U8)(i ^ changed)) return 0;
    return 1;
}
static U point(U i) {
    U x = i % WIDTH, y = i / WIDTH;
    return 0xff000000u | (x & 255) << 16 | (y & 255) << 8 | ((x ^ y) & 255);
}

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    static Memory commands, picture, target;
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
    EXPECT(paged && *paged == 0);                                        // 5
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = 5, AT(U64, 16, 16) = value = 7;
    EXPECT(!D3DKMTCreateSynchronizationObject2(d) && (fence = AT(U, 88, 88))); // 6
    seen = (volatile U64 *)AT(P, 24, 24);
    EXPECT(seen && *seen == 7 && AT(U64, 32, 32));                       // 7
    EXPECT(create(&commands, 1, 0));                                        // 8
    EXPECT(create(&picture, PAGES, 0));                                     // 9
    EXPECT(create(&target, PAGES, 0));                                      // 10

    // The card fills, the program looks.
    EXPECT(work(&commands, FILL, 0, target.at, 0x1122334455667788ull));  // 11
    code++;                                                              // 12
    for (U i = 0; i < POINTS; i++)
        if (target.points[i] != (i & 1 ? 0x11223344 : 0x55667788)) ExitProcess(code);
    // The program draws, the card copies, the program looks at the copy.
    for (U i = 0; i < POINTS; i++) picture.points[i] = point(i);
    EXPECT(work(&commands, COPY, picture.at, target.at, 0));             // 13
    code++;                                                              // 14
    for (U i = 0; i < POINTS; i++)
        if (target.points[i] != point(i)) ExitProcess(code);

    // Not without an end, and not with things of nobody
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 0x40000000;
    EXPECT(D3DKMTLock2(d) == INVALID);                                   // 15
    clear();
    AT(U, 0, 0) = adapter, AT(U64, 32, 32) = 16 * PAGE;
    EXPECT(!D3DKMTReserveGpuVirtualAddress(d) && AT(U64, 56, 56));       // 16
    U64 reserved = AT(U64, 56, 56);
    clear();
    AT(U, 0, 0) = adapter, AT(U64, 8, 8) = reserved, AT(U64, 16, 16) = 16 * PAGE;
    EXPECT(!D3DKMTFreeGpuVirtualAddress(d));                             // 17
    value += 5;
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 12) = (P)&value;
    EXPECT(!D3DKMTSignalSynchronizationObjectFromCpu(d) && *seen == value); // 18
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = picture.handle;
    EXPECT(!D3DKMTUnlock2(d) && D3DKMTUnlock2(d) == INVALID);            // 19
    clear();
    AT(U, 0, 0) = device, AT(P, 8, 8) = (P)&picture.handle, AT(U, 16, 12) = 1;
    EXPECT(!D3DKMTDestroyAllocation2(d) && D3DKMTDestroyAllocation2(d) == INVALID); // 20

    // The card writes into memory of the program, which only frees it early.
    static Memory own;
    volatile U *mine = VirtualAlloc(0, FEW * PAGE, 0x3000, 4);
    code++;                                                              // 21
    if (!mine) ExitProcess(code);
    mine[0] = 5;
    span = FEW;
    EXPECT(create(&own, FEW, (void *)mine));                             // 22
    EXPECT(work(&commands, COPY, target.at, own.at, 0));                 // 23
    code++;                                                              // 24
    for (U i = 0; i < FEW * PAGE / 4; i++)
        if (mine[i] != point(i) || own.points[i] != point(i)) ExitProcess(code);
    EXPECT(VirtualFree((void *)mine, 0, 0x8000));                        // 25
    EXPECT(work(&commands, FILL, 0, own.at, 0) && own.points[9] == 0);   // 26
    clear();
    AT(U, 0, 0) = device, AT(P, 8, 8) = (P)&own.handle, AT(U, 16, 12) = 1;
    EXPECT(!D3DKMTDestroyAllocation2(d));                                // 27

    for (U i = 0; i < sizeof secret; i++) secret[i] = (U8)i;
    U result = escape(adapter, device, context, 0);
    EXPECT(result == 0xc00000bbu ? secrets_are(0) : !result && secrets_are(0xff)); // 28
    if (!result) {
        EXPECT(!escape(adapter, device, 0, 1) && secrets_are(0xf0));     // 29
        EXPECT(!escape(adapter, 0, 0, 0) && secrets_are(0));             // 30
        EXPECT(escape(adapter, context, 0, 0) == INVALID && escape(adapter, device, device, 0) == INVALID); // 31
        EXPECT(escape(device, 0, 0, 0) == INVALID && escape(adapter, 0, 0, 2) == INVALID && secrets_are(0)); // 32
        ExitProcess(77);
    }
    // The rest stays open, also locked memory: the system has to clean up.
    ExitProcess(0);
}
