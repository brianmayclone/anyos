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

API H GetModuleHandleW(const uint16_t *);
API U GetModuleFileNameW(H, uint16_t *, U);
API H GetProcessHeap(void);
API int Module32FirstW(H, void *);
API int Module32NextW(H, void *);
API int Module32First(H, void *);
API int Heap32ListFirst(H, void *);
API int Heap32ListNext(H, void *);
typedef struct { U size, id, pid, usage, users; H base; U bytes; H module; } Fields;
typedef struct { Fields f; uint16_t name[256], path[260]; } Module;
typedef struct { Fields f; char name[256], path[260]; } ModuleA;
typedef struct { size_t size; U pid; H heap; U flags; } Heap;

// Everything at once, as OpenSSL asks for it at the start of a program
static void modules(U pid) {
    static Module m;
    static ModuleA a;
    static uint16_t path[260];
    H all = CreateToolhelp32Snapshot(15, 0), system = GetModuleHandleW(L"kernel32.dll");
    U count = 0, seen = 0;
    if (all == UINTPTR_MAX) ExitProcess(30);
    m.f.size = sizeof m - 1;
    if (Module32FirstW(all, &m) || GetLastError() != 24) ExitProcess(31);
    m.f.size = sizeof m;
    if (!Module32FirstW(all, &m) || m.f.base != GetModuleHandleW(NULL) || !GetModuleFileNameW(0, path, 260))
        ExitProcess(32);
    for (U i = 0; path[i] || m.path[i]; ++i)
        if (path[i] != m.path[i]) ExitProcess(33);
    a.f.size = sizeof a;
    if (!Module32First(all, &a) || a.f.base != m.f.base || a.name[0] != (char)m.name[0] || a.path[1] != (char)m.path[1])
        ExitProcess(34);
    do {
        if (m.f.pid != pid || !m.f.bytes || !m.name[0] || m.f.module != m.f.base) ExitProcess(35);
        seen += m.f.base == system;
        ++count;
    } while (Module32NextW(all, &m));
    if (GetLastError() != 18 || count < 2 || seen != 1) ExitProcess(36);
    Heap h = {.size = sizeof h};
    if (!Heap32ListFirst(all, &h) || h.pid != pid || h.heap != GetProcessHeap() || h.flags != 1 ||
        Heap32ListNext(all, &h) || GetLastError() != 18) ExitProcess(37);
    static Process p = {.size = sizeof p};
    static Thread t = {.size = sizeof t};
    if (!Process32FirstW(all, &p) || !Thread32First(all, &t) || !CloseHandle(all)) ExitProcess(38);
    H few = CreateToolhelp32Snapshot(2, 0);
    if (few == UINTPTR_MAX || Module32FirstW(few, &m) || GetLastError() != 18 || Heap32ListFirst(few, &h) ||
        GetLastError() != 18 || !CloseHandle(few)) ExitProcess(39);
}

static U worker(void *arg) {
    return WaitForSingleObject((H)arg, 5000);
}
void mainCRTStartup(void) {
    H event = CreateEventW(NULL, 1, 0, NULL);
    U tid = 0, self = GetCurrentThreadId(), pid = GetCurrentProcessId();
    H thread = CreateThread(NULL, 0, worker, (void *)event, 0, &tid);
    if (!thread || !event || !tid || tid == self) ExitProcess(1);
    if (CreateToolhelp32Snapshot(0x80000002, 0) != UINTPTR_MAX || GetLastError() != 50 ||
        CreateToolhelp32Snapshot(8, 0x7ffffffc) != UINTPTR_MAX || GetLastError() != 87)
        ExitProcess(2);
    modules(pid);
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
