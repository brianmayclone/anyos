// SPDX-License-Identifier: MIT
// What a window tells the session about itself. Shared by PE32 and PE32+.
#include "dispatcher.h"
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
u32
#ifdef _M_IX86
__stdcall
#endif
GetWindowThreadProcessId(uintptr_t, u32 *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// Session end is not vetoed by applications on anyOS. Keep the reason for
// the documented create, query and destroy sequence.
int WIN(ShutdownBlockReasonCreate, 8) ShutdownBlockReasonCreate(uintptr_t h, const u16 *reason) {
    if (!reason) return fail(87);
    return GetWindowThreadProcessId(h, NULL) == GetCurrentThreadId() ? 1 : fail(5);
}
int WIN(ShutdownBlockReasonDestroy, 4) ShutdownBlockReasonDestroy(uintptr_t h) {
    return GetWindowThreadProcessId(h, NULL) == GetCurrentThreadId() ? 1 : fail(5);
}

// anyOS never replaces the window of a busy program by a picture of it.
void WIN(DisableProcessWindowsGhosting, 0) DisableProcessWindowsGhosting(void) {}
