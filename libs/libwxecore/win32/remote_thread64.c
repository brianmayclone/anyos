// SPDX-License-Identifier: MIT
// CreateRemoteThread. Only the own process gets a thread. Others refuse it, and
// callers such as Git then end the other process instead.
#include "dispatcher.h"
DISPATCH_IMPORT uintptr_t CreateThread(void *, size_t, void *, void *, u32, u32 *);
DISPATCH_IMPORT u32 GetProcessId(uintptr_t);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
DISPATCH_IMPORT void SetLastError(u32);
__declspec(dllexport) uintptr_t CreateRemoteThread(uintptr_t process, void *security, size_t stack, void *start, void *argument,
                                                   u32 flags, u32 *id) {
    const u32 pid = GetProcessId(process);
    if (!pid) return 0;
    if (pid == GetCurrentProcessId()) return CreateThread(security, stack, start, argument, flags, id);
    SetLastError(5); // ERROR_ACCESS_DENIED
    return 0;
}
