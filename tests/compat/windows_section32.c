// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API U CreateFileW(const W *, U, U, void *, U, U, U);
API int DeleteFileW(const W *);
API int CloseHandle(U);
API U GetLastError(void);
API int WriteFile(U, const void *, U, U *, void *);
API int ReadFile(U, void *, U, U *, void *);
API U SetFilePointer(U, int, int *, U);
API U CreateFileMappingW(U, void *, U, U, U, const W *);
API U *MapViewOfFile(U, U, U, U, U);
API int UnmapViewOfFile(const void *);
API int FlushViewOfFile(const void *, U);
API __declspec(noreturn) void ExitProcess(U);
API U GetCurrentProcessId(void);
API U GetErrorMode(void);
API U SetErrorMode(U);
API U GetProcessId(U);
API int DuplicateHandle(U, U, U, U *, U, int, U);
API int OpenProcessToken(U, U, U *);
API U CreateEventW(U *, int, int, const W *);
API U CreateMutexExW(U *, const W *, U, U);
API int SetEvent(U);
API int ReleaseMutex(U);
API const W *GetCommandLineW(void);
API U GetModuleFileNameW(U, W *, U);
API int GetHandleInformation(U, U *);
API int SetHandleInformation(U, U, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, U *, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);

static void check_inheritance(void) {
    // The child receives the published handle number as decimal text.
    for (const W *arg = GetCommandLineW(); *arg; ++arg) {
        if (*arg != ' ' || arg[1] != '#') continue;
        U h = 0, flags;
        for (arg += 2; *arg >= '0' && *arg <= '9'; ++arg)
            h = h * 10 + *arg - '0';
        U *view = MapViewOfFile(h, 2, 0, 0, 0);
        if (!view) {
            if (GetHandleInformation(h + 4, &flags))
                ExitProcess(45);
            ExitProcess(42);
        }
        if (!GetHandleInformation(h, &flags) || flags != 1 || !CloseHandle(h) ||
            MapViewOfFile(h - 4, 4, 0, 0, 0) || *view != 99)
            ExitProcess(43);
        if (!SetEvent(view[1]) || WaitForSingleObject(view[2], 0) != 258 ||
            !CloseHandle(view[1]) || !CloseHandle(view[2]))
            ExitProcess(46);
        if (GetErrorMode() != 0) ExitProcess(48);
        U code, token;
        if (GetProcessId(view[3]) != view[4] || view[4] == GetCurrentProcessId() ||
            !GetExitCodeProcess(view[3], &code) || code != 259 ||
            WaitForSingleObject(view[3], 0) != 258 ||
            // The same user may read the token of its other processes.
            !OpenProcessToken(view[3], 8, &token) || !CloseHandle(token) ||
            !CloseHandle(view[3]))
            ExitProcess(47);
        *view = 101;
        ExitProcess(UnmapViewOfFile(view) ? 0 : 44);
    }
    U sa[] = {12, 0, 1}, flags;
    U first = CreateFileMappingW(UINT32_MAX, 0, 4, 0, 8, 0);
    U h = CreateFileMappingW(UINT32_MAX, sa, 4, 0, 20, 0);
    volatile U *view = MapViewOfFile(h, 2, 0, 0, 0);
    if (!first || h != first + 4 || !view || !GetHandleInformation(h, &flags) || flags != 1)
        ExitProcess(10);
    U event = CreateEventW(sa, 0, 0, 0);
    U mutex = CreateMutexExW(sa, 0, 1, 0x1f0001);
    if (!event || !mutex || !SetHandleInformation(event, 1, 0) ||
        !SetHandleInformation(mutex, 1, 0)) ExitProcess(20);
    U process;
    if (!DuplicateHandle(UINT32_MAX, UINT32_MAX, UINT32_MAX, &process, 0, 1, 2) ||
        !GetHandleInformation(process, &flags) || flags != 1)
        ExitProcess(23);
    view[3] = process;
    view[4] = GetCurrentProcessId();
    *view = 99;
    view[1] = event;
    view[2] = mutex;
    W path[260], line[] = L"section.exe #0000000000";
    if (!GetModuleFileNameW(0, path, 260)) ExitProcess(11);
    for (U i = 0, value = h; i < 10; ++i, value /= 10)
        line[sizeof(line) / sizeof(W) - 2 - i] = '0' + value % 10;
    static U startup[17] = {68}, child[4];
    for (U i = 0; i < 3; ++i) {
        U status;
        if (i == 2 && (!SetHandleInformation(event, 1, 1) ||
                       !SetHandleInformation(mutex, 1, 1))) ExitProcess(21);
        if (i && !SetHandleInformation(h, 1, i == 2)) ExitProcess(12);
        if (i == 2) SetErrorMode(0x8001);
        U mode = i == 2 ? 0x04000020 : 0;
        if (!CreateProcessW(path, line, 0, 0, i != 0, mode, 0, 0, startup, child))
            ExitProcess(13 + i);
        if (!CloseHandle(child[1]) || WaitForSingleObject(child[0], 5000) ||
            !GetExitCodeProcess(child[0], &status) || !CloseHandle(child[0]) ||
            status != (i == 2 ? 0u : 42u))
            ExitProcess(16 + i);
    }
    if (SetErrorMode(0) != 0x8001) ExitProcess(24);
    if (WaitForSingleObject(event, 0) || WaitForSingleObject(event, 0) != 258 ||
        !ReleaseMutex(mutex) || !CloseHandle(mutex) || !CloseHandle(event))
        ExitProcess(22);
    if (!CloseHandle(process) || *view != 101 || !UnmapViewOfFile((const void *)view) ||
        !CloseHandle(first) || !CloseHandle(h))
        ExitProcess(19);
}

