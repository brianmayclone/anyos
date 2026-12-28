// SPDX-License-Identifier: MIT
#include "child.h"
// Suspended threads and their registers on Windows ARM64. The kernel reads and
// writes the CONTEXT of the program itself, unlike on x86-64.
typedef unsigned int DWORD;
typedef void *HANDLE;
#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)

enum { SUSPEND = 0, READ_CONTEXT = 5, WRITE_CONTEXT = 6 };
IMPORT unsigned long long WxeSuspend(HANDLE thread, DWORD mode, void *context);

EXPORT DWORD SuspendThread(HANDLE thread) {
    if (FIRST(thread)) return (DWORD)WxeSuspend((HANDLE)OWNER(thread), 3, 0);
    return (DWORD)WxeSuspend(thread, SUSPEND, 0);
}

extern HANDLE OpenThread(DWORD, int, DWORD);
extern DWORD GetThreadId(HANDLE);
extern DWORD GetLastError(void);
extern void SetLastError(DWORD);
extern int CloseHandle(HANDLE);
static int context_op(HANDLE thread, DWORD mode, void *context) {
    if (!FIRST(thread)) return WxeSuspend(thread, mode, context) != 0;
    DWORD id = GetThreadId(thread);
    HANDLE native = id ? OpenThread(0x18, 0, id) : 0;
    if (!native) return 0;
    int ok = WxeSuspend(native, mode, context) != 0;
    DWORD error = GetLastError();
    CloseHandle(native);
    SetLastError(error);
    return ok;
}

EXPORT int GetThreadContext(HANDLE thread, void *context) {
    return context_op(thread, READ_CONTEXT, context);
}

EXPORT int SetThreadContext(HANDLE thread, const void *context) {
    return WxeSuspend(thread, WRITE_CONTEXT, (void *)context) != 0;
}
IMPORT DWORD WxeResumeThread(HANDLE);
EXPORT DWORD ResumeThread(HANDLE thread) {
    if (FIRST(thread)) return (DWORD)WxeSuspend((HANDLE)OWNER(thread), 4, 0);
    return WxeResumeThread(thread);
}
