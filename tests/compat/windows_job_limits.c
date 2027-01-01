// SPDX-License-Identifier: MIT
// Limits of a job. A member checks for itself that it cannot start programs,
// commit more memory, use global atoms or reach windows of other processes.
// The same program outside the job can do all of that.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
typedef unsigned long long u64;
typedef unsigned u32;
I void __stdcall ExitProcess(u32);
I W *__stdcall GetCommandLineW(void);
I int __stdcall CloseHandle(P);
I u32 __stdcall GetModuleFileNameW(void *, W *, u32);
I int __stdcall CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I u32 __stdcall WaitForSingleObject(P, u32);
I int __stdcall GetExitCodeProcess(P, u32 *);
I int __stdcall TerminateProcess(P, u32);
I u32 __stdcall ResumeThread(P);
I int __stdcall SetPriorityClass(P, u32);
I u32 __stdcall GetPriorityClass(P);
I int __stdcall GetThreadPriority(P);
I int __stdcall SetProcessInformation(P, u32, const void *, u32);
I int __stdcall GetProcessInformation(P, u32, void *, u32);
I int __stdcall SetThreadPriority(P, int);
I u32 __stdcall GetLastError(void);
I P __stdcall CreateJobObjectW(void *, const W *);
I P __stdcall OpenProcess(u32, int, u32);
I P __stdcall OpenJobObjectW(u32, int, const W *);
I P __stdcall CreateEventW(void *, int, int, const W *);
I int __stdcall SetInformationJobObject(P, u32, const void *, u32);
I int __stdcall QueryInformationJobObject(P, u32, void *, u32, u32 *);
I int __stdcall AssignProcessToJobObject(P, P);
I int __stdcall TerminateJobObject(P, u32);
I P __stdcall CreateIoCompletionPort(P, P, P, u32);
I int __stdcall GetQueuedCompletionStatus(P, u32 *, P *, P *, u32);
I void __stdcall Sleep(u32);
I P __stdcall GetStdHandle(u32);
I int __stdcall GetConsoleMode(P, u32 *);
I int __stdcall GetProcessMitigationPolicy(P, u32, void *, P);
I int __stdcall SetProcessMitigationPolicy(u32, const void *, P);
I void *__stdcall AddVectoredExceptionHandler(u32, int (__stdcall *)(u32 **));
I u32 __stdcall NtClose(P);
I int __stdcall InitializeProcThreadAttributeList(void *, u32, u32, P *);
I int __stdcall UpdateProcThreadAttribute(void *, u32, P, const void *, P, void *, P *);
I void __stdcall DeleteProcThreadAttributeList(void *);
I void *__stdcall VirtualAlloc(void *, P, u32, u32);
I int __stdcall VirtualFree(void *, P, u32);
I unsigned short __stdcall GlobalAddAtomW(const W *);
I unsigned short __stdcall GlobalDeleteAtom(unsigned short);
I P __stdcall CreateWindowExW(u32, const W *, const W *, u32, int, int, int, int, P, P, P, void *);
I int __stdcall GetWindowRect(P, int *);
I int __stdcall PostMessageW(P, u32, P, P);
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
typedef struct { P process, thread; u32 pid, tid; } Child;
typedef struct {
    u64 times[2];
    u32 flags;
    P sets[2];
    u32 active;
    P affinity;
    u32 priority, scheduling;
    u64 io[6];
    P process_memory, job_memory, peaks[2];
} Limits;
enum { WIDE = sizeof(P) == 8 };
_Static_assert(sizeof(Limits) == (WIDE ? 144 : 112), "JOBOBJECT_EXTENDED_LIMIT_INFORMATION");
enum { MIB = 1 << 20, LIMIT = 64 * MIB };
static W path[300], line[340];
#ifdef _WIN64
static u32 raised;
static int __stdcall count_invalid(u32 **info) {
    raised += *info[0] == 0xc0000008;
    return -1; // Go on behind the call
}
#endif
static u32 step;
void *memset(void *out, int value, P size) {
    for (P i = 0; i < size; ++i) ((volatile char *)out)[i] = (char)value;
    return out;
}

