// SPDX-License-Identifier: MIT
// PE32 overlapped file transfers, user APCs, registered waits and the
// remaining dispatcher calls. Disk transfers finish inline in the kernel, so
// a completion routine is queued to the calling thread before the call
// returns and runs in that thread's next alertable wait.
#include "runtime.h"
extern u32 __stdcall GetLastError(void);
extern u32 __stdcall GetCurrentThreadId(void);
extern u32 __stdcall GetProcessHeap(void);
extern void *__stdcall HeapAlloc(u32, u32, u32);
extern int __stdcall HeapFree(u32, u32, void *);
extern u32 __stdcall CreateEventW(const u32 *, int, int, const u16 *);
extern int __stdcall SetEvent(u32);
extern int __stdcall ResetEvent(u32);
extern int __stdcall ReleaseMutex(u32);
extern int __stdcall ReleaseSemaphore(u32, int, int *);
extern int __stdcall CloseHandle(u32);
extern u32 __stdcall WaitForSingleObject(u32, u32);
extern u32 __stdcall WaitForSingleObjectEx(u32, u32, int);
extern u32 __stdcall WaitForMultipleObjects(u32, const u32 *, int, u32);
extern u32 __stdcall CreateThread(const u32 *, u32, u32 (__stdcall *)(void *), void *, u32, u32 *);

extern u32 __stdcall GetThreadId(u32);
extern u32 __stdcall GetProcessIdOfThread(u32);
extern u32 __stdcall GetCurrentProcessId(void);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static u32 lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

// ---- User APCs of this process, in the order of their arrival.
typedef struct Apc {
    struct Apc *next;
    u32 thread;
    void *proc;
    u32 args[3];
    int io;
} Apc;
static Apc *first, **last = &first;
static u32 queued;

static int queue_apc(u32 thread, void *proc, int io, u32 a, u32 b, u32 c) {
    Apc *apc = HeapAlloc(GetProcessHeap(), 0, sizeof *apc);
    if (!apc) return fail(8);
    *apc = (Apc){NULL, thread, proc, {a, b, c}, io};
    enter();
    *last = apc;
    last = &apc->next;
    __atomic_add_fetch(&queued, 1, __ATOMIC_RELEASE);
    leave();
    return 1;
}
// Run what is due for the calling thread. Routines run outside the lock and
// may queue further ones, which belong to the same alertable wait.
int wxe_run_apcs(void) {
    int ran = 0;
    if (!__atomic_load_n(&queued, __ATOMIC_ACQUIRE)) return 0;
    u32 me = GetCurrentThreadId();
    for (;;) {
        enter();
        Apc **link = &first;
        while (*link && (*link)->thread != me) link = &(*link)->next;
        Apc *apc = *link;
        if (apc) {
            if (!(*link = apc->next)) last = link;
            __atomic_sub_fetch(&queued, 1, __ATOMIC_RELEASE);
        }
        leave();
        if (!apc) return ran;
        Apc copy = *apc;
        HeapFree(GetProcessHeap(), 0, apc);
        if (copy.io) ((void (__stdcall *)(u32, u32, u32))copy.proc)(copy.args[0], copy.args[1], copy.args[2]);
        else ((void (__stdcall *)(u32))copy.proc)(copy.args[0]);
        ran = 1;
    }
}
// Threads that sleep until a routine arrives, each with its own event.
typedef struct Sleeper {
    struct Sleeper *next;
    u32 thread, event;
} Sleeper;
static Sleeper *sleepers;

