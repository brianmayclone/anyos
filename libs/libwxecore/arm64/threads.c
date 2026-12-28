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

EXPORT int GetThreadContext(HANDLE thread, void *context) {
    return WxeSuspend(thread, READ_CONTEXT, context) != 0;
}

EXPORT int SetThreadContext(HANDLE thread, const void *context) {
    return WxeSuspend(thread, WRITE_CONTEXT, (void *)context) != 0;
}
IMPORT DWORD WxeResumeThread(HANDLE);
EXPORT DWORD ResumeThread(HANDLE thread) {
    if (FIRST(thread)) return (DWORD)WxeSuspend((HANDLE)OWNER(thread), 4, 0);
    return WxeResumeThread(thread);
}