static int start(char mode, P window, u32 flags, void *list, Child *child) {
    enum { LIST = WIDE ? 13 : 17 }; // behind STARTUPINFOW
    P startup[LIST + 1] = {(LIST + !!list) * sizeof(P)};
    startup[LIST] = (P)list;
    u32 n = 0;
    line[n++] = '"';
    for (u32 i = 0; path[i]; ++i) line[n++] = path[i];
    line[n++] = '"';
    line[n++] = ' ';
    line[n++] = mode;
    for (int i = 60; i >= 0; i -= 4) line[n++] = 'a' + ((u64)window >> i & 15);
    line[n] = 0;
    return CreateProcessW(path, line, 0, 0, 0, flags | (list ? 0x80000 : 0), 0, 0, startup, child);
}
static u32 finish(Child *child) {
    u32 code = 1;
    if (WaitForSingleObject(child->process, 20000) || !GetExitCodeProcess(child->process, &code)) return 2;
    CloseHandle(child->process);
    CloseHandle(child->thread);
    return code;
}

// Returns 40 with all limits in force, 41 with none
static void member(int limited, P window) {
    step = 100;
    Child child;
    int rect[4];
    char *space = VirtualAlloc(0, 512 * MIB, 0x2000, 4); // address space is free
    CHECK(space);
    CHECK(VirtualAlloc(space, 16 * MIB, 0x1000, 4));
    CHECK(VirtualAlloc(space, 16 * MIB, 0x1000, 4)); // no second charge
    space[0] = 1;
    int large = VirtualAlloc(space + 16 * MIB, LIMIT, 0x1000, 4) != 0;
    CHECK(large == !limited && (large || GetLastError() == 8));
    void *fresh = VirtualAlloc(0, LIMIT, 0x3000, 4);
    CHECK((fresh == 0) == limited && (fresh || GetLastError() == 8));
    CHECK(VirtualAlloc(space + 16 * MIB, 16 * MIB, 0x1000, 4)); // still room
    CHECK(VirtualFree(space, 0, 0x8000));
    if (fresh) CHECK(VirtualFree(fresh, 0, 0x8000));
    CHECK(VirtualAlloc(0, 40 * MIB, 0x3000, 4)); // released memory counts no more

    unsigned short atom = GlobalAddAtomW(L"wxe-job-atom");
    CHECK((atom == 0) == limited && (atom || GetLastError() == 5));
    if (atom) GlobalDeleteAtom(atom);
    CHECK(GetWindowRect(window, rect) == !limited);
    CHECK(PostMessageW(window, 0x8001, 1, 2) == !limited);

    int started = start('x', 0, 0, 0, &child);
    CHECK(started == !limited && (started || GetLastError() == 1816));
    if (started) CHECK(finish(&child) == 44);
    ExitProcess(limited ? 40 : 41);
}

