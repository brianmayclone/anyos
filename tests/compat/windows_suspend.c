// SPDX-License-Identifier: MIT
// SuspendThread, ResumeThread, NtSuspendProcess and NtResumeProcess: counts,
// threads that really stand still, a thread that suspends itself, and the end
// of a suspended process.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef unsigned long long P;
typedef unsigned u32;
I void ExitProcess(u32);
I W *GetCommandLineW(void);
I u32 GetModuleFileNameW(void *, W *, u32);
I int CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I int TerminateProcess(P, u32);
I u32 WaitForSingleObject(P, u32);
I int GetExitCodeProcess(P, u32 *);
I P CreateThread(void *, P, void *, void *, u32, u32 *);
I u32 SuspendThread(P);
I u32 ResumeThread(P);
I u32 GetLastError(void);
I void Sleep(u32);
I P CreateFileMappingW(P, void *, u32, u32, u32, const W *);
I void *MapViewOfFile(P, u32, u32, u32, P);
I u32 NtSuspendProcess(P);
I u32 NtResumeProcess(P);
I u32 NtSuspendThread(P, u32 *);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static volatile u32 spins, sleeps, woke;
static u32 __stdcall spin(void *unused) { (void)unused; for (;;) ++spins; }
static u32 __stdcall nap(void *unused) { (void)unused; for (;;) { ++sleeps; Sleep(1); } }
static u32 __stdcall self(void *unused) { (void)unused; SuspendThread((P)-2); woke = 1; return 9; }
static int stands(volatile u32 *value) {
    Sleep(50); // The stop takes effect at the next return to user mode.
    u32 before = *value;
    Sleep(100);
    return *value == before;
}
void mainCRTStartup(void) {
    u32 step = 0, code = 0;
    P map = CreateFileMappingW((P)-1, 0, 4, 0, 4096, L"wxe-suspend-test");
    volatile u32 *shared = MapViewOfFile(map, 6, 0, 0, 4096);
    CHECK(map && shared);
    for (W *a = GetCommandLineW(); *a; ++a)
        if (*a == '#') for (;;) ++*shared;
    P busy = CreateThread(0, 0, spin, 0, 0, 0), idle = CreateThread(0, 0, nap, 0, 0, 0);
    CHECK(busy && idle);
    CHECK(!stands(&spins) && !stands(&sleeps));                             // 3
    CHECK(SuspendThread(busy) == 0 && SuspendThread(idle) == 0);
    CHECK(stands(&spins) && stands(&sleeps));                               // 5
    CHECK(SuspendThread(busy) == 1 && ResumeThread(busy) == 2 && stands(&spins));
    CHECK(ResumeThread(busy) == 1 && ResumeThread(idle) == 1);              // 7
    CHECK(!stands(&spins) && !stands(&sleeps) && ResumeThread(busy) == 0);
    P late = CreateThread(0, 0, nap, 0, 4, 0); // CREATE_SUSPENDED
    CHECK(late && SuspendThread(late) == 1 && ResumeThread(late) == 2 && ResumeThread(late) == 1);
    P own = CreateThread(0, 0, self, 0, 0, 0);
    CHECK(own && WaitForSingleObject(own, 200) == 258 && !woke);            // 10
    CHECK(ResumeThread(own) == 1 && !WaitForSingleObject(own, 5000) && woke);
    CHECK(SuspendThread(own) == ~0u);                                       // 12
    static W path[260], line[] = L"suspend #";
    static u32 startup[26] = {104};
    struct { P process, thread; u32 pid, tid; } p;
    CHECK(GetModuleFileNameW(0, path, 260) && CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, &p));
    for (int i = 0; i < 500 && !*shared; ++i) Sleep(10);
    CHECK(*shared && !stands(shared));                                      // 14
    CHECK(!NtSuspendProcess(p.process) && stands(shared));
    CHECK(!NtResumeProcess(p.process) && !stands(shared));                  // 16
    CHECK(!NtSuspendProcess(p.process) && stands(shared));
    CHECK(TerminateProcess(p.process, 5) && !WaitForSingleObject(p.process, 5000));
    CHECK(GetExitCodeProcess(p.process, &code) && code == 5);               // 19
    CHECK(NtSuspendThread(0, 0) == 0xc0000008u);
    CHECK(SuspendThread(idle) == 0);                                        // 21: stays suspended
    ExitProcess(0);
}
