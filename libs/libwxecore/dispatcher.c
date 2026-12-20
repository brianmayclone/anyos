// SPDX-License-Identifier: MIT
// Win64 user-space dispatcher. Delegate ordinary kernel handles to the
// native anyOS paths, including the private readiness event for each port.
#include "win32/dispatcher.h"
#define EXPORT __declspec(dllexport)

void cancel_watches(DispatchHandle handle);
int close_transaction(DispatchHandle handle);
EXPORT int WxeDispatchClose(DispatchHandle h) {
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

EXPORT u32 WaitForSingleObject(DispatchHandle h, u32 ms) {
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_CHILD)
        return wait_child(h, ms);
    if ((h & ~DISPATCH_ID_MASK) == DISPATCH_TIMER)
        return wait_timer(h, ms);
    // The kernel distinguishes invalid handles from denied access.
    return dispatch_wait(h, ms);
}

EXPORT u32 SleepEx(u32 ms, int alertable) {
    // WXE has no APC producers yet. Use the same scheduler path as Sleep
    // and repeat an infinite interval instead of reporting finite expiry.
    (void)alertable;
    do {
        Sleep(ms);
    } while (ms == UINT32_MAX);
    return 0;
}

EXPORT u32 WaitForSingleObjectEx(DispatchHandle h, u32 ms, int alertable) {
    // With no APC producers the queue is empty, just as on PE32.
    // Alertable callers must still observe signalled objects and timeouts.
    (void)alertable;
    return WaitForSingleObject(h, ms);
}

// Wait-any consumes just the first signaled object, in array order.
// Native wait-all resolves every handle before consuming any signal.
DISPATCH_IMPORT u32 WxeWaitAll(u32 count, const DispatchHandle *handles, u32 ms);
EXPORT u32 WaitForMultipleObjectsEx(u32 count, const DispatchHandle *handles,
                                    int all, u32 ms, int alertable) {
    if (!count || count > 64 || !handles) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (all && count > 1)
        return WxeWaitAll(count, handles, ms);
    if (count == 1)
        return WaitForSingleObjectEx(handles[0], ms, alertable);
    u32 start = GetTickCount();
    for (;;) {
        for (u32 i = 0; i < count; ++i) {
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
