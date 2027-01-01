// SPDX-License-Identifier: MIT
// Two devices of a Windows program share a resource, two contexts get the same work, and
// the program asks how its device is doing (#3105). The commands are those of
// tests/drivers/nt/gpusim.c, so this is only for that driver and proves nothing about a
// real card. Exit 0: all right. Otherwise the number of the failed check.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport) U __stdcall
#define CALL(name) API D3DKMT##name(void *);
CALL(EnumAdapters2) CALL(CreateDevice) CALL(DestroyDevice) CALL(CreateContextVirtual) CALL(CreatePagingQueue)
CALL(CreateAllocation) CALL(DestroyAllocation2) CALL(MakeResident) CALL(MapGpuVirtualAddress)
CALL(CreateSynchronizationObject2) CALL(SubmitCommand) CALL(SignalSynchronizationObjectFromGpu2)
CALL(WaitForSynchronizationObjectFromCpu) CALL(Lock2) CALL(Unlock2) CALL(QueryResourceInfo) CALL(OpenResource)
CALL(GetDeviceState)
__declspec(dllimport) void __stdcall ExitProcess(U);

#define WIDE (sizeof(void *) == 8)
enum { PAGE = 4096, FILL = 5, POINTS = PAGE / 4 };
enum { INVALID = (int)0xc000000d, REFUSED = (int)0xc00000bb };
enum { ACTIVE = 1, PAGE_FAULT = 7 };
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)
static U8 _Alignas(8) d[512];
static void clear(void) { for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0; }
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))
typedef struct { U kind, count; U64 a, b, c; } Line;
static U adapter, devices[2], contexts[2], queues[2], fence;
static U64 value;

static U on(U (__stdcall *call)(void *), U device, U handle) {
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = handle;
    return call(d);
}
static volatile U *look(U device, U handle) { return on(D3DKMTLock2, device, handle) ? 0 : (volatile U *)AT(P, 16, 12); }

// A resource with `count` allocations of one page, and what it is called
static U handles[2], resource, name;
static U8 runtime[3] = { 7, 8, 9 }, common[1] = { 6 };
static U64 private[2][2];
static U create(U count, U flags) {
    static U8 _Alignas(8) info[80];
    for (U i = 0; i < sizeof info; i++) ((volatile U8 *)info)[i] = 0;
    for (U i = 0; i < count; i++) {
        U8 *at = info + i * (WIDE ? 40 : 24);
        private[i][0] = PAGE, private[i][1] = 1;
        *(P *)(at + (WIDE ? 16 : 8)) = (P)private[i], *(U *)(at + (WIDE ? 24 : 12)) = sizeof private[i];
    }
    clear();
    AT(U, 0, 0) = devices[0], AT(U, 8, 8) = 0x1234, AT(P, 16, 12) = (P)runtime, AT(U, 24, 16) = sizeof runtime;
    AT(P, 32, 20) = (P)common, AT(U, 40, 24) = sizeof common, AT(U, 44, 28) = count, AT(P, 48, 32) = (P)info, AT(U, 56, 36) = flags;
    U status = D3DKMTCreateAllocation(d);
    for (U i = 0; i < count; i++) handles[i] = *(U *)(info + i * (WIDE ? 40 : 24));
    resource = AT(U, 4, 4), name = AT(U, 8, 8);
    return status;
}
// On the card, and the address there
static U64 place(U which, U handle) {
    static U one;
    one = handle;
    clear();
    AT(U, 0, 0) = queues[which], AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&one;
    if (D3DKMTMakeResident(d)) return 0;
    clear();
    AT(U, 0, 0) = queues[which], AT(U, 32, 32) = handle, AT(U64, 48, 48) = 1, AT(U64, 56, 56) = 1;
    return D3DKMTMapGpuVirtualAddress(d) ? 0 : AT(U64, 88, 88);
}
static U opened[2], again;
static U8 seen_runtime[4], seen_common[1];
static U64 seen_private[5];
static P seen_at[2];
static U open(U device, U called, U count, U room) {
    static U8 _Alignas(8) info[48];
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = called, AT(U, 8, 8) = count, AT(P, 16, 12) = (P)info;
    AT(P, 24, 16) = (P)seen_runtime, AT(U, 32, 20) = sizeof seen_runtime, AT(P, 40, 24) = (P)seen_common;
    AT(U, 48, 28) = sizeof seen_common, AT(P, 56, 32) = (P)seen_private, AT(U, 64, 36) = room;
    U status = D3DKMTOpenResource(d);
    for (U i = 0; i < 2; i++) {
        opened[i] = *(U *)(info + i * (WIDE ? 24 : 12));
        seen_at[i] = *(P *)(info + i * (WIDE ? 24 : 12) + (WIDE ? 8 : 4));
    }
    again = AT(U, 68, 40);
    return status;
}
static U gone(U device, U what) { return on(D3DKMTDestroyAllocation2, device, what); }

