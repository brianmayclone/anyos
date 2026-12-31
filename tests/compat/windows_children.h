// SPDX-License-Identifier: MIT
// Native byte pipes with Win64 handles and DWORD byte counts.
typedef struct {
    unsigned length;
    void *descriptor;
    int inherit;
} SecurityAttributes;
IMPORT int CreatePipe(uintptr_t *, uintptr_t *, const SecurityAttributes *, unsigned);
IMPORT int SetHandleInformation(uintptr_t, unsigned, unsigned);
IMPORT int GetHandleInformation(uintptr_t, unsigned *);
IMPORT int PeekNamedPipe(uintptr_t, void *, unsigned, unsigned *, unsigned *, unsigned *);
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);

IMPORT uintptr_t CreateNamedPipeW(const Unit *, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, const SecurityAttributes *);
IMPORT int ConnectNamedPipe(uintptr_t, void *);
IMPORT int DisconnectNamedPipe(uintptr_t);
IMPORT int WaitNamedPipeW(const Unit *, unsigned);
IMPORT int GetNamedPipeServerProcessId(uintptr_t, unsigned *);
IMPORT int GetNamedPipeClientProcessId(uintptr_t, unsigned *);

static void test_named_pipe(void) {
    const Unit *path = L"\\\\.\\pipe\\WXE-Local-Message-Test";
    unsigned n, pid, data = 0;
    uintptr_t server = CreateNamedPipeW(path, 0x40000003, 14, 1, 4096, 4096, 5000, NULL);
    if (!server || server == UINTPTR_MAX || !WaitNamedPipeW(path, 1) ||
        CreateNamedPipeW(path, 3, 14, 1, 4096, 4096, 5000, NULL) != UINTPTR_MAX ||
        GetLastError() != 231) ExitProcess(3390);
    TestOverlapped op;
    op.status = op.transferred = op.offset = 0;
    op.event = CreateEventW(NULL, 1, 1, NULL);
    if (!op.event || ConnectNamedPipe(server, &op) || GetLastError() != 997 ||
        WaitForSingleObject(op.event, 0) != 258) ExitProcess(3391);
    uintptr_t client = CreateFileW(path, 0xc0000000, 0, NULL, 3, 0, 0);
    if (client == UINTPTR_MAX || WaitForSingleObject(op.event, 2500) ||
        !GetOverlappedResult(server, &op, &n, 0) || n ||
        !GetNamedPipeServerProcessId(client, &pid) || pid != GetCurrentProcessId() ||
        !GetNamedPipeClientProcessId(server, &pid) || pid != GetCurrentProcessId()) ExitProcess(3392);
    if (!WriteFile(client, "pipe", 4, &n, NULL) || n != 4 ||
        ReadFile(server, &data, 2, &n, &op) || GetLastError() != 234 || n != 2 || data != 0x6970 ||
        !ReadFile(server, &data, 4, &n, &op) || n != 2 || data != 0x6570 ||
        !WriteFile(server, "back", 4, &n, &op) || n != 4 ||
        !ReadFile(client, &data, 4, &n, NULL) || n != 4 || data != 0x6b636162)
        ExitProcess(3393);
    if (!DisconnectNamedPipe(server) || ConnectNamedPipe(server, &op) || GetLastError() != 997)
        ExitProcess(3394);
    uintptr_t other = CreateFileW(path, 0xc0000000, 0, NULL, 3, 0, 0);
    if (other == UINTPTR_MAX || WaitForSingleObject(op.event, 2500) ||
        WriteFile(client, "stale", 5, &n, NULL) || GetLastError() != 233 ||
        !CloseHandle(client) || !CloseHandle(other) || !CloseHandle(op.event) ||
        !CloseHandle(server) || WaitNamedPipeW(path, 1) || GetLastError() != 2)
        ExitProcess(3395);
}

static void test_pipes(void) {
    test_named_pipe();
    SecurityAttributes sa = {sizeof sa, NULL, 1};
    uintptr_t r, w;
    unsigned flags, n, available, left;
    if (CreatePipe(&r, &r, NULL, 0) || GetLastError() != 87 ||
        !CreatePipe(&r, &w, &sa, 0) || r == w || r < 3 || w < 3 ||
        !GetHandleInformation(r, &flags) || flags != 1 ||
        GetHandleInformation(r | 1ull << 32, &flags) || GetLastError() != 6 ||
        !SetHandleInformation(r, 1, 0) || !GetHandleInformation(r, &flags) || flags)
        ExitProcess(221);
    unsigned word = 0;
    if (!WriteFile(w, "pipe", 4, &n, NULL) || n != 4 ||
        !PeekNamedPipe(r, &word, 2, &n, &available, &left) ||
        n != 2 || available != 4 || left || word != 0x6970 ||
        !ReadFile(r, &word, 4, &n, NULL) || n != 4 || word != 0x65706970 ||
        !CloseHandle(w) || ReadFile(r, &word, 4, &n, NULL) || n || GetLastError() != 109 ||
        PeekNamedPipe(r, NULL, 0, NULL, NULL, NULL) || GetLastError() != 109 ||
        !CloseHandle(r) || GetHandleInformation(r, &flags) || GetLastError() != 6)
        ExitProcess(222);
}

