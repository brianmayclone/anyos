// SPDX-License-Identifier: MIT
// Win64 user-space dispatcher. Delegate ordinary kernel handles to the
// native anyOS paths, including the private readiness event for each port.
#include "win32/dispatcher.h"
#define EXPORT __declspec(dllexport)

EXPORT int WxeDispatchClose(DispatchHandle h) {
    switch (h & ~DISPATCH_ID_MASK) {
    case DISPATCH_TIMER:
        return close_timer(h);
    case DISPATCH_PORT:
        return close_port(h);
    default:
        return dispatch_close(h);
    }
}

EXPORT u32 WaitForSingleObject(DispatchHandle h, u32 ms) {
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
