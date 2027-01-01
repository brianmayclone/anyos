// SPDX-License-Identifier: MIT
// A Windows program orders the work of two contexts of a card with a mutex, a semaphore
// and a fence of the older kind (#3105). Only waiting and signalling stand in the queues,
// so this needs no commands for a certain card, but a card with a driver for 3D.
// Exit 0: all right. Otherwise the number of the failed check.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport) U __stdcall
#define CALL(name) API D3DKMT##name(void *);
CALL(EnumAdapters2) CALL(CreateDevice) CALL(DestroyDevice) CALL(CreateContextVirtual) CALL(DestroyContext)
CALL(CreateSynchronizationObject) CALL(CreateSynchronizationObject2) CALL(DestroySynchronizationObject)
CALL(WaitForSynchronizationObject) CALL(SignalSynchronizationObject)
CALL(WaitForSynchronizationObject2) CALL(SignalSynchronizationObject2)
CALL(SignalSynchronizationObjectFromGpu) CALL(WaitForSynchronizationObjectFromCpu)
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) void __stdcall Sleep(U);

#define WIDE (sizeof(void *) == 8)
#define INVALID 0xc000000du
enum { MUTEX = 1, SEMAPHORE = 2, FENCE = 3, MONITORED = 5 };
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)
static U8 _Alignas(8) d[512];
static void clear(void) { for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0; }
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))
static U device, first, second, fence;
static volatile U64 *seen;
static U64 value;

static U context(void) {
    clear();
    AT(U, 0, 0) = device;
    return D3DKMTCreateContextVirtual(d) ? 0 : AT(U, 32, 28);
}
static U make(U kind, U a, U b) {
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = kind, AT(U, 8, 8) = a, AT(U, 12, 12) = b;
    return D3DKMTCreateSynchronizationObject(d) ? 0 : AT(U, 72, 72);
}
static U old(U (__stdcall *call)(void *), U on, U object) {
    clear();
    AT(U, 0, 0) = on, AT(U, 4, 4) = 1, AT(U, 8, 8) = object;
    return call(d);
}
static U drop(U object) {
    clear();
    AT(U, 0, 0) = object;
    return D3DKMTDestroySynchronizationObject(d);
}
// The context raises the fence that the program sees, once it gets there.
static int mark(U on) {
    value++;
    clear();
    AT(U, 0, 0) = on, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 16) = (P)&value;
    return !D3DKMTSignalSynchronizationObjectFromGpu(d);
}
static int comes(void) {
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 12) = (P)&value;
    return !D3DKMTWaitForSynchronizationObjectFromCpu(d) && *seen == value;
}
static int stays(void) { Sleep(200); return *seen == value - 1; }

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    AT(U, 0, 0) = 16, AT(P, 8, 4) = (P)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && AT(U, 0, 0) == 1);                 // 1
    clear();
    AT(U, 0, 0) = list[0].handle;
    EXPECT(!D3DKMTCreateDevice(d) && (device = AT(U, 12, 8)));           // 2
    EXPECT((first = context()) && (second = context()));                 // 3
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = MONITORED;
    EXPECT(!D3DKMTCreateSynchronizationObject2(d) && (fence = AT(U, 88, 88))); // 4
    seen = (volatile U64 *)AT(P, 24, 24);

    // One context has the mutex, the other one waits for it.
    U mutex = make(MUTEX, 0, 0);
    EXPECT(mutex);                                                       // 5
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, first, mutex) && mark(first) && comes()); // 6
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, second, mutex) && mark(second) && stays()); // 7
    EXPECT(!old(D3DKMTSignalSynchronizationObject, first, mutex) && comes()); // 8
    // The context that has it now ends, and the next one goes on.
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, first, mutex) && mark(first) && stays()); // 9
    clear();
    AT(U, 0, 0) = second;
    EXPECT(!D3DKMTDestroyContext(d) && comes());                         // 10
    EXPECT(!drop(mutex) && drop(mutex) == INVALID);                      // 11
    EXPECT(old(D3DKMTWaitForSynchronizationObject, first, mutex) == INVALID); // 12
    mutex = make(MUTEX, 1, 0);
    EXPECT(mutex && !old(D3DKMTWaitForSynchronizationObject, first, mutex) && mark(first) && stays()); // 13
    EXPECT(!drop(mutex) && comes());                                     // 14

    U semaphore = make(SEMAPHORE, 2, 1);
    EXPECT((second = context()) && semaphore);                           // 15
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, first, semaphore) && mark(first) && comes()); // 16
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, first, semaphore) && mark(first) && stays()); // 17
    EXPECT(!old(D3DKMTSignalSynchronizationObject, second, semaphore) && comes()); // 18
    EXPECT(!make(SEMAPHORE, 0, 0) && !make(SEMAPHORE, 1, 2) && !make(FENCE, 0, 0)); // 19

    // A fence without a value in memory, with the second form of the calls
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = FENCE, AT(U64, 16, 16) = 5;
    EXPECT(!D3DKMTCreateSynchronizationObject2(d));                      // 20
    U older = AT(U, 88, 88);
    clear();
    AT(U, 0, 0) = first, AT(U, 4, 4) = 1, AT(U, 8, 8) = older, AT(U64, 136, 136) = 6;
    EXPECT(!D3DKMTWaitForSynchronizationObject2(d) && mark(first) && stays()); // 21
    clear();
    AT(U, 0, 0) = second, AT(U, 4, 4) = 1, AT(U, 8, 8) = older, AT(U64, 400, 400) = 6;
    EXPECT(!D3DKMTSignalSynchronizationObject2(d) && comes());           // 22
    EXPECT(old(D3DKMTWaitForSynchronizationObject, first, older) == INVALID); // 23
    EXPECT(old(D3DKMTWaitForSynchronizationObject, first, device) == INVALID); // 24

    // The device ends while a context waits, and the system cleans up.
    EXPECT(!old(D3DKMTWaitForSynchronizationObject, first, semaphore) && mark(first) && stays()); // 25
    clear();
    AT(U, 0, 0) = device;
    EXPECT(!D3DKMTDestroyDevice(d));                                     // 26
    EXPECT(drop(semaphore) == INVALID);                                  // 27
    ExitProcess(0);
}
