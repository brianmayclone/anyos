// SPDX-License-Identifier: MIT
// ntdll: settings of a process and of a thread, for both kinds of programs.
#include "dispatcher.h"
int __stdcall SetThreadToken(const uintptr_t *, uintptr_t);
#ifdef _M_IX86
u32 __stdcall GetLastError(void);
u32 __stdcall GetThreadId(uintptr_t);
#else
DISPATCH_IMPORT u32 GetLastError(void);
u32 GetThreadId(uintptr_t);
#endif

enum {
    NT_BAD_CLASS = 0xc0000003u,
    NT_SIZE_MISMATCH = 0xc0000004u,
    NT_FAULT = 0xc0000005u,
    NT_BAD_HANDLE = 0xc0000008u,
    NT_BAD_ARG = 0xc000000du,
    NT_DENIED = 0xc0000022u,
    NT_NO_TOKEN = 0xc000007cu,
};
static const uintptr_t OWN_THREAD = (uintptr_t)-2;

static u32 token_status(void) {
    switch (GetLastError()) {
    case 5: return NT_DENIED;
    case 6: return NT_BAD_HANDLE;
    case 1008: return NT_NO_TOKEN;
    default: return NT_BAD_ARG;
    }
}

// Unknown classes fail like on a Windows version without them.
u32 WIN(NtSetInformationProcess, 16) NtSetInformationProcess(uintptr_t process, u32 class, const void *info, u32 length) {
    (void)process, (void)class;
    return length && !info ? NT_FAULT : NT_BAD_CLASS;
}
u32 WIN(NtSetInformationThread, 16) NtSetInformationThread(uintptr_t thread, u32 class, const void *info, u32 length) {
    enum { THREAD_IMPERSONATION_TOKEN = 5, THREAD_HIDE_FROM_DEBUGGER = 17 };
    if (class == THREAD_HIDE_FROM_DEBUGGER) { // There is no debugger to hide from.
        if (length) return NT_SIZE_MISMATCH;
        return thread == OWN_THREAD || GetThreadId(thread) ? 0 : NT_BAD_HANDLE;
    }
    if (class != THREAD_IMPERSONATION_TOKEN) return length && !info ? NT_FAULT : NT_BAD_CLASS;
    if (length != sizeof(uintptr_t)) return NT_SIZE_MISMATCH;
    if (!info) return NT_FAULT;
    return SetThreadToken(thread == OWN_THREAD ? NULL : &thread, *(const uintptr_t *)info) ? 0 : token_status();
}