// Sleep until a routine for this thread is due or the time is over.
u32 wxe_alertable_sleep(u32 ms) {
    Sleeper me = {NULL, GetCurrentThreadId(), CreateEventW(NULL, 0, 0, NULL)};
    if (!me.event) return 0;
    enter();
    me.next = sleepers;
    sleepers = &me;
    leave();
    // A routine queued before this point is still found by the first look.
    int ran = wxe_run_apcs();
    if (!ran && !WaitForSingleObject(me.event, ms)) ran = wxe_run_apcs();
    enter();
    Sleeper **link = &sleepers;
    while (*link != &me) link = &(*link)->next;
    *link = me.next;
    leave();
    CloseHandle(me.event);
    return ran ? 0xc0 : 0; // WAIT_IO_COMPLETION
}
// The thread runs the routine in its next alertable wait. What a thread has
// not run when it ends is dropped with it.
void wxe_drop_apcs(void) {
    if (!__atomic_load_n(&queued, __ATOMIC_ACQUIRE)) return;
    u32 me = GetCurrentThreadId();
    enter();
    for (Apc **link = &first; *link;) {
        Apc *apc = *link;
        if (apc->thread != me) {
            link = &apc->next;
            continue;
        }
        if (!(*link = apc->next)) last = link;
        __atomic_sub_fetch(&queued, 1, __ATOMIC_RELEASE);
        HeapFree(GetProcessHeap(), 0, apc);
    }
    leave();
}
u32 WIN(QueueUserAPC, 12) QueueUserAPC(void *proc, u32 thread, u32 data) {
    if (!proc) return fail(87);
    u32 id = GetThreadId(thread);
    if (!id) return 0;
    if (thread != UINT32_MAX - 1) {
        if (GetProcessIdOfThread(thread) != GetCurrentProcessId()) return fail(5);
        if (WaitForSingleObject(thread, 0) != 258) return fail(31); // it has ended
    }
    if (!queue_apc(id, proc, 0, data, 0, 0)) return 0;
    enter();
    for (Sleeper *s = sleepers; s; s = s->next)
        if (s->thread == id) SetEvent(s->event);
    leave();
    return 1;
}

// ---- Overlapped files
typedef struct {
    u32 status, bytes, offset, offset_high, event;
} Overlapped;
static u32 status_error(u32 status) {
    switch (status) {
    case 0: return 0;
    case 0x103: return 996;        // ERROR_IO_INCOMPLETE
    case 0xc0000011: return 38;    // ERROR_HANDLE_EOF
    case 0xc0000120: return 995;   // ERROR_OPERATION_ABORTED
    case 0xc0000054: return 33;
    case 0xc0000022: return 5;
    case 0xc0000005: return 998;
    case 0xc000000d: return 87;
    case 0xc0000008: return 6;
    default: return 1117;
    }
}
static int positioned(u32 h, const void *data, u32 n, u32 *done, Overlapped *ov, int write) {
    // The service uses the Win64 record. Signal the caller's event only
    // after the 32-bit record is complete.
    uint64_t record[4] = {0, 0, ov->offset | (uint64_t)ov->offset_high << 32, 0};
    u32 bytes = 0;
    int ok = (int)wxe_call8(write ? 0x2ba : 0x2b9, h, U(data), n, U(&bytes), U(record), 0, 0, 0);
    u32 error = ok ? 0 : GetLastError();
    ov->bytes = (u32)record[1];
    if (done) *done = (u32)record[1];
    // A request that failed before it started has no completion status.
    __atomic_store_n(&ov->status, !ok && !record[0] ? 0xc000000d : (u32)record[0], __ATOMIC_RELEASE);
    return ok ? 1 : fail(error);
}
int wxe_overlapped(u32 h, const void *data, u32 n, u32 *done, void *overlap, int write) {
    Overlapped *ov = overlap;
    if (ov->event && !ResetEvent(ov->event)) return 0;
    int ok = positioned(h, data, n, done, ov, write);
    if (ov->event) {
        u32 error = GetLastError();
        SetEvent(ov->event);
        SetLastError(error);
    }
    return ok;
}
// The event member belongs to the application in the extended calls.
static int extended(u32 h, const void *data, u32 n, Overlapped *ov, void *routine, int write) {
    if (!ov || !routine) return fail(87);
    return positioned(h, data, n, NULL, ov, write) &&
           queue_apc(GetCurrentThreadId(), routine, 1, 0, ov->bytes, U(ov));
}
int WIN(ReadFileEx, 20) ReadFileEx(u32 h, void *data, u32 n, Overlapped *ov, void *routine) {
    return extended(h, data, n, ov, routine, 0);
}
int WIN(WriteFileEx, 20) WriteFileEx(u32 h, const void *data, u32 n, Overlapped *ov, void *routine) {
    return extended(h, data, n, ov, routine, 1);
}
int WIN(GetOverlappedResult, 16) GetOverlappedResult(u32 h, Overlapped *ov, u32 *bytes, int wait) {
    (void)h;
    if (!ov || !bytes) return fail(87);
    u32 status = __atomic_load_n(&ov->status, __ATOMIC_ACQUIRE);
    if (status == 0x103 && wait) {
        if (!ov->event) return fail(50);
        if (WaitForSingleObject(ov->event, UINT32_MAX)) return 0;
        status = __atomic_load_n(&ov->status, __ATOMIC_ACQUIRE);
    }
    if (status) return fail(status_error(status));
    *bytes = ov->bytes;
    return 1;
}
// Nothing is ever left pending on a file.
int WIN(CancelIo, 4) CancelIo(u32 h) { return !h || h == UINT32_MAX ? fail(6) : 1; }
int WIN(CancelIoEx, 8) CancelIoEx(u32 h, void *ov) {
    (void)ov;
    return !h || h == UINT32_MAX ? fail(6) : fail(1168); // ERROR_NOT_FOUND
}

