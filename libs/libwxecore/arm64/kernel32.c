// SPDX-License-Identifier: MIT
#include "child.h"
#include "timer_api.h"
// Native Windows ARM64 WXE process, thread and exception entry points.
// Only ntdll issues SVC. WXE's private services return Win32 results and
// set LastError in the calling thread's TEB on failure.
#if !defined(_M_ARM64)
#error "Build this file for Windows ARM64"
#endif

typedef unsigned int DWORD;
typedef unsigned long long SIZE_T;
typedef void *HANDLE;
typedef DWORD (*ThreadProc)(void *);

#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
#define CURRENT_PROCESS ((HANDLE)-1)
#define CURRENT_THREAD ((HANDLE)-2)

IMPORT int NtTerminateProcess(HANDLE process, DWORD code);
IMPORT int NtTerminateThread(HANDLE thread, DWORD code);
IMPORT int NtClose(HANDLE handle);
IMPORT void WxeThreadExit(DWORD code);
IMPORT HANDLE WxeCreateThread(void (*start)(void), SIZE_T stack, ThreadProc entry,
                              void *arg, DWORD flags, DWORD *tid);
IMPORT DWORD WxeWaitForSingleObject(HANDLE handle, DWORD milliseconds);
IMPORT int WxeGetExitCodeThread(HANDLE handle, DWORD *code);

static unsigned char *current_teb(void) {
    unsigned char *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return teb;
}

EXPORT DWORD GetLastError(void) {
    return *(volatile DWORD *)(current_teb() + 0x68);
}

EXPORT void SetLastError(DWORD error) {
    *(volatile DWORD *)(current_teb() + 0x68) = error;
}

#include "start.h"
IMPORT U64 WxeNextDetach(U64 *out);
void WxeFlsCleanup(void);

// The kernel names each library that was started for this thread once.
static void leave_libraries(void) {
    U64 next[2];
    while (WxeNextDetach(next)) ((Initializer)next[1])(next[0], THREAD_DETACH, 0);
}

// `calls` holds pairs of a library and its function.
__declspec(noreturn) void wxe_thread_start(ThreadProc entry, void *arg, const U64 *calls, U64 count) {
    for (U64 i = 0; i < count; i++)
        ((Initializer)calls[2 * i + 1])(calls[2 * i], THREAD_ATTACH, 0);
    DWORD code = entry(arg);
    WxeFlsCleanup();
    leave_libraries();
    WxeThreadExit(code);
    __builtin_trap();
}
extern void WxeThreadStart(void); // start.S