// Opt in with --large to exercise the read-only snapshot boundary without
// adding 128 MiB of file writes to each ordinary section test.
static void check_large_snapshot(void) {
    static U block[32768];
    const W *name = L"wxe-large-section.bin";
    U file = CreateFileW(name, 0xc0000000, 3, 0, 1, 0, 0), n;
    if (file == UINT32_MAX) ExitProcess(60);
    for (U i = 0; i <= 1024; ++i) {
        U size = i == 1024 ? 4 : sizeof block;
        block[0] = 100 + i;
        if (!WriteFile(file, block, size, &n, 0) || n != size) ExitProcess(61);
    }
    if (CreateFileMappingW(file, 0, 4, 0, 0, 0) ||
        CreateFileMappingW(UINT32_MAX, 0, 4, 0, (128u << 20) + 4, 0)) ExitProcess(62);
    U section = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    if (!section || !CloseHandle(file)) ExitProcess(63);
    if (MapViewOfFile(section, 2, 0, 0, 0) || GetLastError() != 5) ExitProcess(64);
    U *view = MapViewOfFile(section, 4, 0, 0, 0);
    U *last = MapViewOfFile(section, 4, 0, 128u << 20, 4);
    if (!view || !last || !CloseHandle(section)) ExitProcess(65);
    if (view[0] != 100 || view[32u << 20] != 1124 || *last != 1124) ExitProcess(66);
    if (!UnmapViewOfFile(view) || !UnmapViewOfFile(last) || !DeleteFileW(name)) ExitProcess(67);
}

static void check_original(U file, U code) {
    U data[2], n;
    if (SetFilePointer(file, 0, 0, 0) != 0 ||
        !ReadFile(file, data, sizeof data, &n, 0) || n != sizeof data ||
        data[0] != 42 || data[1] != 55) ExitProcess(code);
}