static U64 commands;
static volatile Line *line;
static U submit(U count, U flags, U64 at) {
    clear();
    AT(U64, 0, 0) = at, AT(U, 8, 8) = sizeof *line, AT(U, 12, 12) = flags, AT(U, 24, 24) = count;
    AT(U, 28, 28) = contexts[0], AT(U, 32, 32) = contexts[1];
    return D3DKMTSubmitCommand(d);
}
// Both contexts have done what they had.
static int done(void) {
    value++;
    clear();
    AT(U, 0, 0) = 1, AT(P, 8, 4) = (P)&fence, AT(U, 20, 12) = 2, AT(P, 24, 16) = (P)contexts, AT(P, 32, 24) = (P)&value;
    if (D3DKMTSignalSynchronizationObjectFromGpu2(d)) return 0;
    clear();
    AT(U, 0, 0) = devices[0], AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 12) = (P)&value;
    return !D3DKMTWaitForSynchronizationObjectFromCpu(d);
}
static int fill(U count, U flags, U64 to, U with) {
    line->kind = FILL, line->count = 1, line->a = 0, line->b = to, line->c = (U64)with << 32 | with;
    return !submit(count, flags, commands) && done();
}
static int full(volatile U *points, U with) {
    for (U i = 0; i < POINTS; i++) if (points[i] != with) return 0;
    return 1;
}
static U state(U kind, U screen) {
    clear();
    AT(U, 0, 0) = devices[0], AT(U, 4, 4) = kind, AT(U, 8, 8) = screen;
    return D3DKMTGetDeviceState(d);
}

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    AT(U, 0, 0) = 16, AT(P, 8, 4) = (P)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && AT(U, 0, 0) == 1);                 // 1
    adapter = list[0].handle;
    for (U i = 0; i < 2; i++) {
        clear();
        AT(U, 0, 0) = adapter;
        EXPECT(!D3DKMTCreateDevice(d) && (devices[i] = AT(U, 12, 8)));   // 2, 4
        clear();
        AT(U, 0, 0) = devices[i];
        EXPECT(!D3DKMTCreatePagingQueue(d) && (queues[i] = AT(U, 8, 8))); // 3, 5
    }
    for (U i = 0; i < 2; i++) {
        clear();
        AT(U, 0, 0) = devices[0];
        EXPECT(!D3DKMTCreateContextVirtual(d) && (contexts[i] = AT(U, 32, 28))); // 6, 7
    }
    clear();
    AT(U, 0, 0) = devices[0], AT(U, 8, 8) = 5;
    EXPECT(!D3DKMTCreateSynchronizationObject2(d) && (fence = AT(U, 88, 88))); // 8
    EXPECT(!create(1, 1) && (commands = place(0, handles[0])) && (line = (volatile Line *)look(devices[0], handles[0]))); // 9

    // A name only for a resource, and none for what D3DKMTShareObjects shares
    EXPECT(create(1, 2) == (U)INVALID && create(1, 0x41) == (U)INVALID);  // 10
    EXPECT(!create(1, 0x43) && name == 0 && !gone(devices[0], resource)); // 11
    EXPECT(!create(2, 3) && resource && name && name != 0x1234);         // 12
    U first = resource, of_first[2] = { handles[0], handles[1] }, called = name;

    // What it is like, and it does not open with less room
    clear();
    AT(U, 0, 0) = devices[1], AT(U, 4, 4) = called;
    EXPECT(!D3DKMTQueryResourceInfo(d) && AT(U, 16, 12) == 3 && AT(U, 20, 16) == 32 && AT(U, 24, 20) == 1 && AT(U, 28, 24) == 2); // 13
    EXPECT(open(devices[1], called, 1, 40) == (U)INVALID && open(devices[1], called, 2, 31) == (U)INVALID); // 14
    EXPECT(open(devices[1], called + 0x40, 2, 40) == (U)INVALID && open(devices[1], first, 2, 40) == (U)INVALID); // 15
    EXPECT(!open(devices[1], called, 2, 40) && again && again != first && opened[0] && opened[1] != of_first[1]); // 16
    U kept[2] = { opened[0], opened[1] };
    EXPECT(seen_runtime[0] == 7 && seen_runtime[2] == 9 && seen_common[0] == 6 && AT(U, 64, 36) == 32); // 17
    EXPECT(seen_at[0] == (P)seen_private && seen_at[1] == (P)(seen_private + 2) && seen_private[2] == private[1][0]); // 18

    // The same memory for both devices. It stays when the first one lets go of it.
    U64 at = place(1, opened[1]);
    volatile U *mine = look(devices[0], of_first[1]), *theirs = look(devices[1], opened[1]);
    EXPECT(at && mine && theirs);                                        // 19
    mine[5] = 0x55;
    EXPECT(theirs[5] == 0x55);                                           // 20
    EXPECT(!on(D3DKMTUnlock2, devices[0], of_first[1]) && !gone(devices[0], first)); // 21
    EXPECT(theirs[5] == 0x55 && fill(1, 0, at, 0x77) && full(theirs, 0x77)); // 22
    // It can still be opened, until a part of it is gone everywhere.
    EXPECT(!open(devices[0], called, 2, 40) && !gone(devices[0], again)); // 23
    clear();
    AT(U, 0, 0) = devices[1], AT(P, 8, 8) = (P)kept, AT(U, 16, 12) = 1;
    EXPECT(!D3DKMTDestroyAllocation2(d) && open(devices[1], called, 2, 40) == (U)INVALID); // 24

    // The same work in two contexts, and work that only seems to be done
    EXPECT(create(1, 1) == 0 && (theirs = look(devices[0], handles[0])) && (at = place(0, handles[0]))); // 25
    EXPECT(fill(2, 0, at, 0x99) && full(theirs, 0x99));                  // 26
    EXPECT(fill(2, 1, at, 0xaa) && full(theirs, 0x99));                  // 27
    U second = contexts[1];
    contexts[1] = contexts[0];
    EXPECT(submit(2, 0, commands) == (U)INVALID && submit(0, 0, commands) == (U)INVALID); // 28
    contexts[1] = second + 0x40000;
    EXPECT(submit(2, 0, commands) == (U)INVALID && submit(1, 2, commands) == (U)REFUSED); // 29
    contexts[1] = second;

    // No pictures, and no wrong address yet
    EXPECT(!state(2, 0) && !AT(U, 16, 16) && !state(4, 0) && !AT(U, 16, 16) && state(2, 16) == (U)INVALID); // 30
    EXPECT(!state(6, 0) && !d[12] && !state(1, 0) && AT(U, 8, 8) == ACTIVE); // 31
    EXPECT(!state(5, 0) && AT(U64, 8, 8) == ~0ull && AT(U64, 32, 32) == 0); // 32
    U64 nowhere = 77ull << 32;
    EXPECT(!submit(1, 0, nowhere) && done());                            // 33
    EXPECT(!state(1, 0) && AT(U, 8, 8) == PAGE_FAULT && !state(5, 0) && AT(U64, 32, 32) == nowhere); // 34

    // The second device ends with what it has opened.
    EXPECT(!on(D3DKMTDestroyDevice, devices[1], 0) && full(theirs, 0x99)); // 35
    EXPECT(!on(D3DKMTDestroyDevice, devices[0], 0));                     // 36
    ExitProcess(0);
}
