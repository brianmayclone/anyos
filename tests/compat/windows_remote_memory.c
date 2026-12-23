// SPDX-License-Identifier: MIT
// Memory of another process and processes that start suspended: rights of the
// handle, page protection, partial copies, and that the child runs with what
// its parent wrote.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef unsigned long long P;
typedef unsigned u32;
I void ExitProcess(u32);
I W *GetCommandLineW(void);
I int CloseHandle(P);
I u32 GetModuleFileNameW(void *, W *, u32);
I int CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I int TerminateProcess(P, u32);
I u32 WaitForSingleObject(P, u32);
I int GetExitCodeProcess(P, u32 *);
I u32 SuspendThread(P);
I u32 ResumeThread(P);
I u32 GetLastError(void);
I void SetLastError(u32);
I P OpenProcess(u32, int, u32);
I int ReadProcessMemory(P, const void *, void *, P, P *);
I int WriteProcessMemory(P, void *, const void *, P, P *);
I P VirtualQueryEx(P, const void *, void *, P);
I int VirtualProtectEx(P, void *, P, u32, u32 *);
I void *VirtualAllocEx(P, void *, P, u32, u32);
I int VirtualFreeEx(P, void *, P, u32);
I void *VirtualAlloc(void *, P, u32, u32);
I u32 NtQueryInformationProcess(P, u32, void *, u32, u32 *);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
typedef struct { P base, allocation; u32 initial, part; P size; u32 state, protection, type, pad; } Region;

// The parent writes here before the child's first instruction.
static volatile unsigned *volatile block;
static volatile u32 answer = 1;
static const volatile u32 fixed = 0x1234;
__declspec(noinline) static u32 code(void) { u32 v; __asm__ volatile("movl $5, %0" : "=r"(v)); return v; }

static void child(void) {
    // Zero pages the parent never touched, then its numbers.
    if (!block || block[0] != 0xabcd || block[1023] || block[1024] != 77) ExitProcess(90);
    block[2] = 4; // still writable
    ExitProcess(answer + code());
}

