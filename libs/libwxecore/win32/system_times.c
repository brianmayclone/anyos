// SPDX-License-Identifier: MIT
// The load of the computer and the pending requests of a thread. Shared by
// PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
u32 __stdcall GetThreadId(uintptr_t);
extern u32 wxe_call(u32, u32, u32, u32, u32);
#define WxeSystemTimes(out) wxe_call(0x31b, (uintptr_t)(out), 0, 0, 0)
#else
u32 GetThreadId(uintptr_t);
DISPATCH_IMPORT int WxeSystemTimes(uint64_t out[2]);
#endif

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// Kernel time includes idle time. Time in the kernel is not accounted
// separately and counts as user time.
int WIN(GetSystemTimes, 12) GetSystemTimes(uint64_t *idle, uint64_t *kernel, uint64_t *user) {
    uint64_t times[2];
    if (!WxeSystemTimes(times)) return fail(31); // ERROR_GEN_FAILURE
    if (idle) *idle = times[0];
    if (kernel) *kernel = times[0];
    if (user) *user = times[1] - times[0];
    return 1;
}

// Requests belong to their file. The end of the issuing thread cancels none.
int WIN(GetThreadIOPendingFlag, 8) GetThreadIOPendingFlag(uintptr_t thread, int *pending) {
    if (!pending) return fail(87);
    if (!GetThreadId(thread)) return 0;
    *pending = 0;
    return 1;
}
int WIN(CancelSynchronousIo, 4) CancelSynchronousIo(uintptr_t thread) {
    return GetThreadId(thread) ? fail(1168) : 0; // ERROR_NOT_FOUND
}
