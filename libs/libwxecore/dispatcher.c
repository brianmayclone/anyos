// SPDX-License-Identifier: MIT
// Win64 user-space dispatcher. Delegate ordinary kernel handles to the
// native anyOS paths, including the private readiness event for each port.
#include "win32/console.h"
#include "win32/dispatcher.h"
#define EXPORT __declspec(dllexport)

void cancel_watches(DispatchHandle handle);
int close_transaction(DispatchHandle handle);

// ProcessStrictHandleCheckPolicy: closing or waiting for a handle that does
// not exist raises an exception instead of returning an error. The pseudo
// handles of the process and thread are exempt.
u32 wxe_strict_handles;
__declspec(dllexport) void RaiseException(u32, u32, u32, const uintptr_t *);
DISPATCH_IMPORT u32 GetLastError(void);
void wxe_check_handle(DispatchHandle h) {
    enum { INVALID = 6 };
    if (__atomic_load_n(&wxe_strict_handles, __ATOMIC_RELAXED) && GetLastError() == INVALID && h < (DispatchHandle)-16)
        RaiseException(0xc0000008, 0, 0, NULL); // STATUS_INVALID_HANDLE
}

static int close_any(DispatchHandle h) {
    cancel_watches(h);
    switch (h & ~DISPATCH_ID_MASK) {
    case 0x6000000000ull: return close_transaction(h);
    case DISPATCH_KEYED: return close_keyed_event(h);
    case DISPATCH_AFD: return close_afd(h);
    case DISPATCH_JOB:
        return close_job(h);
    case DISPATCH_CHILD:
        return close_child(h);
    case DISPATCH_TOKEN:
        return close_token(h);
    case DISPATCH_TIMER:
        return close_timer(h);
    case DISPATCH_PORT:
        return close_port(h);
    default:
        return dispatch_close(h);
    }
}
void wxe_end_reads(uintptr_t file);
EXPORT int WxeDispatchClose(DispatchHandle h) {
    if (h >> 24 == 0x52) wxe_end_reads(h);
    int closed = close_any(h);
    if (!closed) wxe_check_handle(h);
    return closed;
}

EXPORT u32 WaitForSingleObject(DispatchHandle h, u32 ms) {
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_CHILD)
        return wait_child(h, ms);
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_TIMER)
        return wait_timer(h, ms);
    if (wxe_console_input(h))
        return wxe_wait_console(ms);
    // The kernel distinguishes invalid handles from denied access.
    u32 status = dispatch_wait(h, ms);
    if (status == UINT32_MAX) wxe_check_handle(h);
    return status;
}

int wxe_run_apcs(void); // win32/apc.h
u32 wxe_alertable_sleep(u32 ms);
EXPORT u32 SleepEx(u32 ms, int alertable) {
    if (alertable && ms) return wxe_alertable_sleep(ms);
    if (alertable && wxe_run_apcs()) return 0xc0; // WAIT_IO_COMPLETION
    do {
        Sleep(ms);
    } while (ms == UINT32_MAX);
    return 0;
}

EXPORT u32 WaitForSingleObjectEx(DispatchHandle h, u32 ms, int alertable) {
    // The object wakes the wait at once, a routine within one slice.
    enum { SLICE = 10 };
    if (!alertable) return WaitForSingleObject(h, ms);
    u32 start = GetTickCount();
    for (;;) {
        if (wxe_run_apcs()) return 0xc0;
        u32 spent = GetTickCount() - start, left = ms == UINT32_MAX ? ms : spent < ms ? ms - spent : 0;
        u32 status = WaitForSingleObject(h, left < SLICE ? left : SLICE);
        if (status != 258 || left <= SLICE) return status;
    }
}

// Wait-any consumes just the first signaled object, in array order.
// Native wait-all resolves every handle before consuming any signal.
DISPATCH_IMPORT u32 WxeWaitAll(u32 count, const DispatchHandle *handles, u32 ms);
DISPATCH_IMPORT u32 WxeWaitAny(u32 count, const DispatchHandle *handles, u32 ms);
EXPORT u32 WaitForMultipleObjectsEx(u32 count, const DispatchHandle *handles,
                                    int all, u32 ms, int alertable) {
    if (!count || count > 64 || !handles) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (all && count > 1 && !alertable)
        return WxeWaitAll(count, handles, ms);
    if (count == 1)
        return WaitForSingleObjectEx(handles[0], ms, alertable);
    u32 start = GetTickCount();
    // Timers, consoles and some processes are no objects of the kernel.
    int native = !all;
    for (u32 i = 0; i < count; ++i) native &= handles[i] >> 24 == 0x52;
    while (native) {
        enum { SLICE = 10 };
        if (alertable && wxe_run_apcs()) return 0xc0;
        u32 spent = GetTickCount() - start, left = ms == UINT32_MAX ? ms : spent < ms ? ms - spent : 0;
        u32 slice = alertable && left > SLICE ? SLICE : left;
        u32 status = WxeWaitAny(count, handles, slice);
        if (status == UINT32_MAX) wxe_check_handle(handles[0]);
        if (status != 258 || slice == left) return status;
    }
    for (;;) {
        if (alertable && wxe_run_apcs()) return 0xc0;
        if (all) {
            u32 status = WxeWaitAll(count, handles, 0);
            if (status != 258) return status;
        }
        for (u32 i = 0; !all && i < count; ++i) {
            u32 status = WaitForSingleObject(handles[i], 0);
            if (status == 0 || status == 0x80)
                return status + i;
            if (status != 258)
                return status;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
EXPORT u32 WaitForMultipleObjects(u32 count, const DispatchHandle *handles, int all, u32 ms) {
    return WaitForMultipleObjectsEx(count, handles, all, ms, 0);
}
