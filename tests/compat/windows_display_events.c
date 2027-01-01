// SPDX-License-Identifier: MIT
// A Windows program hears by an event that the contexts of a card have got somewhere
// (#3105). Like windows_display_order.c it needs no commands for a certain card.
// Exit 0: all right. Otherwise the number of the failed check. With the letter w it waits
// without a limit until the card goes, and ends with 82.
typedef unsigned U;
typedef unsigned long long U64;
typedef unsigned char U8;
typedef __UINTPTR_TYPE__ P;
#define API __declspec(dllimport) U __stdcall
#define CALL(name) API D3DKMT##name(void *);
CALL(EnumAdapters2) CALL(CreateDevice) CALL(DestroyDevice) CALL(CreateContextVirtual) CALL(DestroyContext)
CALL(CreateSynchronizationObject) CALL(CreateSynchronizationObject2) CALL(DestroySynchronizationObject)
CALL(WaitForSynchronizationObject) CALL(SignalSynchronizationObject) CALL(SignalSynchronizationObject2)
CALL(SignalSynchronizationObjectFromGpu2) CALL(SignalSynchronizationObjectFromCpu)
CALL(WaitForSynchronizationObjectFromCpu)
__declspec(dllimport) void __stdcall Sleep(U);
API GetTickCount(void);
__declspec(dllimport) P __stdcall CreateThread(void *, P, U (__stdcall *)(void *), void *, U, U *);
__declspec(dllimport) void __stdcall ExitProcess(U);
API WaitForSingleObject(P, U);
API CloseHandle(P);
API DuplicateHandle(P, P, P, P *, U, U, U);
__declspec(dllimport) P __stdcall GetCurrentProcess(void);
__declspec(dllimport) P __stdcall CreateEventA(void *, U, U, const char *);
__declspec(dllimport) P __stdcall CreateMutexA(void *, U, const char *);
__declspec(dllimport) const char *__stdcall GetCommandLineA(void);

#define WIDE (sizeof(void *) == 8)
enum { SEMAPHORE = 2, EVENT = 4, MONITORED = 5, ENQUEUE = 2, REWIND = 4, FOREVER = ~0u, LATE = 258 };
enum { INVALID = (int)0xc000000d, BAD_HANDLE = (int)0xc0000008, DENIED = (int)0xc0000022, REFUSED = (int)0xc00000bb };
static U code;
#define EXPECT(what) do { code++; if (!(what)) ExitProcess(code); } while (0)
static U8 _Alignas(8) d[512];
static void clear(void) { for (U i = 0; i < sizeof d; i++) ((volatile U8 *)d)[i] = 0; }
#define AT(type, wide, narrow) (*(type *)(d + (WIDE ? (wide) : (narrow))))
static U device, first, second, gate;

static U context(void) {
    clear();
    AT(U, 0, 0) = device;
    return D3DKMTCreateContextVirtual(d) ? 0 : AT(U, 32, 28);
}
static U leave(U which) {
    clear();
    AT(U, 0, 0) = which;
    return D3DKMTDestroyContext(d);
}
// The handle of the object, or 0 and the status
static U status;
static U note(P event) {
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = EVENT, AT(P, 16, 16) = event;
    status = D3DKMTCreateSynchronizationObject2(d);
    return status ? 0 : AT(U, 88, 88);
}
static U old(U (__stdcall *call)(void *), U on, U object) {
    clear();
    AT(U, 0, 0) = on, AT(U, 4, 4) = 1, AT(U, 8, 8) = object;
    return call(d);
}
static U stand(U on) { return old(D3DKMTWaitForSynchronizationObject, on, gate); }
static U open(U on) { return old(D3DKMTSignalSynchronizationObject, on, gate); }
// The second form, for `on` and perhaps another context
static U signal(U on, U other, U object, U flags, P event) {
    clear();
    AT(U, 0, 0) = on, AT(U, 4, 4) = object != 0, AT(U, 8, 8) = object, AT(U, 136, 136) = flags;
    AT(U, 140, 140) = other != 0, AT(U, 144, 144) = other, AT(P, 400, 400) = event;
    return D3DKMTSignalSynchronizationObject2(d);
}
static U together(U count, U object, U flags, P event) {
    static U contexts[2], objects[1];
    contexts[0] = first, contexts[1] = second, objects[0] = object;
    clear();
    AT(U, 0, 0) = object != 0, AT(P, 8, 4) = (P)objects, AT(U, 16, 8) = flags;
    AT(U, 20, 12) = count, AT(P, 24, 16) = (P)contexts, AT(P, 32, 24) = event;
    return D3DKMTSignalSynchronizationObjectFromGpu2(d);
}
static int comes(P event) { return WaitForSingleObject(event, 5000) == 0; }
static int shows(volatile U64 *seen, U64 value) {
    for (U i = 0; i < 500 && *seen != value; i++) Sleep(10);
    return *seen == value;
}
static U until(U fence, U64 *value, P event) {
    static U fences[1];
    fences[0] = fence;
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)fences, AT(P, 16, 12) = (P)value, AT(P, 24, 16) = event;
    return D3DKMTWaitForSynchronizationObjectFromCpu(d);
}
// Two threads wait for each other, each with a fence. `d` belongs to the first one.
enum { ROUNDS = 100, TURNS = 5 };
static U pair[2];
static U turn(U (__stdcall *call)(void *), U which, U64 value) {
    U8 _Alignas(8) a[64] = {0};
    *(U *)a = device, *(U *)(a + 4) = 1, *(P *)(a + 8) = (P)&pair[which], *(P *)(a + (WIDE ? 16 : 12)) = (P)&value;
    return call(a);
}
static U __stdcall echo(void *none) {
    (void)none;
    for (U64 i = 1; i <= ROUNDS * TURNS; i++)
        if (turn(D3DKMTWaitForSynchronizationObjectFromCpu, 0, i) || turn(D3DKMTSignalSynchronizationObjectFromCpu, 1, i)) return 1;
    return 0;
}
static int stays(P event) { return WaitForSingleObject(event, 200) == LATE; }

