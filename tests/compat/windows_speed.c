// SPDX-License-Identifier: MIT
// Time per call of what every Windows program needs: memory, waiting, files,
// registry, libraries, threads and processes. Prints nanoseconds, the best of
// three rounds, since other work on the computer only ever adds to them.
// `windows_speed.exe NAME` ends with 0 at once, that is the child it starts.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U size; W *a, *b, *c; U d[8]; uint16_t e, f; void *g; H h[3]; } Startup;
typedef struct { H process, thread; U pid, tid; } Started;
API(int) QueryPerformanceCounter(int64_t *);
API(int) QueryPerformanceFrequency(int64_t *);
API(U) GetCurrentThreadId(void);
API(U) GetLastError(void);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) SetFilePointerEx(H, int64_t, int64_t *, U);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) DeleteFileW(const W *);
API(int) CloseHandle(H);
API(U) GetFileAttributesW(const W *);
API(H) FindFirstFileW(const W *, void *);
API(int) FindNextFileW(H, void *);
API(int) FindClose(H);
API(void *) VirtualAlloc(void *, uintptr_t, U, U);
API(int) VirtualFree(void *, uintptr_t, U);
API(int) VirtualProtect(void *, uintptr_t, U, U *);
API(H) GetProcessHeap(void);
API(void *) HeapAlloc(H, U, uintptr_t);
API(int) HeapFree(H, U, void *);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
API(H) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(H) CreateNamedPipeW(const W *, U, U, U, U, U, U, void *);
API(H) CreateIoCompletionPort(H, H, uintptr_t, U);
API(int) PostQueuedCompletionStatus(H, U, uintptr_t, void *);
API(int) GetQueuedCompletionStatus(H, U *, uintptr_t *, void **, U);
API(H) LoadLibraryW(const W *);
API(int) FreeLibrary(H);
API(H) GetModuleHandleW(const W *);
API(void *) GetProcAddress(H, const char *);
API(U) GetModuleFileNameW(H, W *, U);
API(const W *) GetCommandLineW(void);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Started *);
API(H) CreateFileMappingW(H, void *, U, U, U, const W *);
API(void *) MapViewOfFile(H, U, U, U, uintptr_t);
API(int) UnmapViewOfFile(const void *);
API(__declspec(noreturn) void) ExitProcess(U);
API(long) RegOpenKeyExW(H, const W *, U, U, H *);
API(long) RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API(long) RegCloseKey(H);
API(long) RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API(long) RegSetValueExW(H, const W *, U, U, const void *, U);
API(long) RegDeleteValueW(H, const W *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)

static int64_t frequency;
static int64_t now(void) {
    int64_t t;
    QueryPerformanceCounter(&t);
    return t;
}
static void report(const char *name, int64_t ticks, U count) {
    char line[64];
    U n = 0, bytes;
    uint64_t v = (uint64_t)(ticks * 1000000 / frequency * 1000 / count);
    while (name[n]) line[n] = name[n], ++n;
    while (n < 30) line[n++] = ' ';
    char digits[20];
    U d = 0;
    do digits[d++] = (char)('0' + v % 10); while (v /= 10);
    for (U pad = d; pad < 11; ++pad) line[n++] = ' ';
    while (d) line[n++] = digits[--d];
    line[n++] = '\r', line[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, n, &bytes, 0);
}
#define MEASURE(name, count, ...)                                              \
    do {                                                                       \
        int64_t best = INT64_MAX;                                              \
        for (U round = 0; round < 3; ++round) {                                \
            int64_t start = now();                                             \
            for (U i = 0; i < (count); ++i) { __VA_ARGS__; }                   \
            int64_t took = now() - start;                                      \
            if (took < best) best = took;                                      \
        }                                                                      \
        report(name, best, count);                                             \
    } while (0)

