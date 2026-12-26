// SPDX-License-Identifier: MIT
// CreateProcess with a priority class, and which class a child gets without
// one. The program starts itself and tells its class as the exit code.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API int CloseHandle(H);
API U GetPriorityClass(H);
API U GetLastError(void);

enum { NORMAL = 0x20, IDLE = 0x40, BELOW = 0x4000, ABOVE = 0x8000 };
static W self[300];
static U live, ended;

// `line` tells the child what to do. Returns its exit code, or ~0.
static U start(U flags, const W *line) {
    static U startup[26];
    W copy[8];
    struct { H process, thread; U pid, tid; } child;
    U code = ~0u, i = 0;
    do copy[i] = line[i]; while (line[i++]);
    startup[0] = sizeof(H) == 8 ? 104 : 68;
    if (!CreateProcessW(self, copy, 0, 0, 0, flags, 0, 0, startup, &child)) return ~0u;
    live = GetPriorityClass(child.process);
    WaitForSingleObject(child.process, ~0u);
    GetExitCodeProcess(child.process, &code);
    ended = GetPriorityClass(child.process);
    CloseHandle(child.thread);
    CloseHandle(child.process);
    return code;
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    GetModuleFileNameW(0, self, 300);
    U end = 0;
    while (line[end]) ++end;
    // The order is a single last letter, whatever stands before it.
    if (end > 1 && line[end - 2] == ' ') {
        // c: its own class. i: that of a child without a request. n: of one that asks for NORMAL.
        if (line[end - 1] == 'c') ExitProcess(GetPriorityClass((H)-1));
        ExitProcess(start(line[end - 1] == 'n' ? NORMAL : 0, L"x c"));
    }
    static const U classes[] = {0, NORMAL, IDLE, BELOW, ABOVE};
    static const U inherited[] = {NORMAL, NORMAL, IDLE, BELOW, NORMAL};
    for (U i = 0; i < 5; ++i) {
        U want = classes[i] ? classes[i] : NORMAL;
        if (start(classes[i], L"x c") != want) ExitProcess(10 + i);
        if (live != want || ended != want) ExitProcess(20 + i);
        if (start(classes[i], L"x i") != inherited[i]) ExitProcess(30 + i);
        if (start(classes[i], L"x n") != NORMAL) ExitProcess(40 + i);
    }
    if (start(IDLE | BELOW, L"x c") != ~0u || GetLastError() != 87) ExitProcess(50);
    ExitProcess(0);
}