// ---- Dispatcher
u32 WIN(SignalObjectAndWait, 16) SignalObjectAndWait(u32 signal, u32 object, u32 ms, int alertable) {
    if (!SetEvent(signal) && !ReleaseSemaphore(signal, 1, NULL) && !ReleaseMutex(signal)) return UINT32_MAX;
    return WaitForSingleObjectEx(object, ms, alertable);
}
int WIN(PulseEvent, 4) PulseEvent(u32 h) {
    if (!SetEvent(h)) return 0;
    Sleep(0);
    return ResetEvent(h);
}

// ---- Registered waits, one thread each
typedef void (__stdcall *WaitRoutine)(void *, unsigned char);
typedef struct {
    u32 object, stop, completion, thread, tid, ms, flags, users;
    int cancelled, running;
    WaitRoutine routine;
    void *context;
} Registration;
static void release(Registration *r) {
    if (__atomic_sub_fetch(&r->users, 1, __ATOMIC_ACQ_REL)) return;
    if (r->completion) SetEvent(r->completion);
    CloseHandle(r->stop);
    HeapFree(GetProcessHeap(), 0, r);
}
static u32 __stdcall watch(void *arg) {
    Registration *r = arg;
    const u32 objects[2] = {r->stop, r->object};
    r->tid = GetCurrentThreadId();
    do {
        u32 status = WaitForMultipleObjects(2, objects, 0, r->ms);
        if (status != 1 && status != 258) break;
        enter();
        int run = !r->cancelled;
        r->running = run;
        leave();
        if (!run) break;
        r->routine(r->context, status == 258);
        enter();
        r->running = 0;
        leave();
    } while (!(r->flags & 8)); // WT_EXECUTEONLYONCE
    release(r);
    return 0;
}
u32 WIN(RegisterWaitForSingleObjectEx, 20)
RegisterWaitForSingleObjectEx(u32 object, WaitRoutine routine, void *context, u32 ms, u32 flags) {
    if (!object || object == UINT32_MAX || !routine) return (u32)fail(87);
    Registration *r = HeapAlloc(GetProcessHeap(), 8, sizeof *r);
    if (!r) return (u32)fail(8);
    *r = (Registration){.object = object, .routine = routine, .context = context, .ms = ms, .flags = flags, .users = 2};
    r->stop = CreateEventW(NULL, 1, 0, NULL);
    if (r->stop) r->thread = CreateThread(NULL, 0, watch, r, 0, NULL);
    if (r->thread) return U(r);
    if (r->stop) CloseHandle(r->stop);
    HeapFree(GetProcessHeap(), 0, r);
    return (u32)fail(8);
}
int WIN(RegisterWaitForSingleObject, 24)
RegisterWaitForSingleObject(u32 *out, u32 object, WaitRoutine routine, void *context, u32 ms, u32 flags) {
    if (!out) return fail(87);
    *out = RegisterWaitForSingleObjectEx(object, routine, context, ms, flags);
    return *out != 0;
}
int WIN(UnregisterWaitEx, 8) UnregisterWaitEx(u32 handle, u32 completion) {
    Registration *r = PTR(handle);
    if (!r) return fail(6);
    int inside = r->tid == GetCurrentThreadId();
    if (inside && completion == UINT32_MAX) return fail(1131); // ERROR_POSSIBLE_DEADLOCK
    if (completion && completion != UINT32_MAX) r->completion = completion;
    u32 thread = r->thread;
    enter();
    r->cancelled = 1;
    int running = r->running;
    leave();
    SetEvent(r->stop);
    if (completion == UINT32_MAX) WaitForSingleObject(thread, UINT32_MAX);
    CloseHandle(thread);
    release(r);
    return running && completion != UINT32_MAX ? fail(997) : 1;
}
int WIN(UnregisterWait, 4) UnregisterWait(u32 handle) { return UnregisterWaitEx(handle, 0); }