void mainCRTStartup(void) {
    static struct { U handle, luid[2], sources, precise; } list[16];
    const char *letter = GetCommandLineA();
    while (*letter) letter++;
    AT(U, 0, 0) = 16, AT(P, 8, 4) = (P)list;
    EXPECT(!D3DKMTEnumAdapters2(d) && AT(U, 0, 0) == 1);                 // 1
    clear();
    AT(U, 0, 0) = list[0].handle;
    EXPECT(!D3DKMTCreateDevice(d) && (device = AT(U, 12, 8)));           // 2
    EXPECT((first = context()) && (second = context()));                 // 3
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = SEMAPHORE, AT(U, 8, 8) = 1;
    EXPECT(!D3DKMTCreateSynchronizationObject(d) && (gate = AT(U, 72, 72))); // 4
    // They forget that they were set as soon as somebody has seen it.
    P event = CreateEventA(0, 0, 0, 0), other = CreateEventA(0, 0, 0, 0), self = GetCurrentProcess();
    EXPECT(event && other);                                              // 5
    U object = note(event);
    EXPECT(object);                                                      // 6

    if (letter[-1] == 'w') {
        if (stand(first) || signal(first, 0, object, 0, 0) || signal(first, 0, 0, ENQUEUE, other)) ExitProcess(code);
        if (WaitForSingleObject(event, FOREVER) || WaitForSingleObject(other, FOREVER)) ExitProcess(code);
        ExitProcess(context() ? 83 : 82);
    }

    // Only an event, and one that the program may set
    P mutex = CreateMutexA(0, 0, 0), look = 0;
    EXPECT(mutex && DuplicateHandle(self, event, self, &look, 0x100000, 0, 0)); // 7
    EXPECT(!note(0) && status == (U)BAD_HANDLE && !note(mutex) && status == (U)BAD_HANDLE); // 8
    EXPECT(!note(look) && status == (U)DENIED);                          // 9
    EXPECT(signal(first, 0, 0, ENQUEUE, mutex) == (U)BAD_HANDLE && together(1, 0, ENQUEUE, look) == (U)DENIED); // 10

    // It comes when the context is there, each time again.
    EXPECT(!stand(first) && !signal(first, 0, object, 0, 0) && stays(event)); // 11
    EXPECT(!open(second) && comes(event) && stays(event));               // 12
    EXPECT(!together(1, object, 0, 0) && comes(event));                  // 13
    // The program closes its handle, but the object still has the event.
    P copy = 0;
    EXPECT(DuplicateHandle(self, event, self, &copy, 0, 0, 2) && CloseHandle(event)); // 14
    EXPECT(!signal(first, 0, object, 0, 0) && comes(copy));              // 15
    clear();
    AT(U, 0, 0) = object;
    EXPECT(!D3DKMTDestroySynchronizationObject(d) && signal(first, 0, object, 0, 0) == (U)INVALID); // 16

    // Without an object: once, when both contexts are there
    EXPECT(!stand(first) && !signal(first, second, 0, ENQUEUE, other) && stays(other)); // 17
    EXPECT(!open(second) && comes(other) && stays(other));               // 18
    EXPECT(!stand(second) && !together(2, 0, ENQUEUE, other) && stays(other)); // 19
    EXPECT(!open(first) && comes(other) && stays(other));                // 20
    EXPECT(signal(first, 0, gate, ENQUEUE, other) == (U)INVALID && together(1, gate, ENQUEUE, other) == (U)INVALID); // 21
    EXPECT(signal(first, 0, gate, 8, 0) == (U)REFUSED && stays(other));  // 22
    // A context that ends is never there.
    EXPECT(!stand(second) && !together(2, 0, ENQUEUE, other) && !leave(second) && stays(other)); // 23
    EXPECT(!open(first) && stays(other));                                // 24

    // A wait for a fence with an event returns at once.
    static U fence;
    static U64 value = 3;
    volatile U64 *seen;
    clear();
    AT(U, 0, 0) = device, AT(U, 8, 8) = MONITORED;
    EXPECT(!D3DKMTCreateSynchronizationObject2(d) && (fence = AT(U, 88, 88))); // 25
    seen = (volatile U64 *)AT(P, 24, 24);
    clear();
    AT(U, 0, 0) = device, AT(U, 4, 4) = 1, AT(P, 8, 8) = (P)&fence, AT(P, 16, 12) = (P)&value, AT(P, 24, 16) = other;
    EXPECT(!D3DKMTWaitForSynchronizationObjectFromCpu(d) && stays(other)); // 26
    AT(P, 24, 16) = 0;
    EXPECT(!D3DKMTSignalSynchronizationObjectFromCpu(d) && comes(other)); // 27

    // A context may also set a fence back, as the driver of a real card does. Who waits
    // for the old value again waits until it comes again.
    value = 9;
    EXPECT(!together(1, fence, REWIND, (P)&value) && shows(seen, 9));    // 28
    value = 5;
    EXPECT(!together(1, fence, REWIND, (P)&value) && shows(seen, 5));    // 29
    value = 7;
    EXPECT(!until(fence, &value, other) && stays(other));                // 30
    EXPECT(!together(1, fence, 0, (P)&value) && comes(other) && *seen == 7); // 31
    value = 2;
    EXPECT((second = context()) && !together(2, fence, REWIND, (P)&value) && shows(seen, 2) && !leave(second)); // 32
    // Who waited before the fence went back still gets through.
    static U64 top = 20, low = 4;
    EXPECT(!until(fence, &top, other) && !together(1, fence, 0, (P)&top) && !together(1, fence, REWIND, (P)&low)); // 33
    EXPECT(comes(other) && shows(seen, 4));                              // 34

    // Who waits goes on when the fence is there, not only at the next tick of the clock.
    // With ticks 200 waits take more than 100 ms. The kernel writes down the first calls of
    // each kind, which takes longer than the waits, so the fastest of five turns counts.
    for (U i = 0; i < 2; i++) {
        clear();
        AT(U, 0, 0) = device, AT(U, 8, 8) = MONITORED;
        EXPECT(!D3DKMTCreateSynchronizationObject2(d) && (pair[i] = AT(U, 88, 88))); // 35, 36
    }
    P thread = CreateThread(0, 0, echo, 0, 0, 0);
    U good = 1, best = ~0u;
    for (U64 n = 0; n < TURNS; n++) {
        U since = GetTickCount();
        for (U64 i = n * ROUNDS + 1; i <= (n + 1) * ROUNDS; i++)
            good &= !turn(D3DKMTSignalSynchronizationObjectFromCpu, 0, i) && !turn(D3DKMTWaitForSynchronizationObjectFromCpu, 1, i);
        since = GetTickCount() - since;
        best = since < best ? since : best;
    }
    EXPECT(thread && good && !WaitForSingleObject(thread, 5000));        // 37
    EXPECT(best < 50);                                                   // 38

    // The device ends while an event is still to come, and the system cleans up.
    second = context();
    EXPECT(note(copy) && second && !together(2, 0, ENQUEUE, other) && comes(other)); // 39
    EXPECT(!stand(first) && !stand(first) && !signal(first, 0, 0, ENQUEUE, other)); // 40
    clear();
    AT(U, 0, 0) = device;
    EXPECT(!D3DKMTDestroyDevice(d) && stays(other));                     // 41
    ExitProcess(0);
}
