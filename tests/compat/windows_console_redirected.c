// SPDX-License-Identifier: MIT
// CONIN$ and CONOUT$ are the console, whatever the standard streams are.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) CloseHandle(H);
API(int) CreatePipe(H *, H *, void *, U);
API(int) SetHandleInformation(H, U, U);
API(H) GetStdHandle(U);
API(U) GetFileType(H);
API(U) GetLastError(void);
API(U) GetModuleFileNameW(H, W *, U);
API(W *) GetCommandLineW(void);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(int) GetConsoleMode(H, U *);
API(int) SetConsoleMode(H, U);
API(int) GetConsoleScreenBufferInfo(H, void *);
API(int) GetNumberOfConsoleInputEvents(H, U *);
API(int) WriteConsoleW(H, const W *, U, U *, void *);
API(__declspec(noreturn) void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { READ_WRITE = 0xc0000000u, NO_WINDOW = 0x08000000 };

static H console(const W *name) { return CreateFileW(name, READ_WRITE, 3, 0, 3, 0, 0); }

static void child(int with_input) {
    short screen[11];
    U mode, n;
    const H out = GetStdHandle(-11u);
    CHECK(GetFileType(out) == 3 && !GetConsoleMode(out, &mode) && GetLastError() == 6);
    CHECK(!GetConsoleScreenBufferInfo(out, screen) && GetLastError() == 6);
    const H con = console(L"CONOUT$"), in = console(L"CONIN$");
    CHECK(con && con + 1 && in && in + 1 && con != in && con != out);
    CHECK(GetFileType(con) == 2 && GetFileType(in) == 2);
    CHECK(GetConsoleMode(con, &mode) && mode == 3);
    CHECK(SetConsoleMode(con, 7) && GetConsoleMode(con, &mode) && mode == 7);
    CHECK(GetConsoleMode(in, &mode) && mode == 0x1f7);
    CHECK(GetConsoleScreenBufferInfo(con, screen) && screen[0] > 0 && screen[1] > 0);
    CHECK(!GetConsoleScreenBufferInfo(in, screen) && GetLastError() == 6);
    // Keys come from the standard input only. If that is no console, a program
    // that heard otherwise would wait for them without an end. A PE32 program
    // that gets no input at all has the one of the terminal.
    const int keys = GetConsoleMode(GetStdHandle(-10u), &mode);
    CHECK(!GetNumberOfConsoleInputEvents(in, &n) == !keys && (keys || GetLastError() == 6));
    CHECK(!with_input || !keys);
    // This text belongs to the console and must not get into the pipe.
    CHECK(WriteConsoleW(con, L"c\r\n", 3, &n, 0) && n == 3);
    CHECK(WriteFile(out, "pipe", 4, &n, 0) && n == 4);
    CHECK(CloseHandle(con) && !GetConsoleMode(con, &mode) && CloseHandle(in));
    // The null device is a character device, too, but no console.
    const H null = console(L"NUL");
    CHECK(GetFileType(null) == 2 && !GetConsoleMode(null, &mode) && CloseHandle(null));
    ExitProcess(0);
}

static U run(const W *self, U flags, int with_input) {
    static struct { U size; W *text[3]; U numbers[7], flags; uint16_t show, more; void *data; H handles[3]; } startup;
    struct { H process, thread; U ids[2]; } process;
    struct { U size; void *security; int inherit; } share = {sizeof share, 0, 1};
    static W line[] = L"test child"; // "iest" with an input
    H r, w, ir = 0, iw = 0;
    U code = 1, n, got = 0;
    char text[16];
    startup.size = sizeof startup;
    startup.flags = 0x100;
    line[0] = with_input ? 'i' : 't';
    CHECK(CreatePipe(&r, &w, &share, 0) && SetHandleInformation(r, 1, 0));
    if (with_input) CHECK(CreatePipe(&ir, &iw, &share, 0) && SetHandleInformation(iw, 1, 0));
    startup.handles[0] = ir;
    startup.handles[1] = startup.handles[2] = w;
    CHECK(CreateProcessW(self, line, 0, 0, 1, flags, 0, 0, &startup, &process));
    CloseHandle(w);
    if (with_input) CloseHandle(iw), CloseHandle(ir);
    while (got < sizeof text && ReadFile(r, text + got, sizeof text - got, &n, 0) && n) got += n;
    CHECK(!WaitForSingleObject(process.process, 30000) && GetExitCodeProcess(process.process, &code));
    CloseHandle(process.thread), CloseHandle(process.process), CloseHandle(r);
    if (!code) CHECK(got == 4 && text[0] == 'p' && text[3] == 'e');
    return code;
}

void mainCRTStartup(void) {
    static W self[300];
    const W *line = GetCommandLineW();
    U n = 0;
    while (line[n]) ++n;
    // The first word may be the path of the program.
    if (n > 6 && line[n - 6] == ' ' && line[n - 5] == 'c' && line[n - 1] == 'd') child(n > 9 && line[n - 10] == 'i');
    CHECK(GetModuleFileNameW(0, self, 300));
    for (U i = 0; i < 4; ++i) {
        const U code = run(self, i & 1 ? NO_WINDOW : 0, i & 2);
        if (code) ExitProcess(1000 * (i + 1) + code);
    }
    ExitProcess(0);
}
