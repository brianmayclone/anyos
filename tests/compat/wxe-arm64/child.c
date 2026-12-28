// SPDX-License-Identifier: MIT
// Helper for wxe-spawn. Distinct exit codes separate the two launch paths.
typedef unsigned U32;
typedef unsigned short W;
#define IMPORT __declspec(dllimport)
IMPORT const W *GetCommandLineW(void);
IMPORT U32 GetEnvironmentVariableW(const W *, W *, U32);
IMPORT U32 GetCurrentDirectoryW(U32, W *);
IMPORT void *GetStdHandle(U32);
IMPORT int SetStdHandle(U32, void *);
IMPORT void GetStartupInfoW(void *);
IMPORT U32 GetFileType(void *);
IMPORT U32 NtQueryInformationFile(void *, unsigned long long *, void *, U32, U32);
IMPORT int ReadFile(void *, void *, U32, U32 *, void *);
IMPORT void *_get_osfhandle(int);
IMPORT int _write(int, const void *, U32);
IMPORT int WriteFile(void *, const void *, U32, U32 *, void *);
IMPORT __declspec(noreturn) void ExitProcess(U32);

static int same(const W *s, const W *t) {
    while (*s && *s == *t) { ++s; ++t; }
    return *s == *t;
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    if (!line || !*line) ExitProcess(91);
    const W *arg = line;
    while (*arg && *arg != ' ') ++arg;
    if (!*arg) ExitProcess(42); // Standalone invocation.
    while (*arg == ' ') ++arg;
    if (same(arg, L"child 42")) ExitProcess(37); // _spawnvp from wxe-gitapi.
    if (same(arg, L"streams")) {
        struct { U32 size, pad[14], flags, rest[4]; void *handles[3]; } info;
        GetStartupInfoW(&info);
        if (info.size != 104 || !(info.flags & 0x100)) ExitProcess(121);
        for (int i = 0; i < 3; ++i) {
            void *h = GetStdHandle(-10 - i);
            if (h != info.handles[i] || h != _get_osfhandle(i) || GetFileType(h) != 3)
                ExitProcess(122);
            unsigned long long io[2] = {0, 0};
            U32 access = 0;
            if (NtQueryInformationFile(h, io, &access, sizeof access, 8) ||
                io[0] || io[1] != sizeof access || (access & 3) != 3 ||
                NtQueryInformationFile(h, io, &access, 3, 8) != 0xc0000004u) ExitProcess(131);
        }
        U32 n;
        char c;
        if (!ReadFile(info.handles[0], &c, 1, &n, 0) || n != 1 || c != 'A') ExitProcess(123);
        if (!WriteFile(info.handles[1], "B", 1, &n, 0) || n != 1 ||
            _write(2, "C", 1) != 1) ExitProcess(124);
        if (!SetStdHandle(-11, 0) || GetStdHandle(-11)) ExitProcess(125);
        GetStartupInfoW(&info);
        if (!info.handles[1] || !SetStdHandle(-11, info.handles[1]) ||
            GetStdHandle(-11) != info.handles[1]) ExitProcess(126);
        ExitProcess(39);
    }
    W cwd[260], value[32];
    if (!GetCurrentDirectoryW(260, cwd)) ExitProcess(92);
    if (same(arg, L"ansi")) {
        if (!same(cwd, L"C:\\test")) ExitProcess(92);
        if (GetEnvironmentVariableW(L"WXE_CHILD", value, 32) != 5 ||
            !same(value, L"ascii")) ExitProcess(93);
        ExitProcess(38);
    }
    if (!same(cwd, L"C:\\Windows")) ExitProcess(92);
    if (!same(arg, L"wide 42")) ExitProcess(94);
    if (GetEnvironmentVariableW(L"wxe_child", value, 32) != 5 ||
        !same(value, L"wide\u03a9")) ExitProcess(95);
    if (GetEnvironmentVariableW(L"WXE_END", value, 32) != 1 ||
        !same(value, L"7")) ExitProcess(96);
    static const char message[] = "WXE child stdout";
    U32 n = 0;
    void *out = GetStdHandle((U32)-11);
    if (!out || out == (void *)-1 ||
        !WriteFile(out, message, sizeof(message) - 1, &n, 0) || n != sizeof(message) - 1)
        ExitProcess(97);
    ExitProcess(37);
}
