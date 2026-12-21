// A PE and an adjacent DLL, both with static TLS. The EXE callback must see
// the DLL callback and DllMain effects before the EXE entry point runs.
typedef unsigned U32;
typedef void *Handle;
typedef void (*Callback)(Handle, U32, void *);
#define IMPORT __declspec(dllimport)

IMPORT Handle LoadLibraryA(const char *);
IMPORT void *GetProcAddress(Handle, const char *);
IMPORT U32 GetModuleFileNameA(Handle, char *, U32);
IMPORT Handle CreateEventW(void *, int, int, void *);
IMPORT int SetEvent(Handle);
IMPORT int ResetEvent(Handle);
IMPORT U32 WaitForSingleObject(Handle, U32);
IMPORT int DuplicateHandle(Handle, Handle, Handle, Handle *, U32, int, U32);
IMPORT int CloseHandle(Handle);
IMPORT Handle GetProcessHeap(void);
IMPORT void *HeapAlloc(Handle, U32, unsigned long long);
IMPORT int HeapFree(Handle, U32, void *);
IMPORT U32 FlsAlloc(void (*)(void *));
IMPORT int FlsSetValue(U32, void *);
IMPORT void *FlsGetValue(U32);
IMPORT int FlsFree(U32);
IMPORT Handle CreateMutexW(void *, int, const unsigned short *);
IMPORT int ReleaseMutex(Handle);
IMPORT Handle CreateSemaphoreW(void *, int, int, void *);
IMPORT int ReleaseSemaphore(Handle, int, int *);
IMPORT U32 TlsAlloc(void);
IMPORT void *TlsGetValue(U32);
IMPORT int TlsSetValue(U32, void *);
IMPORT int TlsFree(U32);
IMPORT Handle CreateThread(void *, unsigned long long, U32 (*)(void *), void *, U32, U32 *);
IMPORT U32 ResumeThread(Handle);
IMPORT int GetExitCodeThread(Handle, U32 *);
IMPORT int GetThreadPriority(Handle);
IMPORT int SetThreadPriority(Handle, int);
IMPORT void InitializeCriticalSection(void *);
IMPORT void EnterCriticalSection(void *);
IMPORT int TryEnterCriticalSection(void *);
IMPORT void LeaveCriticalSection(void *);
IMPORT void DeleteCriticalSection(void *);
IMPORT void AcquireSRWLockExclusive(void *);
IMPORT int TryAcquireSRWLockExclusive(void *);
IMPORT void ReleaseSRWLockExclusive(void *);
IMPORT void AcquireSRWLockShared(void *);
IMPORT void ReleaseSRWLockShared(void *);
IMPORT int SleepConditionVariableSRW(void *, void *, U32, U32);
IMPORT void WakeConditionVariable(void *);
IMPORT U32 GetLastError(void);
IMPORT U32 GetCurrentThreadId(void);
IMPORT U32 GetCurrentProcessId(void);
IMPORT __declspec(noreturn) void ExitProcess(U32);

static U32 slot = ~0u;
static const U32 initial = 0x1234;
static U32 stage;
static void attach(Handle module, U32 reason, void *reserved);
static const Callback callbacks[] = {attach, 0};

const struct {
    const U32 *start, *end;
    U32 *index;
    const Callback *callbacks;
    U32 zero_fill, flags;
} _tls_used = {&initial, &initial + 1, &slot, callbacks, sizeof(U32), 0};

static U32 *data(void) {
    U32 **slots;
    __asm__("movq %%gs:0x58, %0" : "=r"(slots));
#ifdef LIBRARY
    return slots[slot];
#else
    // Optimized Win64 executables may address the first slot directly,
    // including before main and from a newly created worker thread.
    return slots[0];
#endif
}

#ifdef LIBRARY
__declspec(dllexport) int dll_ready(void) {
    return stage == 2 && data() && data()[0] == 0x1235 && data()[1] == 42;
}

__declspec(dllexport) int claim_template(U32 marker) {
    U32 *p = data();
    if (!p || p[0] != initial || p[1])
        return 0;
    p[1] = marker;
    return 1;
}

// This module refuses process attach. No future thread may call it.
int reject(Handle module, U32 reason, void *reserved) {
    if (reason != 1 || stage != 1 || !data() || data()[1] != 42)
        ExitProcess(61);
    return 0;
}

#ifdef PLUGIN
IMPORT U32 dependency_ready(void);
#endif
int dllmain(Handle module, U32 reason, void *reserved) {
    if (reason == 1) {
#ifdef PLUGIN
        if (!dependency_ready())
            return 0;
#endif
        char path[260];
        U32 len = GetModuleFileNameA(module, path, sizeof(path));
        if (stage != 1 || len < 5 || len >= sizeof(path) || path[len] || path[len - 4] != '.')
            return 0;
        stage = 2;
    }
    return 1;
}
#else
IMPORT int dll_ready(void);
static U32 dynamic_slot, pid, tid;
static volatile int detached;
IMPORT void ExitThread(U32);
IMPORT void _endthreadex(U32);

