// SPDX-License-Identifier: MIT
// CREATE_NEW_CONSOLE: a console program gets a window of its own, and keeps
// the standard streams that its creator redirected.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API const char *GetCommandLineA(void);
API U GetModuleFileNameA(H, char *, U);
API int AllocConsole(void);
API int FreeConsole(void);
API H GetStdHandle(U);
API U GetLastError(void);
API void Sleep(U);
API int SetConsoleTitleA(const char *);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);
API int GetConsoleMode(H, U *);
API int CreatePipe(H *, H *, void *, U);
API U WaitForSingleObject(H, U);
API U GetConsoleProcessList(U *, U);
API U GetCurrentProcessId(void);
API int GetNumberOfConsoleInputEvents(H, U *);
API int FlushConsoleInputBuffer(H);
typedef struct { unsigned short type, pad; int down; unsigned short repeat, key, scan, unit; U control; } Input;
API int PeekConsoleInputW(H, Input *, U, U *);
API int GetExitCodeProcess(H, U *);
typedef struct { H process, thread; U pid, tid; } Result;
typedef struct {
    U size; void *a, *desktop, *title; U x, y, w, h, cw, ch, fill, flags; unsigned short show, extra; void *b; H in, out, err;
} Startup;
API int CreateProcessA(const char *, char *, void *, void *, int, U, void *, const char *, Startup *, Result *);
typedef struct { short x, y; } Coord;
typedef struct { short left, top, right, bottom; } Rect;
typedef struct { Coord size, cursor; unsigned short attributes; Rect window; Coord maximum; } Screen;
API int GetConsoleScreenBufferInfo(H, Screen *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static __declspec(noreturn) void child(int redirected) {
    U n;
    Screen s;
    H in = GetStdHandle((U)-10), out = GetStdHandle((U)-11), err = GetStdHandle((U)-12);
    CHECK(101, !AllocConsole() && GetLastError() == 5); // it has one already
    CHECK(102, GetConsoleMode(in, &n) && GetConsoleMode(err, &n));
    CHECK(103, GetConsoleScreenBufferInfo(err, &s) && s.size.x > 0 && s.size.y > 0);
    CHECK(104, SetConsoleTitleA("New console"));
    U list[4] = {0};
    CHECK(108, GetConsoleProcessList(list, 4) == 1 && list[0] == GetCurrentProcessId() && !list[1]); // the creator has another one
    Input key;
    CHECK(109, GetNumberOfConsoleInputEvents(in, &n) && !n && PeekConsoleInputW(in, &key, 1, &n) && !n);
    CHECK(110, FlushConsoleInputBuffer(in) && !FlushConsoleInputBuffer(err) && GetLastError() == 6);
    CHECK(105, WriteFile(out, "from the child\r\n", 16, &n, 0) && n == 16);
    CHECK(106, !!GetConsoleMode(out, &n) == !redirected);
    Sleep(2000);
    CHECK(107, FreeConsole() && !FreeConsole() && GetLastError() == 87);
    ExitProcess(41);
}

static char image[512], line[600];
static U run(int inherit, U flags, Startup *start, Result *made) {
    U at = 0;
    line[at++] = '"';
    for (U i = 0; image[i]; ++i) line[at++] = image[i];
    line[at++] = '"', line[at++] = ' ', line[at++] = start->flags & 0x100 ? '2' : '1', line[at] = 0;
    return CreateProcessA(image, line, 0, 0, inherit, flags, 0, 0, start, made) ? 0 : GetLastError();
}
static U ending(Result *made) {
    U code = 0;
    if (WaitForSingleObject(made->process, 30000) || !GetExitCodeProcess(made->process, &code)) return 0;
    CloseHandle(made->process);
    CloseHandle(made->thread);
    return code;
}

void mainCRTStartup(void) {
    const char *args = GetCommandLineA();
    while (*args) ++args;
    if (args[-2] == ' ' && (args[-1] == '1' || args[-1] == '2')) child(args[-1] == '2');
    CHECK(1, GetModuleFileNameA(0, image, 512));
    Startup start = {.size = sizeof start};
    Result made;
    CHECK(2, run(0, 16 | 8, &start, &made) == 87); // with DETACHED_PROCESS
    CHECK(3, !run(0, 16, &start, &made));
    U code = ending(&made);
    CHECK(code ? code : 4, code == 41);
    struct { U size; void *descriptor; int inherit; } shared = {sizeof shared, 0, 1};
    H from, to;
    CHECK(5, CreatePipe(&from, &to, &shared, 0));
    start.flags = 0x100;
    start.in = GetStdHandle((U)-10), start.out = to, start.err = GetStdHandle((U)-12);
    CHECK(6, !run(1, 16, &start, &made));
    CloseHandle(to);
    char text[17] = {0};
    U n = 0;
    CHECK(7, ReadFile(from, text, 16, &n, 0) && n == 16);
    for (U i = 0; i < 16; ++i) CHECK(8, text[i] == "from the child\r\n"[i]);
    code = ending(&made);
    CHECK(code ? code : 9, code == 41);
    ExitProcess(0);
}
