// SPDX-License-Identifier: MIT
// The process handle of CreateProcess is a kernel handle. Another process can
// take it over, and it works without the handle of the first thread.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define I __declspec(dllimport)
I int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
I U GetModuleFileNameW(H, W *, U);
I const W *GetCommandLineW(void);
I U WaitForSingleObject(H, U);
I U WaitForInputIdle(H, U);
I int CloseHandle(H);
I H CreateEventW(void *, int, int, const W *);
I int SetEvent(H);
I U GetLastError(void);
I int GetExitCodeProcess(H, U *);
I int TerminateProcess(H, U);
I U GetProcessId(H);
I U GetProcessIdOfThread(H);
I U GetCurrentProcessId(void);
I U GetPriorityClass(H);
I int SetPriorityClass(H, U);
I int DuplicateHandle(H, H, H, H *, U, int, U);
I H CreateFileMappingW(H, void *, U, U, U, const W *);
I volatile uint64_t *MapViewOfFile(H, U, U, U, uintptr_t);
I H CreateJobObjectW(void *, const W *);
I int AssignProcessToJobObject(H, H);
I int TerminateJobObject(H, U);
I int NtQueryObject(H, U, void *, U, U *);
I __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

typedef struct { H process, thread; U pid, tid; } Child;
static const H self = UINTPTR_MAX;
static const W share[] = L"Local\\WXEProcessHandle", ready[] = L"Local\\WXEProcessReady", stop[] = L"Local\\WXEProcessStop";
static int start(U mode, Child *out) {
    W path[260], line[4] = {'x', ' ', (W)('0' + mode), 0};
    U startup[26] = {104};
    return GetModuleFileNameW(0, path, 260) && CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, out);
}
static U handles(H h) {
    U info[14] = {0};
    return NtQueryObject(h, 0, info, sizeof info, 0) ? 0 : info[2];
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    U mode = 0, code = 0;
    while (*line) ++line;
    if (line[-2] == ' ' && line[-1] >= '1' && line[-1] <= '4') mode = line[-1] - '0';
    H event = CreateEventW(0, 1, 0, ready), quit = CreateEventW(0, 1, 0, stop);
    H map = CreateFileMappingW(self, 0, 4, 0, 4096, share);
    volatile uint64_t *box = MapViewOfFile(map, 6, 0, 0, 0);
    CHECK(1, event && quit && box);
    Child child;
    if (mode == 1) { // offers the process it starts
        CHECK(2, start(2, &child));
        box[0] = child.process;
        box[1] = child.thread;
        box[2] = child.pid;
        SetEvent(event);
        WaitForSingleObject(quit, 20000);
        // The other process has closed this handle.
        ExitProcess(GetProcessId(child.process) ? 3 : 41);
    }
    if (mode == 2) { // waits to be stopped
        WaitForSingleObject(quit, 20000);
        ExitProcess(42);
    }
    if (mode == 3) ExitProcess(43);
    if (mode == 4) for (;;) WaitForSingleObject(self, 1000);

    CHECK(10, start(1, &child) && !WaitForSingleObject(event, 10000));
    H taken = 0;
    CHECK(11, DuplicateHandle(child.process, box[0], self, &taken, 0, 0, 3) && taken);
    CHECK(12, GetProcessId(taken) == box[2] && WaitForSingleObject(taken, 0) == 258);
    CHECK(13, GetExitCodeProcess(taken, &code) && code == 259);
    SetEvent(quit);
    CHECK(14, !WaitForSingleObject(taken, 10000) && GetExitCodeProcess(taken, &code) && code == 42);
    CHECK(15, !WaitForSingleObject(child.process, 10000) && GetExitCodeProcess(child.process, &code) && code == 41);
    CHECK(16, CloseHandle(taken) && CloseHandle(child.thread) && CloseHandle(child.process) && !CloseHandle(child.process));

    // Without the first thread the process handle keeps working.
    CHECK(20, start(4, &child) && GetProcessIdOfThread(child.thread) == child.pid && CloseHandle(child.thread));
    CHECK(21, GetProcessId(child.process) == child.pid && !GetProcessId(child.thread));
    CHECK(22, !WaitForInputIdle(child.process, 100)); // no windows, nothing to wait for
    CHECK(35, GetPriorityClass(child.process) == 0x20);
    CHECK(23, SetPriorityClass(child.process, 0x4000) && GetPriorityClass(child.process) == 0x4000);
    H job = CreateJobObjectW(0, 0);
    CHECK(24, job && AssignProcessToJobObject(job, child.process));
    CHECK(25, !AssignProcessToJobObject(job, child.process) && GetLastError() == 5);
    CHECK(26, TerminateJobObject(job, 77) && !WaitForSingleObject(child.process, 10000));
    CHECK(36, GetPriorityClass(child.process) == 0x4000);
    CHECK(27, GetExitCodeProcess(child.process, &code) && code == 77 && CloseHandle(child.process) && CloseHandle(job));
    CHECK(28, start(4, &child) && TerminateProcess(child.process, 78) && !WaitForSingleObject(child.thread, 10000));
    CHECK(29, GetExitCodeProcess(child.process, &code) && code == 78 && !TerminateProcess(child.process, 1) && GetLastError() == 5);
    CHECK(30, WaitForInputIdle(child.process, 0) == ~0u && CloseHandle(child.process) && CloseHandle(child.thread));

    // More processes than there are records of first threads.
    static H many[70];
    for (U i = 0; i < 70; ++i) {
        CHECK(31, start(3, &child) && CloseHandle(child.thread));
        many[i] = child.process;
    }
    for (U i = 0; i < 70; ++i)
        CHECK(32, !WaitForSingleObject(many[i], 20000) && GetExitCodeProcess(many[i], &code) && code == 43 && CloseHandle(many[i]));

    // The number of handles to one end of a pipe follows its transfer.
    H one = CreateEventW(0, 0, 0, 0), two = 0;
    CHECK(33, handles(one) == 1 && DuplicateHandle(self, one, self, &two, 0, 0, 2) && handles(one) == 2);
    CHECK(34, CloseHandle(two) && handles(one) == 1 && CloseHandle(one));
    ExitProcess(0);
}
