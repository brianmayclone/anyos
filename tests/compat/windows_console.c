// SPDX-License-Identifier: MIT
// Run in a terminal and with redirected streams. CPython uses the event
// query to distinguish a console input handle from a screen buffer.
typedef void *Handle;
typedef unsigned int DWORD;
#define API __declspec(dllimport)
API Handle GetStdHandle(int);
API int CreatePipe(Handle *, Handle *, void *, DWORD);
API int CloseHandle(Handle);
API DWORD GetFileType(Handle);
API int GetConsoleMode(Handle, DWORD *);
API int SetConsoleMode(Handle, DWORD);
API int GetNumberOfConsoleInputEvents(Handle, DWORD *);
API int GetConsoleScreenBufferInfo(Handle, unsigned short *);
API DWORD GetLastError(void);
API __declspec(noreturn) void ExitProcess(DWORD);

static DWORD check(void) {
    DWORD mode, count, changed;
    unsigned short info[12];
    if (GetConsoleMode(0, &mode) || GetLastError() != 6) return 1;
    if (GetNumberOfConsoleInputEvents((Handle)-1, &count) || GetLastError() != 6) return 2;
    for (int i = 0; i < 3; i++) {
        Handle h = GetStdHandle(-10 - i);
        mode = 0xffffffff;
        if (GetFileType(h) != 2) {
            if (GetConsoleMode(h, &mode) || GetLastError() != 6) return 3;
            if (SetConsoleMode(h, 0) || GetLastError() != 6) return 4;
            if (GetNumberOfConsoleInputEvents(h, &count) || GetLastError() != 6) return 5;
            continue;
        }
        if (!GetConsoleMode(h, &mode) || mode == 0xffffffff) return 6;
        if (!SetConsoleMode(h, mode ^ 1) || !GetConsoleMode(h, &changed)
            || changed != (mode ^ 1) || !SetConsoleMode(h, mode)) return 7;
        if (SetConsoleMode(h, 0x80000000) || GetLastError() != 87) return 8;
        if (!GetConsoleMode(h, &changed) || mode != changed) return 9;
        count = 0xffffffff;
        info[11] = 123;
        if (i == 0) {
            if (!GetNumberOfConsoleInputEvents(h, &count) || count == 0xffffffff) return 10;
            if (GetConsoleScreenBufferInfo(h, info) || GetLastError() != 6) return 11;
            if (SetConsoleMode(h, 4) || GetLastError() != 87) return 12;
        } else {
            if (GetNumberOfConsoleInputEvents(h, &count) || GetLastError() != 6) return 13;
            if (!GetConsoleScreenBufferInfo(h, info) || !info[0] || !info[1] || info[11] != 123) return 14;
        }
    }
    Handle pipe[2];
    if (!CreatePipe(&pipe[0], &pipe[1], 0, 0)) return 15;
    for (int i = 0; i < 2; i++) {
        if (GetConsoleMode(pipe[i], &mode) || GetLastError() != 6) return 16;
        if (SetConsoleMode(pipe[i], 0) || GetLastError() != 6) return 17;
        if (GetNumberOfConsoleInputEvents(pipe[i], &count) || GetLastError() != 6) return 18;
        if (GetConsoleScreenBufferInfo(pipe[i], info) || GetLastError() != 6) return 19;
        CloseHandle(pipe[i]);
    }
    return 0;
}

void mainCRTStartup(void) { ExitProcess(check()); }
