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

static void test_pipes(void) {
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
    if (h <= UINT32_MAX || !GetHandleInformation(h, &flags) || flags != 1 ||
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
            if (CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child) ||
                GetLastError() != 50)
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
    limits[4] = 0x100;
    if (set(job, 9, limits, sizeof limits) || GetLastError() != 50) ExitProcess(3252);
    limits[4] = 0x800;
    if (!set(job, 9, limits, sizeof limits) || !query(job, 9, limits, sizeof limits, NULL) ||
        limits[4] != 0x800 || !set(job, 7, bind, sizeof bind) || set(job, 7, bind, sizeof bind) ||
        assign(job, UINTPTR_MAX)) ExitProcess(3253);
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
    for (unsigned trial = 0; trial < 8; ++trial) {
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
    if (CreateProcessW(NULL, line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child) ||
        GetLastError() != 50 || !CreateProcessW(NULL, line, NULL, NULL, 1, 0x08000020,
                                                NULL, NULL, &startup, &child) ||
        !CloseHandle(w) || !child.pid || child.pid != child.tid ||
        child.process == child.thread || child.process <= UINT32_MAX)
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
        if (!CreateProcessW(NULL, i ? immediate : normal, NULL, NULL, 0, 0, NULL, NULL, startup, &child) ||
            WaitForSingleObject(child.process, 10000) || !GetExitCodeProcess(child.process, &status) ||
            status != 88 + i || !CloseHandle(child.process) || !CloseHandle(child.thread))
            return 0;
    }
    return 1;
}
