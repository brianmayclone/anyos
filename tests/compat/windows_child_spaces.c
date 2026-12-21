// SPDX-License-Identifier: MIT
// Build two PE32 executables with /entry:mainCRTStartup and kernel32.
// Parent: C:\WXESpaces\probe.exe
// -DCHILD: C:\WXESpaces\Program Files (x86)\Common Files\Intel 32\IDriver.exe
// Run the parent with no arguments. The helper validates the raw tail
// independently of whether WXE added quotes to the executable name.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
#define DIR "C:\\WXESpaces\\Program Files (x86)\\Common Files\\Intel 32\\"
#define IMAGE DIR "IDriver.exe"
#define TAIL " /ForceROT{12588AB6-7016-433A-ACDE-9E58AB736780}"

#ifdef CHILD
API const W *GetCommandLineW(void);

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    if (!line) ExitProcess(1);
    // Compare the entire suffix, including the separator and terminator.
    // The parent uses a distinct executable, so a dropped argument cannot
    // accidentally recurse into the launch test.
    for (; *line; ++line) {
        if (*line != ' ' || line[1] != '/') continue;
        const char *want = TAIL;
        while (*want && *line == *want) {
            ++line;
            ++want;
        }
        ExitProcess(!*line && !*want ? 73 : 2);
    }
    ExitProcess(3);
}
#else
API int CreateProcessA(const char *, char *, void *, void *, int, U, void *, const char *, void *, U *);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, U *);
API int CloseHandle(U);
API U GetLastError(void);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);

static void check(int wide, const char *cmd, U step, int missing) {
    static U startup[17] = {68};
    char narrow[256];
    W unicode[256];
    U info[4];
    for (U i = 0;; ++i) {
        if (i == sizeof narrow) ExitProcess(99);
        unicode[i] = narrow[i] = cmd[i];
        if (!cmd[i]) break;
    }
    int ok = wide ? CreateProcessW(NULL, unicode, NULL, NULL, 0, 0, NULL, NULL, startup, info)
                  : CreateProcessA(NULL, narrow, NULL, NULL, 0, 0, NULL, NULL, startup, info);
    if (missing) {
        if (ok || GetLastError() != 2) ExitProcess(step);
        return;
    }
    if (!ok) ExitProcess(step);
    U code;
    if (!CloseHandle(info[1]) || WaitForSingleObject(info[0], 10000) ||
        !GetExitCodeProcess(info[0], &code) || !CloseHandle(info[0]))
        ExitProcess(step + 1);
    if (code != 73) ExitProcess(step + 2);
}

void mainCRTStartup(void) {
    check(0, IMAGE TAIL, 10, 0);
    check(1, IMAGE TAIL, 20, 0);
    check(0, "\"" IMAGE "\"" TAIL, 30, 0);
    check(1, "\"" IMAGE "\"" TAIL, 40, 0);
    check(0, DIR "Missing.exe " IMAGE TAIL, 50, 1);
    check(1, DIR "Missing.exe " IMAGE TAIL, 60, 1);
    ExitProcess(0);
}
#endif
