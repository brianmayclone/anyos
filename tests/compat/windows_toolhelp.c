// SPDX-License-Identifier: MIT
// Win64 Tool Help snapshots must retain metadata independently of thread lifetime.
#include <stdint.h>
#include <stddef.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { U size, usage, tid, owner; int32_t priority, delta; U flags; } Thread;
typedef struct {
    U size, usage, pid;
    H heap;
    U module, threads, parent, priority, flags;
    uint16_t name[260];
} Process;
_Static_assert(sizeof(Process) == 568 && sizeof(Thread) == 28, "Tool Help ABI");
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetCurrentProcessId(void);
API U GetCurrentThreadId(void);
API U GetLastError(void);
API H CreateEventW(void *, int, int, const uint16_t *);
API int SetEvent(H);
API H CreateThread(void *, size_t, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int CloseHandle(H);
API H CreateToolhelp32Snapshot(U, U);
API int Thread32First(H, Thread *);
API int Thread32Next(H, Thread *);
API int Process32FirstW(H, Process *);
API int Process32NextW(H, Process *);
API int EnumProcesses(U *, U, U *);

static U worker(void *arg) {
    return WaitForSingleObject((H)arg, 5000);
}
void mainCRTStartup(void) {
    H event = CreateEventW(NULL, 1, 0, NULL);
    U tid = 0, self = GetCurrentThreadId(), pid = GetCurrentProcessId();
    H thread = CreateThread(NULL, 0, worker, (void *)event, 0, &tid);
    if (!thread || !event || !tid || tid == self) ExitProcess(1);
    if (CreateToolhelp32Snapshot(8, 0) != UINTPTR_MAX || GetLastError() != 50)
        ExitProcess(2);
    H both = CreateToolhelp32Snapshot(6, 0);
    if (both == UINTPTR_MAX || !SetEvent(event) || WaitForSingleObject(thread, 3000) ||
        !CloseHandle(event) || !CloseHandle(thread)) ExitProcess(3);
    Thread t = {.size = sizeof(t) - 1};
    if (Thread32First(both, &t) || GetLastError() != 24) ExitProcess(4);
    t.size = sizeof(t);
    if (!Thread32First(both, &t)) ExitProcess(5);
    U first = t.tid, mask = 0;
    static Process p = {.size = sizeof(p)};
    static U ids[512];
    U used = 0, found = 0;
    if (!EnumProcesses(ids, sizeof ids, &used) || !used || used % 4) ExitProcess(20);
    for (U i = 0; i < used / 4; ++i) found += ids[i] == pid;
    if (found != 1 || !EnumProcesses(ids, 7, &used) || used != 4 || EnumProcesses(ids, 4, NULL) ||
        GetLastError() != 87) ExitProcess(21);
    if (!Process32FirstW(both, &p)) ExitProcess(6);
    do {
        if (p.pid == pid && p.threads == 2 && p.name[0]) mask |= 1;
    } while (Process32NextW(both, &p));
    do {
        if (t.size != sizeof(t) || !t.tid || !t.owner || !t.priority) ExitProcess(7);
        if (t.owner == pid && t.tid == tid) mask |= 2;
        if (t.owner == pid && t.tid == self) mask |= 4;
    } while (Thread32Next(both, &t));
    if (mask != 7 || GetLastError() != 18) ExitProcess(8);
    if (!Thread32First(both, &t) || t.tid != first || !CloseHandle(both) ||
        Thread32Next(both, &t) || GetLastError() != 6) ExitProcess(9);
    H current = CreateToolhelp32Snapshot(4, 0);
    if (current == UINTPTR_MAX || !Thread32First(current, &t)) ExitProcess(10);
    do {
        if (t.tid == tid) ExitProcess(11);
    } while (Thread32Next(current, &t));
    if (!CloseHandle(current)) ExitProcess(12);
    ExitProcess(0);
}
