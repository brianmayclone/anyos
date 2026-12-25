// SPDX-License-Identifier: MIT
// The server of a named pipe acts with the identity of its client.
#include "dispatcher.h"
#include "pipe_identity.h"

#ifdef _M_IX86
#define WxeNamedPipe(op, h, arg, attrs) wxe_call(0x30d, op, h, arg, U(attrs))
#else
DISPATCH_IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
#endif

enum { CALLER = 18, NOT_ALLOWED = 1346 }; // ERROR_BAD_IMPERSONATION_LEVEL

int WIN(ImpersonateNamedPipeClient, 4) ImpersonateNamedPipeClient(uintptr_t pipe) {
    struct {
        u32 principal, level;
        uint64_t limits;
    } caller;
    if (!WxeNamedPipe(CALLER, pipe, (uintptr_t)&caller, 0)) return 0;
    if (!caller.level) { // An anonymous client does not say who it is.
        SetLastError(NOT_ALLOWED);
        return 0;
    }
#ifdef _M_IX86
    // Threads of 32-bit programs cannot lower their rights.
    if (caller.limits != 0x4000ull << 32) {
        SetLastError(5);
        return 0;
    }
#endif
    return wxe_impersonate_caller(caller.principal, caller.limits, caller.level);
}