typedef struct {
    uintptr_t process, thread;
    unsigned pid, tid;
} ChildInfo;
IMPORT int CreateProcessW(const Unit *, Unit *, void *, void *, int, unsigned, void *, const Unit *,
                          const void *, ChildInfo *);
IMPORT unsigned GetPriorityClass(uintptr_t);
IMPORT int GetExitCodeProcess(uintptr_t, unsigned *);
IMPORT void OutputDebugStringA(const char *);
IMPORT void OutputDebugStringW(const Unit *);

#include "windows_shell.h"

int test_section_child(const Unit *arg) {
    uintptr_t h = 0;
    for (unsigned i = 0; i < 16; ++i) {
        if (arg[i] < 'A' || arg[i] > 'P') return 1;
        h = (h << 4) | (arg[i] - 'A');
    }
    unsigned flags;
    if (!GetHandleInformation(h, &flags))
        return GetLastError() == 6 ? 42 : 1;
    const char *(*map)(uintptr_t, unsigned, unsigned, unsigned, uintptr_t) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "MapViewOfFile");
    int (*unmap)(const void *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "UnmapViewOfFile");
    const char *view = map ? map(h, 4, 0, 0, 0) : NULL;
    return flags == 1 && view && view[0] == 'Z' && unmap && unmap(view) && CloseHandle(h) ? 43 : 1;
}

void test_section_inheritance(void *section) {
    uintptr_t h = (uintptr_t)section;
    unsigned flags;
    if (!h || h > INT32_MAX || !GetHandleInformation(h, &flags) || flags != 1 ||
        GetHandleInformation(0x100000001ull, &flags) || GetLastError() != 6)
        ExitProcess(240);
    for (unsigned pass = 0; pass < 3; ++pass) {
        static Unit line[] = L"\"/system/bin/hello.exe\" M:AAAAAAAAAAAAAAAA";
        unsigned end = sizeof line / sizeof *line - 1;
        for (unsigned i = 0; i < 16; ++i)
            line[end - 1 - i] = 'A' + ((h >> (i * 4)) & 15);
        union { uintptr_t handles[13]; unsigned words[26]; } startup;
        for (unsigned i = 0; i < 13; ++i) startup.handles[i] = 0;
        startup.words[0] = sizeof startup;
        ChildInfo child;
        unsigned status;
        if (pass == 0) {
            // Console identity must not grant the child the inheritable section.
            startup.words[15] = 0x100;
            startup.handles[10] = (uintptr_t)-10;
            startup.handles[11] = (uintptr_t)-11;
            startup.handles[12] = (uintptr_t)-11;
            // The wrong constant for standard error is no reason to fail, and
            // the child still must not see the section.
            if (!CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child) ||
                WaitForSingleObject(child.process, 5000) || !GetExitCodeProcess(child.process, &status) ||
                status != 42 || !CloseHandle(child.process) || !CloseHandle(child.thread))
                ExitProcess(2422);
            startup.handles[12] = (uintptr_t)-12;
        }
        if ((pass == 2 && !SetHandleInformation(h, 1, 0)) ||
            !CreateProcessW(NULL, line, NULL, NULL, pass != 0, 0, NULL, NULL, &startup, &child) ||
            WaitForSingleObject(child.process, 10000) || !GetExitCodeProcess(child.process, &status) ||
            status != (pass == 1 ? 43 : 42) || !CloseHandle(child.process) || !CloseHandle(child.thread))
            ExitProcess(241 + pass);
    }
}