// A writable backing file makes accidental writeback observable. Exercise
// FILE_MAP_COPY on both copy-only and shared-writable section objects.
static void check_private_views(U file, U protect, U code) {
    enum { MAP_COPY = 1, MAP_WRITE = 2, MAP_READ = 4, WRITE_COPY = 8 };
    U section = CreateFileMappingW(file, 0, protect, 0, 0, 0);
    if (!section) ExitProcess(code);
    if (protect == WRITE_COPY &&
        (MapViewOfFile(section, MAP_WRITE, 0, 0, 0) || GetLastError() != 5))
        ExitProcess(code + 1);
    volatile U *a = MapViewOfFile(section, MAP_COPY, 0, 0, 0);
    volatile U *b = MapViewOfFile(section, MAP_COPY, 0, 0, 8);
    volatile U *shared = MapViewOfFile(section, MAP_READ, 0, 0, 0);
    if (!a || !b || !shared || a == b || a == shared || b == shared ||
        a[0] != 42 || a[1] != 55 || b[0] != 42 || b[1] != 55) ExitProcess(code + 2);
    a[0] = 100;
    b[1] = 200;
    if (a[0] != 100 || a[1] != 55 || b[0] != 42 || b[1] != 200 ||
        shared[0] != 42 || shared[1] != 55) ExitProcess(code + 3);
    if (!FlushViewOfFile((const void *)a, 0) || !FlushViewOfFile((const void *)b, 8))
        ExitProcess(code + 4);
    check_original(file, code + 5);
    // New views must start from the section, even after an explicit flush.
    U *late = MapViewOfFile(section, MAP_COPY, 0, 0, 0);
    if (!late || late[0] != 42 || late[1] != 55 || !CloseHandle(section))
        ExitProcess(code + 6);
    if (!UnmapViewOfFile(late) || !UnmapViewOfFile((const void *)a) ||
        b[0] != 42 || b[1] != 200 || !UnmapViewOfFile((const void *)b) ||
        shared[0] != 42 || shared[1] != 55 || !UnmapViewOfFile((const void *)shared))
        ExitProcess(code + 7);
    check_original(file, code + 8);
}

void mainCRTStartup(void) {
    for (const W *s = GetCommandLineW(); *s; ++s) {
        U i = 0;
        while (L" --large"[i] && s[i] == L" --large"[i]) ++i;
        if (!L" --large"[i] && !s[i]) {
            check_large_snapshot();
            ExitProcess(0);
        }
    }
    check_inheritance();
    const W *name = L"wxe-section-probe.bin";
    U h = CreateFileW(name, 0xc0000000, 3, 0, 1, 0, 0), n, data[] = {42, 55};
    if (h == UINT32_MAX || !WriteFile(h, data, sizeof data, &n, 0) || n != 8)
        ExitProcess(1);
    check_private_views(h, 8, 70); // PAGE_WRITECOPY
    check_private_views(h, 4, 80); // PAGE_READWRITE
    U m = CreateFileMappingW(h, 0, 2, 0, 0, 0);
    if (!m || MapViewOfFile(m, 2, 0, 0, 0) || GetLastError() != 5 || !CloseHandle(m))
        ExitProcess(2);
    m = CreateFileMappingW(h, 0, 4, 0, 8, 0);
    if (!m || MapViewOfFile(m, 4, 0, 1, 0) || GetLastError() != 87)
        ExitProcess(3);
    U *a = MapViewOfFile(m, 2, 0, 0, 0);
    volatile U *b = MapViewOfFile(m, 4, 0, 0, 8);
    if (!a || !b || a == b || (((U)a | (U)b) & 65535) || !CloseHandle(m) ||
        a[0] != 42 || b[1] != 55 || SetFilePointer(h, 0, 0, 1) != 8)
        ExitProcess(4);
    a[1] = 77;
    if (b[1] != 77 || !FlushViewOfFile(a, 0) || SetFilePointer(h, 4, 0, 0) != 4 ||
        !ReadFile(h, data, 4, &n, 0) || n != 4 || data[0] != 77 || !CloseHandle(h))
        ExitProcess(5);
    if (!UnmapViewOfFile(a) || b[1] != 77 || !UnmapViewOfFile((const void *)b) ||
        UnmapViewOfFile(a) || !DeleteFileW(name))
        ExitProcess(6);
    if (CreateFileMappingW(UINT32_MAX, 0, 4, 0, 0, 0) || GetLastError() != 87)
        ExitProcess(7);
    m = CreateFileMappingW(UINT32_MAX, 0, 4, 0, 65540, 0);
    a = MapViewOfFile(m, 2, 0, 0, 0);
    b = MapViewOfFile(m, 4, 0, 65536, 4);
    if (!m || !a || !b || *b || !CloseHandle(m))
        ExitProcess(8);
    a[16384] = 1234;
    if (*b != 1234 || !FlushViewOfFile(a, 0) || !UnmapViewOfFile(a) ||
        *b != 1234 || !UnmapViewOfFile((const void *)b))
        ExitProcess(9);
    ExitProcess(0);
}
