// SPDX-License-Identifier: MIT
// Helper for wxe-spawn. Distinct exit codes separate the two launch paths.
typedef unsigned U32;
typedef unsigned short W;
#define IMPORT __declspec(dllimport)
IMPORT const W *GetCommandLineW(void);
IMPORT U32 GetEnvironmentVariableW(const W *, W *, U32);
IMPORT U32 GetCurrentDirectoryW(U32, W *);
IMPORT void *GetStdHandle(U32);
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