static U32 explicit_exit(void *crt) {
    if (data()[1] != 25)
        return 2;
    data()[1] = 66;
    if (crt)
        _endthreadex(0);
    else
        ExitThread(0);
    return 3;
}

static int (*plugin_ready)(void);
static int (*claim_template)(U32);
static Handle plugin;

static U32 load_plugin(void *unused) {
    if (LoadLibraryA("reject.dll") || GetLastError() != 1114)
        return 4;
    if (LoadLibraryA("blocked.dll") || GetLastError() != 1114)
        return 5;
    plugin = LoadLibraryA("plugin.dll");
    if (!plugin)
        return 1;
    plugin_ready = (int (*)(void))GetProcAddress(plugin, "dll_ready");
    claim_template = (int (*)(U32))GetProcAddress(plugin, "claim_template");
    return plugin_ready && plugin_ready() && claim_template ? 0 : 2;
}

static U32 check_existing(void *unused) {
    return claim_template(65) ? 0 : 3;
}

static int completed(Handle thread) {
    U32 code;
    return thread && !WaitForSingleObject(thread, 5000) &&
           GetExitCodeThread(thread, &code) && !code && CloseHandle(thread);
}
static unsigned long long lock, changed, section[5];
static volatile int signaled;
static U32 fiber;
static volatile int destructors;
static void dispose(void *value) {
    if (value == &slot) destructors |= 1;
    if (value == &stage) destructors |= 2;
}

static void sync_objects(void) {
    const unsigned short name[] = {'w', 'x', 'e', 't', 'e', 's', 't', 0};
    Handle m1 = CreateMutexW(0, 1, name);
    Handle m2 = CreateMutexW(0, 0, name);
    if (!m1 || !m2 || GetLastError() != 183 || WaitForSingleObject(m2, 0)
        || !ReleaseMutex(m1) || !ReleaseMutex(m2) || ReleaseMutex(m1)
        || !CloseHandle(m1) || !CloseHandle(m2))
        ExitProcess(30);
    Handle sem = CreateSemaphoreW(0, 0, 2, 0);
    int previous = -1;
    if (!sem || WaitForSingleObject(sem, 0) != 258
        || !ReleaseSemaphore(sem, 2, &previous) || previous || ReleaseSemaphore(sem, 1, 0)
        || WaitForSingleObject(sem, 0) || WaitForSingleObject(sem, 0)
        || WaitForSingleObject(sem, 0) != 258 || !CloseHandle(sem))
        ExitProcess(31);
}

static U32 worker(void *arg) {
    if (TryEnterCriticalSection(section))
        return 24;
    AcquireSRWLockExclusive(&lock);
    signaled = 1;
    WakeConditionVariable(&changed);
    ReleaseSRWLockExclusive(&lock);
    if (arg != &slot || GetCurrentThreadId() != tid || GetCurrentProcessId() != pid
        || GetThreadPriority((Handle)-2) != -1)
        return 21;
    if (TlsGetValue(dynamic_slot) || !TlsSetValue(dynamic_slot, &stage)
        || TlsGetValue(dynamic_slot) != &stage)
        return 22;
    if (data()[1] != 25 || !dll_ready() || !plugin_ready())
        return 23;
    if (FlsGetValue(fiber) || !FlsSetValue(fiber, &stage) || FlsGetValue(fiber) != &stage)
        return 32;
    data()[1] = 66;
    return 57;
}

