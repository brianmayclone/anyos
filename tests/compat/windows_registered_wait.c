// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t Handle;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(unsigned);
IMPORT unsigned GetLastError(void);
IMPORT int CloseHandle(Handle);
IMPORT Handle CreateEventW(void *, int, int, void *);
IMPORT int SetEvent(Handle);
IMPORT unsigned WaitForSingleObject(Handle, unsigned);
IMPORT int RegisterWaitForSingleObject(Handle *, Handle, void (*)(void *, unsigned char), void *, unsigned, unsigned);
IMPORT int UnregisterWaitEx(Handle, Handle);
IMPORT int UnregisterWait(Handle);
static Handle notice, gate;
static unsigned signals, timeouts;
static void notify(void *context, unsigned char timeout) {
    if (context != &notice)
        ExitProcess(10);
    if (timeout)
        ++timeouts;
    else
        ++signals;
    SetEvent(notice);
    if (gate && WaitForSingleObject(gate, 3000))
        ExitProcess(11);
}
void mainCRTStartup(void) {
    Handle h, old, target = CreateEventW(0, 0, 0, 0), done = CreateEventW(0, 0, 0, 0);
    notice = CreateEventW(0, 0, 0, 0);
    if (!target || !done || !notice)
        ExitProcess(12);
    if (!RegisterWaitForSingleObject(&old, target, notify, &notice, 20, 8))
        ExitProcess(13);
    if (WaitForSingleObject(notice, 3000) || WaitForSingleObject(notice, 80) != 258 ||
        !UnregisterWaitEx(old, UINTPTR_MAX) || timeouts != 1 || signals)
        ExitProcess(14);
    if (!RegisterWaitForSingleObject(&h, target, notify, &notice, UINT32_MAX, 0) ||
        h == old || UnregisterWait(old) || GetLastError() != 6)
        ExitProcess(15);
    for (unsigned i = 0; i < 2; ++i)
        if (!SetEvent(target) || WaitForSingleObject(notice, 3000))
            ExitProcess(16);
    if (!UnregisterWaitEx(h, UINTPTR_MAX) || signals != 2 || timeouts != 1)
        ExitProcess(17);
    gate = CreateEventW(0, 0, 0, 0);
    if (!gate || !RegisterWaitForSingleObject(&h, target, notify, &notice, UINT32_MAX, 8) ||
        !SetEvent(target) || WaitForSingleObject(notice, 3000))
        ExitProcess(18);
    if (UnregisterWaitEx(h, done) || GetLastError() != 997 || WaitForSingleObject(done, 20) != 258 ||
        !SetEvent(gate) || WaitForSingleObject(done, 3000) || signals != 3)
        ExitProcess(19);
    if (!RegisterWaitForSingleObject(&h, target, notify, &notice, UINT32_MAX, 4) ||
        !UnregisterWait(h) || !SetEvent(target) || WaitForSingleObject(notice, 80) != 258)
        ExitProcess(20);
    CloseHandle(gate);
    CloseHandle(done);
    CloseHandle(target);
    CloseHandle(notice);
    ExitProcess(0);
}
