// SPDX-License-Identifier: MIT
// Freestanding ARM64 PE. Exercise the guest DLLs without a CRT startup stub.
typedef unsigned int DWORD;
typedef unsigned short WCHAR;
typedef unsigned long long SIZE_T;
typedef void *HANDLE;

#define IMPORT __declspec(dllimport)
IMPORT int __getmainargs(int *, char ***, char ***, int, int *);
IMPORT int printf(const char *, ...);
IMPORT WCHAR *GetCommandLineW(void);
IMPORT WCHAR *GetEnvironmentStringsW(void);
IMPORT int FreeEnvironmentStringsW(WCHAR *);
IMPORT DWORD GetEnvironmentVariableW(const WCHAR *, WCHAR *, DWORD);
IMPORT DWORD GetCurrentProcessId(void);
IMPORT HANDLE GetProcessHeap(void);
IMPORT void *HeapAlloc(HANDLE, DWORD, SIZE_T);
IMPORT int HeapFree(HANDLE, DWORD, void *);
IMPORT HANDLE CreateFileW(const WCHAR *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
IMPORT int WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
IMPORT int ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
IMPORT int DeleteFileW(const WCHAR *);
IMPORT DWORD TlsAlloc(void);
IMPORT int TlsSetValue(DWORD, void *);
IMPORT void *TlsGetValue(DWORD);
IMPORT int TlsFree(DWORD);
IMPORT void AcquireSRWLockExclusive(void **);
IMPORT void ReleaseSRWLockExclusive(void **);
IMPORT int SleepConditionVariableSRW(void **, void **, DWORD, DWORD);
IMPORT void WakeAllConditionVariable(void **);
IMPORT HANDLE CreateThread(void *, SIZE_T, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

static int matches(const WCHAR *w, const char *s) {
    while (*w && *w == (unsigned char)*s) { w++; s++; }
    return !*w && !*s;
}

// Select an ordinary ASCII key/value pair from the actual environment.
// Skip drive pseudo-variables, empty values and non-ASCII conversions.
static int check_environment(WCHAR *block, char **env) {
    static WCHAR key[256], value[4096];
    for (WCHAR *p = block; *p;) {
        WCHAR *entry = p;
        DWORD split = 0;
        int ascii = 1;
        while (*p) {
            if (*p > 127) ascii = 0;
            if (*p == '=' && !split) split = (DWORD)(p - entry);
            p++;
        }
        p++;
        if (!ascii || *entry == '=' || !split || split >= 256 || !entry[split + 1])
            continue;
        DWORD length = (DWORD)(p - entry) - split - 2;
        if (length >= 4096) continue;
        for (DWORD i = 0; i < split; i++) key[i] = entry[i];
        key[split] = 0;
        if (GetEnvironmentVariableW(key, value, 4096) != length) return 0;
        for (DWORD i = 0; i <= length; i++)
            if (value[i] != entry[split + 1 + i]) return 0;
        for (; *env; env++)
            if (matches(entry, *env)) return 1;
        return 0;
    }
    return 0;
}

static void startup(void) {
    int argc = 0, mode = 0;
    char **argv = 0, **env = 0;
    if (__getmainargs(&argc, &argv, &env, 0, &mode) || argc < 1 || !argv ||
        !argv[0] || !argv[0][0] || argv[argc] || !env) ExitProcess(61);
    const WCHAR *line = GetCommandLineW();
    if (!line || !*line) ExitProcess(62);
    WCHAR *block = GetEnvironmentStringsW();
    if (!block) ExitProcess(63);
    int ok = check_environment(block, env);
    if (!FreeEnvironmentStringsW(block) || !ok) ExitProcess(64);
    if (printf("wxe-console argc=%d argv0=%s\n", argc, argv[0]) <= 0) ExitProcess(65);
}

static DWORD transfer(HANDLE file, const WCHAR *path, unsigned char *buf) {
    DWORD count = 0;
    int ok = WriteFile(file, buf, 257, &count, 0) && count == 257;
    if (!CloseHandle(file) || !ok) return 69;
    file = CreateFileW(path, 0x80000000, 0, 0, 3, 0x80, 0); // OPEN_EXISTING
    if (!file || file == (HANDLE)-1) return 70;
    count = 0;
    ok = ReadFile(file, buf + 257, 257, &count, 0) && count == 257;
    if (!CloseHandle(file) || !ok) return 71;
    for (DWORD i = 0; i < 257; i++)
        if (buf[i + 257] != (unsigned char)(i * 73 + 11)) return 72;
    return 42;
}

static DWORD file_roundtrip(unsigned char *buf) {
    static WCHAR path[] = L"C:\\test\\wxe-00000000.tmp";
    DWORD pid = GetCurrentProcessId();
    const DWORD start = sizeof(L"C:\\test\\wxe-") / sizeof(WCHAR) - 1;
    for (int i = 0; i < 8; i++) {
        path[start + i] = L"0123456789abcdef"[pid & 15];
        pid >>= 4;
    }
    HANDLE file = CreateFileW(path, 0x40000000, 0, 0, 1, 0x80, 0); // CREATE_NEW
    if (!file || file == (HANDLE)-1) return 68;
    DWORD rc = transfer(file, path, buf);
    return DeleteFileW(path) ? rc : 73;
}

static void heap_file(void) {
    HANDLE heap = GetProcessHeap();
    if (!heap) ExitProcess(66);
    unsigned char *buf = HeapAlloc(heap, 0, 514);
    if (!buf) ExitProcess(67);
    for (DWORD i = 0; i < 257; i++) {
        buf[i] = (unsigned char)(i * 73 + 11);
        buf[i + 257] = 0;
    }
    DWORD rc = file_roundtrip(buf);
    if (!HeapFree(heap, 0, buf)) ExitProcess(74);
    if (rc != 42) ExitProcess(rc);
}

enum { WORKERS = 4, ROUNDS = 100000 };
static DWORD slot, ready, counter, tokens[WORKERS];
static void *lock, *condition;

static DWORD worker(void *token) {
    int tls_ok = !TlsGetValue(slot) && TlsSetValue(slot, token);
    // The first three arrivals must sleep. The last publishes the start
    // under the same lock, after all four distinct TLS stores have run.
    AcquireSRWLockExclusive(&lock);
    if (++ready == WORKERS) WakeAllConditionVariable(&condition);
    while (ready != WORKERS) {
        if (!SleepConditionVariableSRW(&condition, &lock, 10000, 0)) {
            ReleaseSRWLockExclusive(&lock);
            return 81;
        }
    }
    ReleaseSRWLockExclusive(&lock);
    if (!tls_ok || TlsGetValue(slot) != token) return 82;
    for (DWORD i = 0; i < ROUNDS / WORKERS; i++) {
        AcquireSRWLockExclusive(&lock);
        counter++;
        ReleaseSRWLockExclusive(&lock);
    }
    return TlsGetValue(slot) == token ? 42 : 83;
}

void mainCRTStartup(void) {
    startup();
    heap_file();
    slot = TlsAlloc();
    if (slot == ~0u || !TlsSetValue(slot, &slot)) ExitProcess(75);
    HANDLE threads[WORKERS];
    for (DWORD i = 0; i < WORKERS; i++) {
        threads[i] = CreateThread(0, 0, worker, &tokens[i], 0, 0);
        if (!threads[i]) ExitProcess(76);
    }
    for (DWORD i = 0; i < WORKERS; i++) {
        DWORD code = 0;
        if (WaitForSingleObject(threads[i], 30000) ||
            !GetExitCodeThread(threads[i], &code) || !CloseHandle(threads[i]))
            ExitProcess(77);
        if (code != 42) ExitProcess(code ? code : 78);
    }
    if (TlsGetValue(slot) != &slot || !TlsFree(slot)) ExitProcess(79);
    if (counter != ROUNDS) ExitProcess(80);
    if (printf("wxe-console OK threads=%d rounds=%u\n", WORKERS, counter) <= 0)
        ExitProcess(84);
    ExitProcess(42);
}