void mainCRTStartup(void) {
    if (stage != 1 || !dll_ready() || data()[1] != 24)
        ExitProcess(10);
    // adjacent.dll is linked 1 MiB above the start of the high mmap arena.
    // A 2 MiB heap allocation must skip its image, even after freeing it.
    Handle heap = GetProcessHeap();
    void *block = HeapAlloc(heap, 0, 2 * 1024 * 1024);
    if (!block || !HeapFree(heap, 0, block) || !dll_ready())
        ExitProcess(20);
    U32 a = TlsAlloc(), b = TlsAlloc();
    if (a == ~0u || b == ~0u || a == b || TlsGetValue(a) || !TlsSetValue(a, &slot)
        || TlsGetValue(a) != &slot || TlsGetValue(b) || !TlsFree(a) || !TlsFree(b))
        ExitProcess(11);
    // Recycle a slot which still has a previous read in this thread.
    if (TlsGetValue(a) || GetLastError() != 87 || TlsAlloc() != a ||
        TlsGetValue(a) || GetLastError() || !TlsSetValue(a, &stage) ||
        TlsGetValue(a) != &stage || TlsGetValue(a) != &stage ||
        !TlsSetValue(a, 0) || TlsGetValue(a) || GetLastError() || !TlsFree(a))
        ExitProcess(44);
    Handle event = CreateEventW(0, 0, 0, 0), copy = 0;
    if (!event || WaitForSingleObject(event, 0) != 258
        || !DuplicateHandle((Handle)-1, event, (Handle)-1, &copy, 0, 0, 2)
        || !SetEvent(event) || !CloseHandle(event) || WaitForSingleObject(copy, 0)
        || WaitForSingleObject(copy, 0) != 258 || !CloseHandle(copy))
        ExitProcess(12);
    event = CreateEventW(0, 1, 1, 0);
    if (!event || WaitForSingleObject(event, 0) || WaitForSingleObject(event, 0)
        || !ResetEvent(event) || WaitForSingleObject(event, 0) != 258 || !CloseHandle(event))
        ExitProcess(13);
    // Load on a worker. Existing threads get their own initial template
    // without retroactive DLL_THREAD_ATTACH notifications. A later worker
    // still receives both the TLS callback and the DLL entry point.
    Handle existing = CreateThread(0, 0, check_existing, 0, 4, 0);
    if (!existing || !completed(CreateThread(0, 0, load_plugin, 0, 0, 0)) ||
        LoadLibraryA("plugin.dll") != plugin)
        ExitProcess(14);
    if (!claim_template(64) || ResumeThread(existing) != 1 || !completed(existing) ||
        !dll_ready() || data()[1] != 24)
        ExitProcess(15);
    sync_objects();
    fiber = FlsAlloc(dispose);
    if (fiber == ~0u || !FlsSetValue(fiber, &slot))
        ExitProcess(33);
    dynamic_slot = TlsAlloc();
    pid = GetCurrentProcessId();
    if (dynamic_slot == ~0u || !TlsSetValue(dynamic_slot, &slot))
        ExitProcess(16);
    Handle thread = CreateThread(0, 0, worker, &slot, 4, &tid);
    InitializeCriticalSection(section);
    EnterCriticalSection(section);
    if (!TryEnterCriticalSection(section))
        ExitProcess(25);
    LeaveCriticalSection(section);
    AcquireSRWLockShared(&lock);
    if (TryAcquireSRWLockExclusive(&lock))
        ExitProcess(26);
    ReleaseSRWLockShared(&lock);
    AcquireSRWLockExclusive(&lock);
    if (SleepConditionVariableSRW(&changed, &lock, 0, 0) || GetLastError() != 1460)
        ExitProcess(27);
    U32 code = 0;
    if (!thread || !tid || tid == GetCurrentThreadId() || WaitForSingleObject(thread, 0) != 258
        || !GetExitCodeThread(thread, &code) || code != 259 || GetThreadPriority(thread) != 0
        || !SetThreadPriority(thread, -1) || ResumeThread(thread) != 1)
        ExitProcess(17);
    if (!SleepConditionVariableSRW(&changed, &lock, 5000, 0) || !signaled)
        ExitProcess(28);
    ReleaseSRWLockExclusive(&lock);
    LeaveCriticalSection(section);
    DeleteCriticalSection(section);
    if (WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code)
        || !CloseHandle(thread))
        ExitProcess(18);
    if (code != 57)
        ExitProcess(code);
    if (!detached || data()[1] != 24 || TlsGetValue(dynamic_slot) != &slot || !TlsFree(dynamic_slot))
        ExitProcess(19);
    if (destructors != 2 || FlsGetValue(fiber) != &slot || !FlsFree(fiber) || destructors != 3)
        ExitProcess(34);
    for (int crt = 0; crt < 2; crt++) {
        detached = 0;
        if (!completed(CreateThread(0, 0, explicit_exit, crt ? &slot : 0, 0, 0)) ||
            detached != 1)
            ExitProcess(35 + crt);
    }
    ExitProcess(43);
}
#endif

static void attach(Handle module, U32 reason, void *reserved) {
#ifndef LIBRARY
    if (slot != 0)
        ExitProcess(60);
    if (reason == 3 && data()[1] == 66)
        detached++;
#endif
    if ((reason != 1 && reason != 2) || slot == ~0u || !data() || data()[0] != initial || data()[1])
        return;
#ifdef LIBRARY
    data()[0]++;
    data()[1] = 42;
#else
    if (!dll_ready())
        return;
    data()[1] = reason == 1 ? 24 : 25;
#endif
    if (reason == 1)
        stage = 1;
}