static void test_child_job(void) {
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    uintptr_t (*create)(void *, const Unit *) = GetProcAddress(base, "CreateJobObjectW");
    int (*query)(uintptr_t, unsigned, void *, unsigned, unsigned *) =
        GetProcAddress(base, "QueryInformationJobObject");
    int (*set)(uintptr_t, unsigned, const void *, unsigned) = GetProcAddress(base, "SetInformationJobObject");
    int (*assign)(uintptr_t, uintptr_t) = GetProcAddress(base, "AssignProcessToJobObject");
    if (!create || !query || !set || !assign) ExitProcess(3250);
    uintptr_t port = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 1);
    uintptr_t job = create(NULL, NULL), bind[] = {0x1122334455667788ull, port};
    unsigned limits[36], size = 0;
    if (!job || !port || query(job, 9, limits, 8, NULL) ||
        !query(job, 9, limits, sizeof limits, &size) || size != sizeof limits || limits[4])
        ExitProcess(3251);
    limits[4] = 0x200; // JOB_OBJECT_LIMIT_JOB_MEMORY
    if (set(job, 9, limits, sizeof limits) || GetLastError() != 50) ExitProcess(3252);
    // The current process (-1) may join its own job. windows_job_limits.c
    // checks that case. Use a null handle for the negative test here.
    limits[4] = 0x800;
    if (!set(job, 9, limits, sizeof limits) || !query(job, 9, limits, sizeof limits, NULL) ||
        limits[4] != 0x800 || !set(job, 7, bind, sizeof bind) || set(job, 7, bind, sizeof bind) ||
        assign(job, 0)) ExitProcess(3253);
    static Unit cmd[] = L"\"/system/bin/i386.exe\" J";
    static uintptr_t startup[13] = {sizeof startup};
    ChildInfo child;
    if (!CreateProcessW(NULL, cmd, NULL, NULL, 0, 0, NULL, NULL, startup, &child) ||
        assign(job, child.thread) || !assign(job, child.process) || assign(job, child.process) ||
        !CloseHandle(child.process) || !CloseHandle(child.thread)) ExitProcess(3254);
    static const unsigned expected[] = {6, 7, 4};
    for (unsigned i = 0; i < 3; ++i) {
        unsigned bytes;
        uintptr_t key, pid;
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &pid, 5000) ||
            bytes != expected[i] || key != bind[0] || pid != (i == 2 ? 0 : child.pid))
            ExitProcess(3255 + i);
    }
    if (!CloseHandle(job) || query(job, 9, limits, sizeof limits, NULL) ||
        GetLastError() != 6 || CloseHandle(job) || !CloseHandle(port)) ExitProcess(3258);
    int (*terminate)(uintptr_t, unsigned) = GetProcAddress(base, "TerminateJobObject");
    if (!terminate) ExitProcess(3259);
    // Exercise both termination paths while a newly dispatched PE child
    // may still be entering its trampoline on another CPU.
#ifdef WXE_JOB_STRESS
    enum { JOB_TRIALS = 60 };
#else
    enum { JOB_TRIALS = 8 };
#endif
    for (unsigned trial = 0; trial < JOB_TRIALS; ++trial) {
        unsigned explicit_exit = trial & 1;
        job = create(NULL, NULL);
        limits[4] = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if (!job || !set(job, 9, limits, sizeof limits) ||
            !CreateProcessW(NULL, cmd, NULL, NULL, 0, 0, NULL, NULL, startup, &child) ||
            !assign(job, child.process) || !CloseHandle(child.thread) ||
            (explicit_exit && !terminate(job, 0x12345678)) || !CloseHandle(job))
            ExitProcess(3260 + explicit_exit);
        unsigned status;
        if (WaitForSingleObject(child.process, 3000) || !GetExitCodeProcess(child.process, &status) ||
            status != (explicit_exit ? 0x12345678u : 0u) || !CloseHandle(child.process))
            ExitProcess(3262 + explicit_exit);
    }
}