EXPORT HANDLE CreateThread(const void *security, SIZE_T stack, ThreadProc entry,
                           void *arg, DWORD flags, DWORD *tid) {
    if (security) {
        SetLastError(50); // ERROR_NOT_SUPPORTED, as on Win64 WXE
        return 0;
    }
    // CREATE_SUSPENDED and STACK_SIZE_PARAM_IS_A_RESERVATION.
    if (!entry || (flags & ~0x10004u)) {
        SetLastError(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    // WXE 0x027a takes these six arguments in X0-X5. The kernel starts
    // WxeThreadStart with X18=worker TEB, and with entry, arg and the
    // initializers of the libraries at SP.
    return WxeCreateThread(WxeThreadStart, stack, entry, arg, flags, tid);
}

EXPORT DWORD WaitForSingleObject(HANDLE handle, DWORD milliseconds) {
    // WXE 0x0274 accepts milliseconds including INFINITE, not NT intervals.
    if (IS_WXE_TIMER(handle)) return wait_timer((uintptr_t)handle, milliseconds);
    if (FIRST(handle)) handle = (HANDLE)OWNER(handle);
    return WxeWaitForSingleObject(handle, milliseconds);
}

EXPORT int GetExitCodeThread(HANDLE handle, DWORD *code) {
    if (!code) {
        SetLastError(87);
        return 0;
    }
    // WXE 0x027c resolves the thread handle and writes STILL_ACTIVE or
    // the saved exit code. The wait does not consume that value.
    extern int GetExitCodeProcess(SIZE_T, DWORD *);
    if (FIRST(handle)) return GetExitCodeProcess(OWNER(handle), code);
    return WxeGetExitCodeThread(handle, code);
}

int close_token(void *);
int close_job(SIZE_T);
int close_port(void *);
void cancel_watches(SIZE_T);
void end_pipe_requests(SIZE_T);
EXPORT int CloseHandle(HANDLE handle) {
    if (((SIZE_T)handle >> 24) == 0x5c00) return close_job((SIZE_T)handle);
    if (IS_WXE_TIMER(handle)) return close_timer((uintptr_t)handle);
    if (((SIZE_T)handle >> 24) == 0x5a00) return close_token(handle);
    if (((SIZE_T)handle >> 24) == 0x5300) return close_port(handle);
    if (FIRST(handle)) handle = (HANDLE)OWNER(handle);
    if ((SIZE_T)handle < 0x4e000000u) cancel_watches((SIZE_T)handle);
    else end_pipe_requests((SIZE_T)handle);
    if (NtClose(handle) == 0) return 1;
    SetLastError(6); // NtClose returns STATUS_INVALID_HANDLE on failure.
    return 0;
}

EXPORT __declspec(noreturn) void ExitThread(DWORD code) {
    WxeFlsCleanup();
    leave_libraries();
    NtTerminateThread(CURRENT_THREAD, code);
    __builtin_trap();
}

EXPORT __declspec(noreturn) void ExitProcess(DWORD code) {
    WxeFlsCleanup();
    NtTerminateProcess(CURRENT_PROCESS, code);
    __builtin_trap();
}

EXPORT HANDLE GetCurrentProcess(void) { return CURRENT_PROCESS; }
EXPORT HANDLE GetCurrentThread(void) { return CURRENT_THREAD; }
EXPORT DWORD GetCurrentProcessId(void) {
    return *(volatile DWORD *)(current_teb() + 0x40);
}
EXPORT DWORD GetCurrentThreadId(void) {
    return *(volatile DWORD *)(current_teb() + 0x48);
}

#include "seh.h"
IMPORT void RtlRaiseException(Record *);
IMPORT void *RtlAddVectoredExceptionHandler(U32, void *);
IMPORT void *RtlAddVectoredContinueHandler(U32, void *);
IMPORT U32 RtlRemoveVectoredExceptionHandler(void *);
IMPORT U32 RtlRemoveVectoredContinueHandler(void *);
IMPORT U64 WxeVirtualQuery(U64, void *, U64);
EXPORT U64 VirtualQuery(const void *p, void *out, U64 size) {
    return WxeVirtualQuery((U64)p, out, size);
}
EXPORT void *AddVectoredExceptionHandler(U32 first, void *fn) {
    return RtlAddVectoredExceptionHandler(first, fn);
}
EXPORT void *AddVectoredContinueHandler(U32 first, void *fn) {
    return RtlAddVectoredContinueHandler(first, fn);
}
EXPORT U32 RemoveVectoredExceptionHandler(void *p) { return RtlRemoveVectoredExceptionHandler(p); }
EXPORT U32 RemoveVectoredContinueHandler(void *p) { return RtlRemoveVectoredContinueHandler(p); }

EXPORT void RaiseException(U32 code, U32 flags, U32 count, const U64 *args) {
    Record r;
    r.code = code;
    r.flags = flags & 1;
    r.next = r.address = 0;
    r.count = !args ? 0 : count > 15 ? 15 : count;
    r.pad = 0;
    for (U32 i = 0; i < 15; i++) r.info[i] = i < r.count ? args[i] : 0;
    RtlRaiseException(&r);
    __asm__ volatile("nop");
}

// WXE's termination service supports the current thread only.
EXPORT int TerminateThread(HANDLE thread, DWORD code) {
    extern DWORD GetThreadId(HANDLE);
    if (thread == CURRENT_THREAD || GetThreadId(thread) == GetCurrentThreadId()) ExitThread(code);
    if (GetThreadId(thread)) SetLastError(120);
    return 0;
}

// anyOS does not page out committed memory. Verify the complete range
// before reporting success, including ranges spanning multiple mappings.
static int committed(const void *address, U64 size, int readable) {
    U64 at = (U64)address, end = at + size;
    if (!at || end <= at) { SetLastError(87); return 0; }
    while (at < end) {
        U64 info[6];
        if (VirtualQuery((void *)at, info, sizeof info) != sizeof info ||
            (U32)info[4] != 0x1000 || (info[4] >> 32) & 0x101 ||
            (readable && !((info[4] >> 32) & 0xee)) ||
            at < info[0] || at - info[0] >= info[3] || info[0] + info[3] <= at) {
            SetLastError(998);
            return 0;
        }
        at = info[0] + info[3];
    }
    return 1;
}

EXPORT int VirtualLock(void *address, U64 size) {
    return committed(address, size, 0);
}

EXPORT int FlushInstructionCache(HANDLE process, const void *address, U64 size) {
    extern DWORD GetProcessId(U64);
    if (process != CURRENT_PROCESS) {
        DWORD pid = process ? GetProcessId((U64)process) : 0;
        if (!pid) { SetLastError(6); return 0; }
        // The kernel synchronizes executable pages written by WriteProcessMemory.
        if (pid != GetCurrentProcessId()) return 1;
    }
    // NULL is a successful no-op, not a whole-cache maintenance operation.
    if (!address || !size) return 1;
    U64 at = (U64)address, end = at + size;
    if (end <= at || !committed(address, size, 1)) { SetLastError(998); return 0; }

    U64 ctr;
    __asm__ volatile("mrs %0, ctr_el0" : "=r"(ctr));
    U64 data = 4ULL << ((ctr >> 16) & 15), instruction = 4ULL << (ctr & 15);
    for (U64 p = at & ~(data - 1); p < end; p += data)
        __asm__ volatile("dc cvau, %0" :: "r"(p) : "memory");
    __asm__ volatile("dsb ish" ::: "memory");
    for (U64 p = at & ~(instruction - 1); p < end; p += instruction)
        __asm__ volatile("ic ivau, %0" :: "r"(p) : "memory");
    __asm__ volatile("dsb ish; isb" ::: "memory");
    return 1;
}

#include "../win32/muldiv.h"
