// SPDX-License-Identifier: MIT
// Requests to stay awake. The kernel holds them and the session obeys them.
#include "dispatcher.h"
#ifdef _M_IX86
static uintptr_t WxePower(uintptr_t op, uintptr_t a, uintptr_t b) { return wxe_call(0x321, op, a, b, 0); }
#else
DISPATCH_IMPORT uintptr_t WxePower(uintptr_t, uintptr_t, uintptr_t);
#endif
typedef struct {
    u32 version, flags;
    const void *reason[3];
} Reason;
enum { CREATE, SET, CLEAR, THREAD, SIMPLE = 1, DETAILED = 2 };

uintptr_t WIN(PowerCreateRequest, 4) PowerCreateRequest(const Reason *reason) {
    if (!reason || reason->version || (reason->flags != SIMPLE && reason->flags != DETAILED)) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    uintptr_t request = WxePower(CREATE, 0, 0);
    return request ? request : UINTPTR_MAX;
}
int WIN(PowerSetRequest, 8) PowerSetRequest(uintptr_t request, int kind) { return (int)WxePower(SET, request, (u32)kind); }
int WIN(PowerClearRequest, 8) PowerClearRequest(uintptr_t request, int kind) { return (int)WxePower(CLEAR, request, (u32)kind); }
u32 WIN(SetThreadExecutionState, 4) SetThreadExecutionState(u32 flags) { return (u32)WxePower(THREAD, flags, 0); }