// ---- Tool Help and heaps. Module and heap snapshots cannot be created.
extern int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int WIN(Thread32First, 8) Thread32First(u32 h, void *entry) { return wxe_call(0x2df, h, U(entry), 3, 0); }
int WIN(Thread32Next, 8) Thread32Next(u32 h, void *entry) { return wxe_call(0x2df, h, U(entry), 2, 0); }
static int process(u32 h, u32 *entry, u32 mode) {
    u32 wide[139] = {556}; // PROCESSENTRY32W, the name follows nine words
    if (!entry || entry[0] < 296) return fail(24);
    if (!wxe_call(0x2df, h, U(wide), mode, 0)) return 0;
    for (int i = 1; i < 9; ++i) entry[i] = wide[i];
    entry[0] = 296;
    if (!WideCharToMultiByte(0, 0, (const u16 *)(wide + 9), -1, (char *)(entry + 9), 260, NULL, NULL))
        *(char *)(entry + 9) = 0;
    return 1;
}
int WIN(Process32First, 8) Process32First(u32 h, u32 *entry) { return process(h, entry, 1); }
int WIN(Process32Next, 8) Process32Next(u32 h, u32 *entry) { return process(h, entry, 0); }
#define NO_ENTRY(name) int WIN(name, 8) name(u32 h, void *entry) { return (void)h, (void)entry, fail(18); }
NO_ENTRY(Module32First)
NO_ENTRY(Module32Next)
NO_ENTRY(Module32FirstW)
NO_ENTRY(Module32NextW)
NO_ENTRY(Heap32ListFirst)
NO_ENTRY(Heap32ListNext)
int WIN(Heap32First, 12) Heap32First(void *entry, u32 pid, u32 heap) { return (void)entry, (void)pid, (void)heap, fail(18); }
int WIN(Heap32Next, 4) Heap32Next(void *entry) { return (void)entry, fail(18); }
u32 WIN(GetProcessHeaps, 8) GetProcessHeaps(u32 n, u32 *out) {
    if (n && out) out[0] = GetProcessHeap();
    return 1;
}
int WIN(HeapWalk, 8) HeapWalk(u32 heap, void *entry) { return (void)heap, (void)entry, fail(259); }
// The allocator returns empty pages itself and reports no largest block.
u32 WIN(HeapCompact, 8) HeapCompact(u32 heap, u32 flags) { return (void)heap, (void)flags, SetLastError(0), 0u; }
extern u32 __stdcall HeapSize(u32, u32, const void *);
int WIN(HeapValidate, 12) HeapValidate(u32 heap, u32 flags, const void *p) {
    return !p || HeapSize(heap, flags & 1, p) != UINT32_MAX;
}

// ---- System
extern u32 __stdcall GetWindowsDirectoryW(u16 *, u32);
extern u32 __stdcall GetWindowsDirectoryA(char *, u32);
u32 WIN(GetSystemWindowsDirectoryW, 8) GetSystemWindowsDirectoryW(u16 *out, u32 n) { return GetWindowsDirectoryW(out, n); }
u32 WIN(GetSystemWindowsDirectoryA, 8) GetSystemWindowsDirectoryA(char *out, u32 n) { return GetWindowsDirectoryA(out, n); }
// Only the desktop session decides about sleep. The previous state is the default.
u32 WIN(SetThreadExecutionState, 4) SetThreadExecutionState(u32 flags) {
    return flags & ~0x80000043u ? (u32)fail(87) : 0x80000000u;
}