static H ping, pong;
static U rounds;
static U __stdcall answer(void *unused) {
    (void)unused;
    for (U i = 0; i < rounds; ++i) {
        WaitForSingleObject(ping, ~0u);
        SetEvent(pong);
    }
    return 0;
}
// Sends back what arrives on a pipe or at a port, until the other end is gone.
static U __stdcall echo(void *pipe) {
    char byte;
    U n;
    while (ReadFile((H)pipe, &byte, 1, &n, 0) && n) WriteFile((H)pipe, &byte, 1, &n, 0);
    return 0;
}
static H there, here;
static U __stdcall relay(void *unused) {
    (void)unused;
    U n;
    uintptr_t key;
    void *record;
    while (GetQueuedCompletionStatus(there, &n, &key, &record, ~0u) && key) PostQueuedCompletionStatus(here, n, key, record);
    return 0;
}
static U __stdcall nothing(void *unused) {
    (void)unused;
    return 0;
}
static char data[1 << 20], found[1024];
static W self[300];
static const W file[] = L"C:\\Windows\\Temp\\wxespeed.tmp";
static const W lib[] = L"C:\\Windows\\System32\\version.dll";

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    U length = 0;
    while (line[length]) ++length;
    if (length > 6 && line[length - 1] == 'd' && line[length - 5] == 'c' && line[length - 6] == ' ') ExitProcess(0);
    QueryPerformanceFrequency(&frequency);
    H h, key, heap = GetProcessHeap();
    U n, old;

    MEASURE("clock", 100000, now());
    MEASURE("thread id", 100000, GetCurrentThreadId());
    MEASURE("heap 64 bytes", 100000, HeapFree(heap, 0, HeapAlloc(heap, 0, 64)));
    MEASURE("heap 100 KiB", 2000, HeapFree(heap, 0, HeapAlloc(heap, 0, 100 << 10)));
    MEASURE("reserve, commit, free 64 KiB", 5000,
            void *p = VirtualAlloc(0, 65536, 0x3000, 4); CHECK(p); VirtualFree(p, 0, 0x8000));
    MEASURE("first touch of a page", 16384, static volatile char *p;
            if (!i) { if (p) VirtualFree((void *)p, 0, 0x8000); p = VirtualAlloc(0, 64 << 20, 0x3000, 4); CHECK(p); }
            p[(uintptr_t)i << 12] = 1);
    void *page = VirtualAlloc(0, 4096, 0x3000, 4);
    MEASURE("protect a page", 20000, VirtualProtect(page, 4096, i & 1 ? 4 : 2, &old));

    ping = CreateEventW(0, 0, 0, 0), pong = CreateEventW(0, 0, 0, 0);
    MEASURE("set and take an event", 50000, SetEvent(ping); WaitForSingleObject(ping, 0));
    rounds = 3 * 5000;
    H other = CreateThread(0, 0, answer, 0, 0, 0);
    MEASURE("event to a thread and back", 5000, SetEvent(ping); WaitForSingleObject(pong, ~0u));
    WaitForSingleObject(other, ~0u);
    static const W pipe[] = L"\\\\.\\pipe\\wxe-speed";
    char byte = 1;
    uintptr_t id;
    void *record;
    for (U overlapped = 0; overlapped < 2; ++overlapped) {
        H server = CreateNamedPipeW(pipe, 3 | overlapped << 30, 0, 1, 4096, 4096, 0, 0);
        CHECK(server != UINTPTR_MAX);
        h = CreateFileW(pipe, 0xc0000000, 0, 0, 3, 0, 0);
        CHECK(h != UINTPTR_MAX);
        other = CreateThread(0, 0, echo, (void *)h, 0, 0);
        if (!overlapped) {
            MEASURE("pipe to a thread and back", 1000, CHECK(WriteFile(server, &byte, 1, &n, 0) && ReadFile(server, &byte, 1, &n, 0)));
        } else {
            uintptr_t in[4] = {0}, out[4] = {0};
            H port = CreateIoCompletionPort(server, 0, 7, 0);
            CHECK(port);
            MEASURE("overlapped pipe with a port", 1000, ReadFile(server, &byte, 1, 0, in);
                    CHECK(WriteFile(server, &byte, 1, 0, out) || GetLastError() == 997);
                    CHECK(GetQueuedCompletionStatus(port, &n, &id, &record, 5000) && id == 7);
                    CHECK(GetQueuedCompletionStatus(port, &n, &id, &record, 5000) && id == 7));
            CloseHandle(port);
        }
        CloseHandle(server);
        WaitForSingleObject(other, ~0u);
        CloseHandle(h);
    }
    there = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 0), here = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 0);
    other = CreateThread(0, 0, relay, 0, 0, 0);
    MEASURE("port to a thread and back", 1000, PostQueuedCompletionStatus(there, 1, 1, 0);
            CHECK(GetQueuedCompletionStatus(here, &n, &id, &record, 5000)));
    PostQueuedCompletionStatus(there, 0, 0, 0);
    WaitForSingleObject(other, ~0u);
    MEASURE("start and end a thread", 500, h = CreateThread(0, 0, nothing, 0, 0, 0); CHECK(h);
            WaitForSingleObject(h, ~0u); CloseHandle(h));

    h = CreateFileW(file, 0xc0000000, 7, 0, 2, 0, 0);
    CHECK(h != UINTPTR_MAX);
    CHECK(WriteFile(h, data, sizeof data, &n, 0));
    MEASURE("read 4 KiB again", 20000, SetFilePointerEx(h, (i & 255) << 12, 0, 0); ReadFile(h, data, 4096, &n, 0));
    MEASURE("read 1 MiB again", 100, SetFilePointerEx(h, 0, 0, 0); ReadFile(h, data, sizeof data, &n, 0));
    MEASURE("write 100 bytes", 5000, SetFilePointerEx(h, i * 100, 0, 0); WriteFile(h, data, 100, &n, 0));
    MEASURE("map 1 MiB and read it", 500, H m = CreateFileMappingW(h, 0, 2, 0, 0, 0); CHECK(m);
            volatile const char *p = MapViewOfFile(m, 4, 0, 0, 0); CHECK(p);
            for (U at = 0; at < sizeof data; at += 4096) (void)p[at];
            UnmapViewOfFile((const void *)p); CloseHandle(m));
    CloseHandle(h);
    MEASURE("open and close a file", 5000, h = CreateFileW(file, 0x80000000, 7, 0, 3, 0, 0);
            CHECK(h != UINTPTR_MAX); CloseHandle(h));
    MEASURE("attributes of a file", 5000, CHECK(GetFileAttributesW(file) != ~0u));
    MEASURE("attributes of a missing file", 5000, CHECK(GetFileAttributesW(L"C:\\Windows\\System32\\missing.xyz") == ~0u));
    MEASURE("list System32", 5, h = FindFirstFileW(L"C:\\Windows\\System32\\*", found); CHECK(h != UINTPTR_MAX);
            while (FindNextFileW(h, found)) {} FindClose(h));
    DeleteFileW(file);

    const H machine = (H)(intptr_t)(int32_t)0x80000002;
    const W *path = L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    MEASURE("open and close a key", 10000, CHECK(!RegOpenKeyExW(machine, path, 0, 0x20019, &key)); RegCloseKey(key));
    CHECK(!RegOpenKeyExW(machine, path, 0, 0x20019, &key));
    MEASURE("read a value", 10000, n = sizeof data; CHECK(!RegQueryValueExW(key, L"CurrentBuild", 0, 0, data, &n)));
    MEASURE("read a missing value", 10000, n = sizeof data;
            CHECK(RegQueryValueExW(key, L"Missing", 0, 0, data, &n) == 2));
    H own;
    CHECK(!RegCreateKeyExW((H)(intptr_t)(int32_t)0x80000001, L"Software\\anyOS speed", 0, 0, 1, 0xf003f, 0, &own, 0));
    CHECK(!RegSetValueExW(own, L"Value", 0, 1, L"text", 10));
    MEASURE("read a stored value", 10000, n = sizeof data; CHECK(!RegQueryValueExW(own, L"Value", 0, 0, data, &n)));
    CHECK(!RegDeleteValueW(own, L"Value"));
    RegCloseKey(own);
    MEASURE("open a missing key", 10000, H k; CHECK(RegOpenKeyExW(machine, L"SOFTWARE\\Missing\\Key", 0, 0x20019, &k)));

    MEASURE("find a loaded library", 20000, CHECK(GetModuleHandleW(L"kernel32.dll")));
    H kernel = GetModuleHandleW(L"kernel32.dll");
    MEASURE("find a function", 50000, CHECK(GetProcAddress(kernel, "WaitForSingleObject")));
    MEASURE("load and free a library", 200, h = LoadLibraryW(lib); CHECK(h); FreeLibrary(h));

    n = GetModuleFileNameW(0, self, 280);
    static const W tail[] = L" child";
    static W command[300];
    for (U i = 0; i <= n; ++i) command[i] = self[i];
    for (U i = 0; i < 7; ++i) command[n + i] = tail[i];
    static Startup startup = {.size = sizeof startup};
    MEASURE("start and end a program", 10, Started s; CHECK(CreateProcessW(self, command, 0, 0, 0, 0, 0, 0, &startup, &s));
            WaitForSingleObject(s.process, ~0u); CloseHandle(s.process); CloseHandle(s.thread));
    ExitProcess(0);
}
