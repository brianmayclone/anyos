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
I int CloseHandle(P);
I P CreateFileW(const W *, u32, u32, void *, u32, u32, P);
I P CreateEventW(void *, int, int, const W *);
I P CreateNamedPipeW(const W *, u32, u32, u32, u32, u32, u32, void *);
I u32 GetModuleFileNameW(void *, W *, u32);
I int CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I int TerminateProcess(P, u32);
I u32 WaitForSingleObject(P, u32);
I int GetExitCodeProcess(P, u32 *);
I int DuplicateHandle(P, P, P, P *, u32, int, u32);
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
I P OpenProcess(u32, int, u32);
I int IsWow64Process(P, int *);
I int GetProcessTimes(P, P *, P *, P *, P *);
I u32 NtQueryInformationProcess(P, u32, void *, u32, u32 *);
I u32 GetCurrentProcessId(void);
I int QueryFullProcessImageNameW(P, u32, W *, u32 *);
I u32 NtQueryObject(P, u32, void *, u32, u32 *);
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
static int is(P object, const W *name) {
    static unsigned long long info[21]; // as large as Chromium's
    if (NtQueryObject(object, 2, info, sizeof info, 0)) return 0;
    const W *text = (const W *)info[1];
    u32 n = 0;
    while (name[n] && text[n] == name[n]) ++n;
    return !name[n] && *(W *)info == 2 * n;
}
// Mojo only takes a transport whose sender kept no second handle to it.
static u32 basic(P object, u32 *access) {
    u32 info[14] = {0};
    if (NtQueryObject(object, 0, info, sizeof info, 0)) return 0;
    if (access) *access = info[1];
    return info[2];
}
static int counted(void) {
    u32 access = 0;
    P pipe = CreateNamedPipeW(L"\\\\.\\pipe\\wxe-count", 3, 0, 1, 4096, 4096, 0, 0), twin = 0, event = CreateEventW(0, 1, 0, 0);
    if (pipe == (P)-1 || basic(pipe, &access) != 1 || access != 0x12019f) return 0;
    if (!DuplicateHandle(~0ull, pipe, ~0ull, &twin, 0, 0, 2) || basic(pipe, 0) != 2 || basic(twin, 0) != 2) return 0;
    if (!CloseHandle(pipe) || basic(twin, 0) != 1 || !CloseHandle(twin) || basic(twin, 0)) return 0;
    // The rights of a file decide whether it may travel as read-only.
    W self[260];
    if (!GetModuleFileNameW(0, self, 260)) return 0;
    P file = CreateFileW(self, 0x80000000u, 1, 0, 3, 0, 0);
    if (file == (P)-1 || basic(file, &access) != 1 || access != 0x120089 || !is(file, L"File")) return 0;
    if (!DuplicateHandle(~0ull, file, ~0ull, &twin, 0, 0, 2) || basic(twin, &access) != 2 || access != 0x120089) return 0;
    if (!CloseHandle(file) || basic(twin, 0) != 1 || !CloseHandle(twin)) return 0;
    return basic(event, 0) == 1 && CloseHandle(event);
}
void mainCRTStartup(void) {
    u32 step = 0, code = 0;
    CHECK(counted());
    P map = CreateFileMappingW((P)-1, 0, 4, 0, 4096, L"wxe-suspend-test");
    volatile u32 *shared = MapViewOfFile(map, 6, 0, 0, 4096);
    CHECK(map && shared);
    for (W *a = GetCommandLineW(); *a; ++a) if (*a == '!') ExitProcess(9);
    for (W *a = GetCommandLineW(); *a; ++a)
        if (*a == '#') for (;;) ++*shared;
    CHECK(is(map, L"Section") && is((P)-1, L"Process") && is((P)-2, L"Thread"));
    P busy = CreateThread(0, 0, spin, 0, 0, 0), idle = CreateThread(0, 0, nap, 0, 0, 0);
    CHECK(busy && idle);
    CHECK(!stands(&spins) && !stands(&sleeps));
    CHECK(SuspendThread(busy) == 0 && SuspendThread(idle) == 0);
    CHECK(stands(&spins) && stands(&sleeps));
    CHECK(SuspendThread(busy) == 1 && ResumeThread(busy) == 2 && stands(&spins));
    CHECK(ResumeThread(busy) == 1 && ResumeThread(idle) == 1);
    CHECK(!stands(&spins) && !stands(&sleeps) && ResumeThread(busy) == 0);
    P late = CreateThread(0, 0, nap, 0, 4, 0); // CREATE_SUSPENDED
    CHECK(late && SuspendThread(late) == 1 && ResumeThread(late) == 2 && ResumeThread(late) == 1);
    P own = CreateThread(0, 0, self, 0, 0, 0);
    CHECK(own && WaitForSingleObject(own, 200) == 258 && !woke);
    CHECK(ResumeThread(own) == 1 && !WaitForSingleObject(own, 5000) && woke);
    CHECK(SuspendThread(own) == ~0u);
    static W path[260], line[] = L"suspend #";
    static u32 startup[26] = {104};
    struct { P process, thread; u32 pid, tid; } p;
    CHECK(GetModuleFileNameW(0, path, 260) && CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, &p));
    for (int i = 0; i < 500 && !*shared; ++i) Sleep(10);
    CHECK(*shared && !stands(shared));
    CHECK(!NtSuspendProcess(p.process) && stands(shared));
    CHECK(!NtResumeProcess(p.process) && !stands(shared));
    P open = OpenProcess(0x1000, 0, p.pid), t[4] = {0}, late_t[4] = {0}, info[6] = {0};
    int wow = 1;
    CHECK(open && IsWow64Process(open, &wow) && !wow && (wow = 1) && IsWow64Process(p.process, &wow) && !wow);
    CHECK(is(open, L"Process") && is(p.process, L"Process") && is(p.thread, L"Thread") && is(busy, L"Thread"));
    static W image[260];
    for (int i = 0; i < 2; ++i) {
        u32 n = 260, same = 0;
        CHECK(QueryFullProcessImageNameW(i ? open : p.process, 0, image, &n) && n);
        while (path[same] && image[same] == path[same]) ++same;
        CHECK(same == n);
        n = 4;
        CHECK(!QueryFullProcessImageNameW(open, 0, image, &n) && GetLastError() == 122);
    }
    CHECK(GetProcessTimes(open, t, t + 1, t + 2, t + 3) && t[0] && !t[1] && t[3]);
    CHECK(GetProcessTimes(p.process, late_t, late_t + 1, late_t + 2, late_t + 3) && late_t[0] == t[0]);
    CHECK(!NtQueryInformationProcess(open, 0, info, 48, &code) && code == 48 && (u32)info[0] == 259 && info[1]);
    CHECK(info[4] == p.pid && info[5] == GetCurrentProcessId());
    CHECK(!NtSuspendProcess(p.process) && stands(shared));
    CHECK(TerminateProcess(p.process, 5) && !WaitForSingleObject(p.process, 5000));
    CHECK(GetExitCodeProcess(p.process, &code) && code == 5);
    for (int i = 0; i < 100 && WaitForSingleObject(open, 0); ++i) Sleep(10);
    CHECK(GetProcessTimes(open, late_t, late_t + 1, late_t + 2, late_t + 3) && late_t[0] == t[0]);
    P again = OpenProcess(0x1000, 0, p.pid);
    CHECK(again);
    CHECK(!NtQueryInformationProcess(again, 0, info, 48, 0));
    CHECK((u32)info[0] == 5);
    CHECK(late_t[1] > t[0] && late_t[3] >= t[3]);
    // The handle from CreateProcess can still be duplicated and queried.
    P copy = 0;
    CHECK(DuplicateHandle(~0ull, p.process, ~0ull, &copy, 0x1000, 0, 0) && copy);
    CHECK(GetExitCodeProcess(copy, &code) && code == 5 && GetProcessTimes(p.process, t, t + 1, t + 2, t + 3) && t[1]);
    // The same through a handle from OpenProcess.
    *shared = 0;
    CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, &p));
    P weak = OpenProcess(0x1000, 0, p.pid), strong = OpenProcess(0x101001, 0, p.pid);
    // A child that ends at once still leaves a complete handle behind.
    static W brief[] = L"suspend !";
    for (int i = 0; i < 20; ++i) {
        struct { P process, thread; u32 pid, tid; } q;
        P twin = 0;
        CHECK(CreateProcessW(path, brief, 0, 0, 0, 0, 0, 0, startup, &q));
        Sleep(i & 1 ? 0 : 20);
        CHECK(DuplicateHandle(~0ull, q.process, ~0ull, &twin, 0x101000, 0, 0) && twin);
        CHECK(!WaitForSingleObject(twin, 5000) && GetExitCodeProcess(twin, &code) && code == 9);
        CHECK(CloseHandle(twin) && CloseHandle(q.process) && CloseHandle(q.thread));
    }
    // Programs keep flags in the two low bits of a handle.
    for (int i = 0; i < 6; ++i) {
        P late_thread = CreateThread(0, 0, nap, 0, 4, 0), other = OpenProcess(0x1000, 0, p.pid);
        CHECK(late_thread && other && !(late_thread & 3) && !(other & 3));
        CHECK(WaitForSingleObject(late_thread | 1, 0) == 258);
    }
    CHECK(weak && !TerminateProcess(weak, 6) && GetLastError() == 5);
    CHECK(strong && TerminateProcess(strong, 7) && !WaitForSingleObject(strong, 5000));
    CHECK(GetExitCodeProcess(strong, &code) && code == 7 && !TerminateProcess(strong, 8));
    CHECK(NtSuspendThread(0, 0) == 0xc0000008u);
    CHECK(SuspendThread(idle) == 0);                                        // stays suspended
    ExitProcess(0);
}