void mainCRTStartup(void) {
    static W path[300], line[300];
    static P startup[13];
    static unsigned char buffer[3 * 4096];
    struct { P process, thread; u32 pid, tid; } info;
    const W *args = GetCommandLineW();
    u32 step = 0, value = 0, old = 0, n = 0;
    P done = 9, basic[6];
    Region region;
    while (args[n]) ++n;
    if (n && args[n - 1] == '!') child();
    n = GetModuleFileNameW(0, path, 300);
    for (u32 i = 0; i < n; ++i) line[i] = path[i];
    line[n] = ' ', line[n + 1] = '!', line[n + 2] = 0;
    *(u32 *)startup = sizeof startup;

    CHECK(CreateProcessW(path, line, 0, 0, 0, 4, 0, 0, startup, &info));
    CHECK(WaitForSingleObject(info.process, 200) == 258);
    CHECK(SuspendThread(info.thread) == 1 && ResumeThread(info.thread) == 2);
    CHECK(WaitForSingleObject(info.process, 100) == 258);

    // Both run the same program, so its image is the way into the child.
    P base, own;
    CHECK(!NtQueryInformationProcess(info.process, 0, basic, sizeof basic, 0) && basic[1]);
    CHECK(ReadProcessMemory(info.process, (void *)(basic[1] + 16), &base, 8, &done) && done == 8);
    CHECK(!NtQueryInformationProcess((P)-1, 0, basic, sizeof basic, 0));
    own = *(P *)(basic[1] + 16);
    #define THERE(p) ((void *)((P)(p) - own + base))
    CHECK(ReadProcessMemory(info.process, (void *)base, &value, 2, 0) && value == 0x5a4d);
    CHECK(ReadProcessMemory(info.process, THERE(&answer), &value, 4, 0) && value == 1);

    // Private memory: reserved, committed, written before anyone touched it.
    unsigned char *far = VirtualAllocEx(info.process, 0, 0x5000, 0x2000, 4);
    CHECK(far);
    CHECK(VirtualQueryEx(info.process, far, &region, sizeof region) == sizeof region);
    CHECK(region.state == 0x2000 && region.size == 0x5000 && region.allocation == (P)far);
    CHECK(!ReadProcessMemory(info.process, far, buffer, 4, &done) && GetLastError() == 299 && !done);
    CHECK(VirtualAllocEx(info.process, far, 0x2000, 0x1000, 4) == far);
    CHECK(ReadProcessMemory(info.process, far, buffer, 0x2000, &done) && done == 0x2000 && !buffer[0]);
    CHECK(!ReadProcessMemory(info.process, far + 0x1ff0, buffer, 32, &done) && done == 16);
    value = 0xabcd;
    CHECK(WriteProcessMemory(info.process, far, &value, 4, &done) && done == 4);
    // One write over the border of two pages
    *(u32 *)(buffer + 0) = 0, *(u32 *)(buffer + 4) = 77;
    CHECK(WriteProcessMemory(info.process, far + 4092, buffer, 8, 0));
    CHECK(WriteProcessMemory(info.process, THERE(&block), &far, 8, 0) && !block);
    value = 30;
    CHECK(WriteProcessMemory(info.process, THERE(&answer), &value, 4, 0) && answer == 1);

    // Constants stay constant, code may be written, and only in the child.
    CHECK(!WriteProcessMemory(info.process, THERE(&fixed), &value, 4, 0) && GetLastError() == 998 && fixed == 0x1234);
    static const unsigned char seven[] = {0xb8, 7, 0, 0, 0, 0xc3}; // mov eax, 7; ret
    CHECK(WriteProcessMemory(info.process, THERE(code), seven, 6, 0));
    CHECK(code() == 5);
    CHECK(VirtualProtectEx(info.process, THERE(code), 1, 0x40, &old) && old == 0x20);
    CHECK(VirtualProtectEx(info.process, THERE(code), 1, 0x20, &old) && old == 0x40);
    // Copy on write, without the execute right for a moment
    CHECK(VirtualProtectEx(info.process, THERE(code), 1, 8, &old) && old == 0x20);
    CHECK(WriteProcessMemory(info.process, THERE(code), seven, 6, 0));
    CHECK(VirtualProtectEx(info.process, THERE(code), 1, old, &old) && old != 0x20 && code() == 5);

    // Protection of private pages, also on resident ones
    CHECK(VirtualProtectEx(info.process, far, 0x1000, 2, &old) && old == 4);
    CHECK(!WriteProcessMemory(info.process, far, &value, 4, 0) && GetLastError() == 998);
    CHECK(VirtualProtectEx(info.process, far, 0x1000, 4, &old) && old == 2);
    void *gone = VirtualAllocEx(info.process, 0, 0x3000, 0x3000, 4);
    CHECK(gone && WriteProcessMemory(info.process, gone, buffer, sizeof buffer, 0));
    CHECK(VirtualFreeEx(info.process, gone, 0, 0x8000));
    CHECK(!ReadProcessMemory(info.process, gone, buffer, 1, 0));
    CHECK(VirtualQueryEx(info.process, gone, &region, sizeof region) && region.state == 0x10000);

    // Rights of the handle
    P weak = OpenProcess(0x1000, 0, info.pid);
    CHECK(weak && !ReadProcessMemory(weak, (void *)base, &value, 2, 0) && GetLastError() == 5);
    CHECK(!VirtualAllocEx(weak, 0, 0x1000, 0x3000, 4) && GetLastError() == 5 && CloseHandle(weak));
    weak = OpenProcess(0x10, 0, info.pid);
    CHECK(weak && ReadProcessMemory(weak, (void *)base, &value, 2, 0));
    CHECK(!WriteProcessMemory(weak, far, &value, 4, 0) && GetLastError() == 5 && CloseHandle(weak));

    // The process itself, and no process at all
    CHECK(ReadProcessMemory((P)-1, (void *)&fixed, &value, 4, 0) && value == 0x1234);
    CHECK(!ReadProcessMemory(0, (void *)&fixed, &value, 4, 0) && GetLastError() == 6);
    CHECK(!ReadProcessMemory((P)-1, (void *)0x10, &value, 4, 0) && GetLastError() == 299);

    CHECK(ResumeThread(info.thread) == 1);
    CHECK(WaitForSingleObject(info.process, 10000) == 0);
    CHECK(GetExitCodeProcess(info.process, &value));
    if (value != 37) ExitProcess(value + 1000); // 30 + 7
    CHECK(!ReadProcessMemory(info.process, (void *)base, &value, 2, 0));
    CHECK(CloseHandle(info.thread) && CloseHandle(info.process));

    // A process that never ran can be ended.
    CHECK(CreateProcessW(path, line, 0, 0, 0, 4, 0, 0, startup, &info));
    CHECK(TerminateProcess(info.process, 12) && WaitForSingleObject(info.process, 5000) == 0);
    CHECK(GetExitCodeProcess(info.process, &value) && value == 12);
    ExitProcess(0);
}
