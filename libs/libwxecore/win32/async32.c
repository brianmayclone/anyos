// SPDX-License-Identifier: MIT
// PE32 overlapped file transfers, user APCs, registered waits and the
// remaining dispatcher calls. Disk transfers finish inline in the kernel, so
// a completion routine is queued to the calling thread before the call
// returns and runs in that thread's next alertable wait.
#include "runtime.h"
extern u32 __stdcall GetLastError(void);
extern u32 __stdcall GetTickCount(void);
extern u32 __stdcall GetCurrentThreadId(void);
extern u32 __stdcall GetThreadId(u32);
extern u32 __stdcall GetProcessHeap(void);
extern void *__stdcall HeapAlloc(u32, u32, u32);
extern int __stdcall HeapFree(u32, u32, void *);
extern int __stdcall PostQueuedCompletionStatus(u32, u32, u32, u32);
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


static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
typedef u32 ApcHandle;
#include "apc.h"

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
    case 0xc000014b: return 109;   // ERROR_BROKEN_PIPE
    case 0x80000005: return 234;   // ERROR_MORE_DATA
    default: return status >> 16 == 0xc007 ? status & 0xffff : 1117;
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
    // The lowest bit of the event keeps a transfer away from the port.
    uint64_t binding[2] = {0};
    if (ok && !(ov->event & 1) && !wxe_call(0x2a4, h, 4, U(binding), 0) && binding[0])
        PostQueuedCompletionStatus((u32)binding[0], ov->bytes, (u32)binding[1], U(ov));
    if (ov->event) {
        u32 error = GetLastError();
        SetEvent(ov->event);
        SetLastError(error);
    }
    return ok;
}
// The event member belongs to the application in the extended calls.
int submit_pipe_routine(u32, u32, void *, u32, void *, int, void *);
static int extended(u32 h, const void *data, u32 n, Overlapped *ov, void *routine, int write) {
    if (!ov || !routine) return fail(87);
    u32 ticket = h >> 24 == 0x52 && wxe_call(0x30d, 15, h, 0, 0) ? (u32)wxe_call(0x30d, 8, h, 0, 0) : 0;
    if (ticket) return submit_pipe_routine(h, ticket, (void *)data, n, ov, write, routine);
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
    u32 status, event = ov->event & ~1u;
    // Only requests on named pipes stay pending. A manual event may still be
    // set from outside, so the status decides.
    while ((status = __atomic_load_n(&ov->status, __ATOMIC_ACQUIRE)) == 0x103 && wait)
        if (!event) {
            // The pipe is signaled at the end, maybe that of another request.
            if (!WaitForSingleObject(h, 100) && __atomic_load_n(&ov->status, __ATOMIC_ACQUIRE) == 0x103) Sleep(1);
        }
        else if (WaitForSingleObject(event, 100) == UINT32_MAX) return 0;
    if (status != 0x103) *bytes = ov->bytes;
    return status ? fail(status_error(status)) : 1;
}
// Nothing is ever left pending on a file, unlike on a named pipe.
int wxe_cancel_reads(u32, u32 *, int);
static int overlapped_pipe(u32 h) { return wxe_call(0x30d, 8, h, 0, 0) != 0; }
int WxeCancelSocket(u32, const u32 *);
int wxe_end_watches(u32, u32 *, int);
static int is_socket(u32 h) { return h >> 24 == 0x4e; }
int WIN(CancelIo, 4) CancelIo(u32 h) {
    if (is_socket(h)) return WxeCancelSocket(h, NULL), 1;
    if (overlapped_pipe(h)) return wxe_cancel_reads(h, NULL, 1);
    if (!h || h == UINT32_MAX) return fail(6);
    wxe_end_watches(h, NULL, 1);
    return 1;
}
int WIN(CancelIoEx, 8) CancelIoEx(u32 h, void *ov) {
    if (is_socket(h)) return WxeCancelSocket(h, ov) ? 1 : fail(1168);
    if (overlapped_pipe(h)) return wxe_cancel_reads(h, ov, 0);
    if (!h || h == UINT32_MAX) return fail(6);
    return wxe_end_watches(h, ov, 0) ? 1 : fail(1168); // ERROR_NOT_FOUND
}

// ---- Dispatcher
u32 WIN(SignalObjectAndWait, 16) SignalObjectAndWait(u32 signal, u32 object, u32 ms, int alertable) {
    if (!SetEvent(signal) && !ReleaseSemaphore(signal, 1, NULL) && !ReleaseMutex(signal)) return UINT32_MAX;
    return WaitForSingleObjectEx(object, ms, alertable);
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

// ---- Tool Help, see toolhelp.c for modules and heaps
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
u32 WIN(GetProcessHeaps, 8) GetProcessHeaps(u32 n, u32 *out) {
    if (n && out) out[0] = GetProcessHeap();
    return 1;
}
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
