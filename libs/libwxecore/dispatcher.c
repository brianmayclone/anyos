// SPDX-License-Identifier: MIT
// Win64 user-space dispatcher. Delegate ordinary kernel handles to the
// native anyOS paths, including the private readiness event for each port.
#include "win32/dispatcher.h"
#define EXPORT __declspec(dllexport)

EXPORT int WxeDispatchClose(DispatchHandle h) {
    switch (h & ~DISPATCH_ID_MASK) {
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
    u32 result = dispatch_wait(h, ms);
    if (result == UINT32_MAX)
        SetLastError(6);
    return result;
}

EXPORT u32 WaitForSingleObjectEx(DispatchHandle h, u32 ms, int alertable) {
    if (alertable) {
        SetLastError(50); // No APC delivery yet.
        return UINT32_MAX;
    }
    return WaitForSingleObject(h, ms);
}

// Wait-any consumes just the first signaled object, in array order.
// Atomic wait-all across different object types needs kernel support.
EXPORT u32 WaitForMultipleObjectsEx(u32 count, const DispatchHandle *handles,
                                    int all, u32 ms, int alertable) {
    if (!count || count > 64 || !handles) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (alertable || (all && count > 1)) {
        SetLastError(50);
        return UINT32_MAX;
    }
    if (count == 1)
        return WaitForSingleObject(handles[0], ms);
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