static void test_children(void) {
    test_child_job();
    OutputDebugStringA("WXE64_DEBUG_A\n");
    OutputDebugStringW(L"WXE64_DEBUG_W_\u03a9\n");
    if (!test_shell_launch()) ExitProcess(233);
    // This is the same PE32 pipe child used by the i386 regression.
    static Unit line[] = L"\"/system/bin/i386.exe\" p";
    union { uintptr_t handles[13]; unsigned words[26]; } startup;
    for (unsigned i = 0; i < 13; ++i) startup.handles[i] = 0;
    SecurityAttributes sa = {sizeof sa, NULL, 1};
    ChildInfo child;
    uintptr_t r, w;
    if (GetPriorityClass(GetCurrentProcess()) != 0x20 ||
        GetPriorityClass(0xffffffff) || GetLastError() != 6 ||
        CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child) ||
        GetLastError() != 87 || !CreatePipe(&r, &w, &sa, 0) || !SetHandleInformation(r, 1, 0))
        ExitProcess(223);
    startup.words[0] = sizeof(startup);
    startup.words[15] = 0x100;
    startup.handles[10] = (uintptr_t)-10;
    startup.handles[11] = startup.handles[12] = w;
    // Standard handles that the child does not inherit do not stop it. What
    // it writes is lost and must not reach the pipe, which is read below. The
    // child returns 44 because it finds no pipe in its standard handles.
    unsigned quiet;
    if (!CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child) ||
        WaitForSingleObject(child.process, 5000) || !GetExitCodeProcess(child.process, &quiet) ||
        quiet != 44 || !CloseHandle(child.process) || !CloseHandle(child.thread) ||
        !CreateProcessW(NULL, line, NULL, NULL, 1, 0x08000020,
                                                NULL, NULL, &startup, &child) ||
        !CloseHandle(w) || !child.pid || child.pid != child.tid ||
        child.process == child.thread)
        ExitProcess(224);
    unsigned status, session, mine;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &mine) ||
        !ProcessIdToSessionId(child.pid, &session) || session != mine ||
        GetPriorityClass(child.process) != 0x20 || GetPriorityClass(child.thread) ||
        WaitForSingleObject(child.thread, 5000) || WaitForSingleObject(child.process, 0) ||
        !GetExitCodeProcess(child.process, &status) || status != 43 ||
        !CloseHandle(child.process) || GetExitCodeProcess(child.process, &status) ||
        GetLastError() != 6 || !CloseHandle(child.thread) || CloseHandle(child.thread))
        ExitProcess(225);
    char data[8];
    if (!ReadFile(r, data, sizeof data, &status, NULL) || status != 6 || !CloseHandle(r))
        ExitProcess(226);
    for (unsigned i = 0; i < status; ++i)
        if (data[i] != "outerr"[i]) ExitProcess(226);
    static Unit atoms[] = L"\"/system/bin/i386.exe\" k";
    static uintptr_t plain[13] = {sizeof plain};
    if (!atom_cross(ATOM_CREATE) ||
        !CreateProcessW(NULL, atoms, NULL, NULL, 0, 0, NULL, NULL, plain, &child) ||
        WaitForSingleObject(child.process, 10000) || !GetExitCodeProcess(child.process, &status) ||
        status != 80 || !CloseHandle(child.process) || !CloseHandle(child.thread) || !atom_cross(ATOM_RELEASE))
        ExitProcess(214);
}

static int launch_i386_probe(Unit *command) {
    static uintptr_t startup[13] = {sizeof startup};
    ChildInfo child;
    unsigned status;
    return CreateProcessW(NULL, command, NULL, NULL, 0, 0, NULL, NULL, startup, &child) &&
           !WaitForSingleObject(child.process, 10000) &&
           GetExitCodeProcess(child.process, &status) && status == 80 &&
           CloseHandle(child.process) && CloseHandle(child.thread);
}

static int launch_semaphore_child(void) {
    static Unit command[] = L"\"/system/bin/i386.exe\" x";
    return launch_i386_probe(command);
}

// The real 32-bit process calls back into the registered 64-bit server.
static int launch_ndr_child(void) {
    static Unit command[] = L"\"/system/bin/i386.exe\" j";
    return launch_i386_probe(command);
}

// Observe shutdown behavior from another address space.
static int test_exit_children(void) {
    static Unit normal[] = L"\"/system/bin/hello.exe\" crt";
    static Unit immediate[] = L"\"/system/bin/hello.exe\" fast";
    static uintptr_t startup[13] = {sizeof startup};
    for (unsigned i = 0; i < 2; ++i) {
        ChildInfo child;
        unsigned status;
        uintptr_t self = UINTPTR_MAX, copy, thread, ignored;
        unsigned (*id)(uintptr_t) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetProcessId");
        if (!id || !CreateProcessW(NULL, i ? immediate : normal, NULL, NULL, 0, 0, NULL, NULL, startup, &child) ||
            !DuplicateHandle(self, child.process, self, &copy, 0, 0, 2) ||
            id(copy) != child.pid || !CloseHandle(child.process) ||
            DuplicateHandle(self, child.process, self, &ignored, 0, 0, 2) || GetLastError() != 6 ||
#ifdef _WIN64
            // A running process accepts handles, an ended one refuses them.
            (!DuplicateHandle(self, copy, copy, &ignored, 0, 0, 2) && GetLastError() != 5 &&
             GetLastError() != 6) ||
#else
            DuplicateHandle(self, copy, copy, &ignored, 0, 0, 2) || GetLastError() != 50 ||
#endif
            !DuplicateHandle(self, child.thread, self, &thread, 0, 0, 3) ||
            CloseHandle(child.thread) || WaitForSingleObject(thread, 10000) ||
            WaitForSingleObject(copy, 10000) || !GetExitCodeProcess(copy, &status) ||
            status != 88 + i || !CloseHandle(copy) || !CloseHandle(thread))
            return 0;
    }
    return 1;
}