void mainCRTStartup(void) {
    CHECK(GetModuleFileNameW(0, path, 300));
    W *s = GetCommandLineW();
    u32 n = 0;
    while (s[n]) ++n;
    if (n > 18 && s[n - 18] == ' ') {
        P window = 0;
        for (u32 i = n - 16; i < n; ++i) window = window << 4 | (s[i] - 'a');
        if (s[n - 17] == 'x') ExitProcess(44);
        if (s[n - 17] == 'w') {
            Sleep(60000);
            ExitProcess(0);
        }
        if (s[n - 17] == 'q') ExitProcess(start('w', 0, 0, 0, &(Child){0}) ? 42 : 49);
        if (s[n - 17] == 'p') { // room for one more, which stays
            step = 200;
            CHECK(start('w', 0, 0, 0, &(Child){0}));
            CHECK(!start('x', 0, 0, 0, &(Child){0}) && GetLastError() == 1816);
            ExitProcess(43);
        }
        if (s[n - 17] == 's') { // a member of its own job, as Node.js is
            step = 200;
            Limits limits = {.flags = 0x3c00};
            Child other;
            P job = CreateJobObjectW(0, 0);
            CHECK(job && SetInformationJobObject(job, 9, &limits, sizeof limits));
            CHECK(AssignProcessToJobObject(job, (P)-1));
            CHECK(!AssignProcessToJobObject(job, (P)-1) && GetLastError() == 5);
            CHECK(start('w', 0, 0, 0, &other) && AssignProcessToJobObject(job, other.process));
            CHECK(WaitForSingleObject(other.process, 100) == 258);
            ExitProcess(0x10000 + other.pid);
        }
        if (s[n - 17] == 'd') { // detached, so no standard handle is a console
            u32 mode;
            for (u32 i = 10; i < 13; ++i) if (GetConsoleMode(GetStdHandle(-i), &mode)) ExitProcess(48);
            ExitProcess(47);
        }
        if (s[n - 17] == 'c') ExitProcess(start('x', 0, 0, 0, &(Child){0}) || GetLastError() != 367 ? 46 : 45);
        if (s[n - 17] == 'm' || s[n - 17] == 'f') member(s[n - 17] == 'm', window);
    }
    P window = CreateWindowExW(0, L"STATIC", L"wxe-job", 0x10CF0000, 40, 40, 200, 100, 0, 0, 0, 0);
    CHECK(window);
    Child child, second;
    CHECK(start('f', window, 0, 0, &child));
    u32 code = finish(&child);
    if (code != 41) ExitProcess(code);

    P job = CreateJobObjectW(0, 0);
    Limits limits = {0};
    u32 ui = 0xff, size = 0, seen = 0;
    CHECK(job);
    limits.flags = 0x200; // JOB_OBJECT_LIMIT_JOB_MEMORY is not enforced
    CHECK(!SetInformationJobObject(job, 9, &limits, sizeof limits) && GetLastError() == 50);
    limits.flags = 0x2508;
    limits.active = 1;
    CHECK(!SetInformationJobObject(job, 9, &limits, sizeof limits) && GetLastError() == 87);
    limits.process_memory = LIMIT;
    CHECK(SetInformationJobObject(job, 9, &limits, sizeof limits));
    CHECK(SetInformationJobObject(job, 4, &ui, 4));
    CHECK(!SetInformationJobObject(job, 4, &(u32){0x100}, 4) && GetLastError() == 87);
    CHECK(QueryInformationJobObject(job, 4, &seen, 4, &size) && seen == 0xff && size == 4);
    Limits now;
    CHECK(QueryInformationJobObject(job, 9, &now, sizeof now, &size) && size == sizeof now);
    CHECK(now.flags == 0x2508 && now.active == 1 && now.process_memory == LIMIT);

    // Assigned before it runs
    CHECK(start('m', window, 4, 0, &child));
    CHECK(AssignProcessToJobObject(job, child.process));
    CHECK(!SetInformationJobObject(job, 4, &(u32){0}, 4) && GetLastError() == 50);
    // The class of another process and of this one
    CHECK(GetPriorityClass(child.process) == 0x20 && SetPriorityClass(child.process, 0x40));
    CHECK(GetPriorityClass(child.process) == 0x40 && GetPriorityClass((P)-1) == 0x20);
    CHECK(SetPriorityClass(child.process, 0x4000) && GetPriorityClass(child.process) == 0x4000);
    CHECK(!SetPriorityClass(child.process, 0x21) && GetLastError() == 87);
    CHECK(SetThreadPriority((P)-2, 1) && SetPriorityClass((P)-1, 0x40) && GetThreadPriority((P)-2) == 1);
    CHECK(SetPriorityClass((P)-1, 0x20) && GetThreadPriority((P)-2) == 1 && SetThreadPriority((P)-2, 0));
    CHECK(start('x', 0, 4, 0, &second)); // one too many
    CHECK(!AssignProcessToJobObject(job, second.process) && GetLastError() == 1816);
    CHECK(finish(&second) == 1816);
    u32 power[3] = {1, 5, 1}, state[3] = {0};
    CHECK(SetProcessInformation(child.process, 4, power, sizeof power));
    CHECK(GetProcessInformation(child.process, 4, state, sizeof state) && state[0] == 1 && state[1] == 5 && state[2] == 1);
    CHECK(GetProcessInformation((P)-1, 4, state, sizeof state) && !state[1] && !state[2]);
    power[1] = 0; // a state without control
    CHECK(!SetProcessInformation(child.process, 4, power, sizeof power) && GetLastError() == 87);
    CHECK(!SetProcessInformation(child.process, 0, power, 4) && GetLastError() == 50);
    CHECK(ResumeThread(child.thread) == 1);
    code = finish(&child);
    if (code != 40) ExitProcess(code);

    CHECK(start('d', 0, 8, 0, &child) && finish(&child) == 47);
    // Born in the job
    P storage[16], bytes = sizeof storage;
    CHECK(InitializeProcThreadAttributeList(storage, 2, 0, &bytes));
    CHECK(UpdateProcThreadAttribute(storage, 0, 0x2000d, &job, sizeof job, 0, 0));
    // The creation options on offer are accepted, any other is refused.
    u64 mask[2] = {0}, other[2] = {1ull << 28, 0}; // WIN32K_SYSTEM_CALL_DISABLE
    u32 dep[2] = {0};
#ifdef _WIN64
    CHECK(GetProcessMitigationPolicy((P)-1, 5, mask, 16) && (mask[0] & 1) && !(mask[0] & other[0]));
    CHECK(GetProcessMitigationPolicy((P)-1, 0, dep, 8) && dep[0] == 1 && dep[1] == 1);
#else
    (void)dep;
    mask[0] = 1; // DEP
#endif
    CHECK(!UpdateProcThreadAttribute(storage, 0, 0x20007, other, 16, 0, 0) && GetLastError() == 50);
    mask[1] = 0;
    CHECK(UpdateProcThreadAttribute(storage, 0, 0x20007, mask, 16, 0, 0));
    CHECK(start('m', window, 0, storage, &child));
    code = finish(&child);
    if (code != 40) ExitProcess(code + 100);
    DeleteProcThreadAttributeList(storage);
    // CHILD_PROCESS_POLICY, beside two attributes that only concern packages
    CHECK(InitializeProcThreadAttributeList(storage, 3, 0, &bytes));
    CHECK(UpdateProcThreadAttribute(storage, 0, 0x2000e, &(u32){1}, 4, 0, 0));
    CHECK(UpdateProcThreadAttribute(storage, 0, 0x2000f, &(u32){1}, 4, 0, 0));
    CHECK(!UpdateProcThreadAttribute(storage, 0, 0x20012, &(u32){8}, 4, 0, 0) && GetLastError() == 87);
    CHECK(UpdateProcThreadAttribute(storage, 0, 0x20012, &(u32){2}, 4, 0, 0));
    CHECK(start('c', 0, 0, storage, &child));
    code = finish(&child);
    if (code != 45) ExitProcess(code + 100);
    DeleteProcThreadAttributeList(storage);
    CHECK(CloseHandle(job));

    // Processes started by a member belong to the job as well.
    P port = CreateIoCompletionPort((P)-1, 0, 0, 1), bind[2] = {77, port}, key, pid;
    job = CreateJobObjectW(0, 0);
    limits = (Limits){.flags = 8, .active = 2};
    CHECK(port && job && SetInformationJobObject(job, 9, &limits, sizeof limits));
    CHECK(SetInformationJobObject(job, 7, bind, sizeof bind));
    CHECK(start('p', 0, 4, 0, &child) && AssignProcessToJobObject(job, child.process));
    CHECK(ResumeThread(child.thread) == 1 && (code = finish(&child)));
    if (code != 43) ExitProcess(code);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 6 && key == 77 && pid == child.pid);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 7 && pid == child.pid);
    CHECK(!GetQueuedCompletionStatus(port, &size, &key, &pid, 500) && GetLastError() == 258); // not empty
    CHECK(start('w', 0, 4, 0, &child) && AssignProcessToJobObject(job, child.process));
    CHECK(start('w', 0, 4, 0, &second));
    CHECK(!AssignProcessToJobObject(job, second.process) && GetLastError() == 1816 && finish(&second) == 1816);
    // Fewer than there are: they stay, but nothing new starts.
    limits.active = 0;
    CHECK(SetInformationJobObject(job, 9, &limits, sizeof limits));
    CHECK(WaitForSingleObject(child.process, 100) == 258);
    CHECK(start('w', 0, 4, 0, &second));
    CHECK(!AssignProcessToJobObject(job, second.process) && GetLastError() == 1816 && finish(&second) == 1816);
    limits.active = 3;
    CHECK(SetInformationJobObject(job, 9, &limits, sizeof limits));
    CHECK(TerminateJobObject(job, 9) && finish(&child) == 9);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 6);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 7);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 4 && !pid);
    CHECK(CloseHandle(job));

    // SILENT_BREAKAWAY_OK, as a run time library sets it up for its children:
    // the job is empty although the process of its member still runs.
    struct { u32 size; void *security; int inherit; } own = {sizeof own, 0, 0};
    CHECK((job = CreateJobObjectW(&own, 0)));
    limits = (Limits){.flags = 0x3c00};
    CHECK(SetInformationJobObject(job, 9, &limits, sizeof limits) && SetInformationJobObject(job, 7, bind, sizeof bind));
    CHECK(QueryInformationJobObject(job, 9, &now, sizeof now, &size) && now.flags == 0x3c00);
    CHECK(start('q', 0, 4, 0, &child) && AssignProcessToJobObject(job, child.process));
    CHECK(ResumeThread(child.thread) == 1 && finish(&child) == 42);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 6);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 7);
    CHECK(GetQueuedCompletionStatus(port, &size, &key, &pid, 5000) && size == 4 && !pid);
    CHECK(CloseHandle(job) && CloseHandle(port));

    // The end of a member of its own job ends the others and keeps its status.
    CHECK(start('s', 0, 0, 0, &child) && (code = finish(&child)));
    if (code < 0x10000) ExitProcess(code);
    P left = OpenProcess(0x100000, 0, code - 0x10000);
    CHECK(!left || (WaitForSingleObject(left, 5000) == 0 && CloseHandle(left)));

    // A name leads to the same job until its last handle is closed, and no
    // other kind of object can have it meanwhile.
    P again;
    CHECK(!OpenJobObjectW(0x1f001f, 0, L"wxe-named-job") && GetLastError() == 2);
    CHECK((job = CreateJobObjectW(0, L"wxe-named-job")) && !GetLastError());
    limits = (Limits){.flags = 0x2000};
    CHECK(SetInformationJobObject(job, 9, &limits, sizeof limits));
    CHECK((again = CreateJobObjectW(0, L"Local\\wxe-named-job")) && GetLastError() == 183);
    CHECK(QueryInformationJobObject(again, 9, &now, sizeof now, &size) && now.flags == 0x2000);
    CHECK(!CreateEventW(0, 0, 0, L"wxe-named-job") && GetLastError() == 6);
    CHECK(start('w', 0, 0, 0, &child) && AssignProcessToJobObject(job, child.process));
    CHECK(CloseHandle(again) && WaitForSingleObject(child.process, 100) == 258);
    CHECK((again = OpenJobObjectW(0x1f001f, 0, L"wxe-named-job")) && CloseHandle(again));
    CHECK(CloseHandle(job) && finish(&child) == 0);
    CHECK((again = CreateEventW(0, 0, 0, L"wxe-named-job")) && !GetLastError());
    CHECK(!CreateJobObjectW(0, L"wxe-named-job") && GetLastError() == 6 && CloseHandle(again));

#ifdef _WIN64
    // Strict handle checks turn a bad handle into an exception for good.
    u32 strict = 9;
    CHECK(AddVectoredExceptionHandler(1, count_invalid));
    CHECK(!CloseHandle(port) && GetLastError() == 6 && !raised);
    CHECK(GetProcessMitigationPolicy((P)-1, 3, &strict, 4) && !strict);
    CHECK(!SetProcessMitigationPolicy(3, &(u32){2}, 4) && GetLastError() == 87);
    CHECK(SetProcessMitigationPolicy(3, &(u32){3}, 4) && GetProcessMitigationPolicy((P)-1, 3, &strict, 4) && strict == 3);
    CHECK(!SetProcessMitigationPolicy(3, &(u32){0}, 4) && GetLastError() == 5);
    CHECK(!CloseHandle(port) && raised == 1);
    CHECK(WaitForSingleObject(port, 0) == 0xffffffffu && raised == 2);
    CHECK(NtClose(port) == 0xc0000008 && raised == 3);
    CHECK((job = CreateJobObjectW(0, 0)) && CloseHandle(job) && raised == 3);
#endif
    ExitProcess(0);
}
