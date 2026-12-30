// SPDX-License-Identifier: MIT
// CreatePseudoConsole: a child finds a console of the wanted size, its output
// and what is typed go through the pipes of the creator. PE32+.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API const char *GetCommandLineA(void);
API U GetModuleFileNameA(H, char *, U);
API H GetStdHandle(U);
API U GetLastError(void);
API void Sleep(U);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);
API int GetConsoleMode(H, U *);
API int CreatePipe(H *, H *, void *, U);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API int InitializeProcThreadAttributeList(void *, U, U, uintptr_t *);
API int UpdateProcThreadAttribute(void *, U, uintptr_t, const void *, uintptr_t, void *, void *);
typedef struct { H process, thread; U pid, tid; } Result;
typedef struct {
    U size; void *a, *desktop, *title; U x, y, w, h, cw, ch, fill, flags; unsigned short show, extra; void *b; H in, out, err;
    void *attributes;
} Startup;
API int CreateProcessA(const char *, char *, void *, void *, int, U, void *, const char *, Startup *, Result *);
typedef struct { short x, y; } Coord;
typedef struct { Coord size, cursor; unsigned short attributes; short left, top, right, bottom; Coord maximum; } Screen;
API int GetConsoleScreenBufferInfo(H, Screen *);
API U CreatePseudoConsole(Coord, H, H, U, void **);
API U ResizePseudoConsole(void *, Coord);
API void ClosePseudoConsole(void *);
API U ReleasePseudoConsole(void *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static char seen[8192];
static U length;
static int contains(const char *text) {
    for (U i = 0; i < length; ++i) {
        U j = 0;
        while (text[j] && i + j < length && seen[i + j] == text[j]) ++j;
        if (!text[j]) return 1;
    }
    return 0;
}
static int expect(H from, const char *text) {
    U n;
    while (!contains(text)) {
        if (length == sizeof seen || !ReadFile(from, seen + length, sizeof seen - length, &n, 0) || !n) return 0;
        length += n;
    }
    return 1;
}

static __declspec(noreturn) void child(void) {
    U n, mode;
    Screen s;
    char line[32];
    H in = GetStdHandle((U)-10), out = GetStdHandle((U)-11);
    CHECK(101, GetConsoleMode(in, &mode) && GetConsoleMode(out, &mode));
    CHECK(102, GetConsoleScreenBufferInfo(out, &s) && s.right - s.left + 1 == 97 && s.bottom - s.top + 1 == 31);
    CHECK(103, WriteFile(out, "ready\n", 6, &n, 0));
    CHECK(104, ReadFile(in, line, sizeof line, &n, 0) && n >= 4 && line[0] == 'g' && line[1] == 'o');
    CHECK(105, GetConsoleScreenBufferInfo(out, &s) && s.right - s.left + 1 == 60 && s.bottom - s.top + 1 == 20);
    CHECK(106, WriteFile(out, "resized\n", 8, &n, 0));
    if (line[2] == '2') { // stays until the console closes
        Sleep(30000);
        ExitProcess(107);
    }
    ExitProcess(42);
}

static void start(void *console, Result *made) {
    static char path[260], list[512];
    static char line[] = "probe child";
    uintptr_t bytes = sizeof list;
    Startup s = {.size = sizeof s, .attributes = list};
    CHECK(10, GetModuleFileNameA(0, path, sizeof path));
    CHECK(11, InitializeProcThreadAttributeList(list, 1, 0, &bytes));
    CHECK(12, !UpdateProcThreadAttribute(list, 0, 0x20016, console, 4, 0, 0) && GetLastError() == 87);
    CHECK(13, UpdateProcThreadAttribute(list, 0, 0x20016, console, sizeof console, 0, 0));
    CHECK(14, CreateProcessA(path, line, 0, 0, 0, 0x80000, 0, 0, &s, made));
}

void mainCRTStartup(void) {
    const char *command = GetCommandLineA();
    while (*command && *command != ' ') ++command;
    if (*command == ' ' && command[1] == 'c') child();
    U n, code;
    for (U round = 1; round <= 2; ++round) {
        H in[2], out[2];
        void *console = 0;
        Result made;
        length = 0;
        CHECK(1, CreatePipe(&in[0], &in[1], 0, 0) && CreatePipe(&out[0], &out[1], 0, 0));
        CHECK(2, CreatePseudoConsole((Coord){0, 31}, in[0], out[1], 0, &console) == 0x80070057u && !console);
        CHECK(3, !CreatePseudoConsole((Coord){97, 31}, in[0], out[1], 0, &console) && console);
        CHECK(4, CloseHandle(in[0]) && CloseHandle(out[1])); // it has its own
        start(console, &made);
        CHECK(20, expect(out[0], "ready"));
        CHECK(21, !ResizePseudoConsole(console, (Coord){60, 20}));
        CHECK(22, WriteFile(in[1], round == 1 ? "go1\r" : "go2\r", 4, &n, 0) && n == 4);
        CHECK(23, expect(out[0], "resized"));
        if (round == 1) {
            CHECK(24, !WaitForSingleObject(made.process, 10000) && GetExitCodeProcess(made.process, &code));
            if (code != 42) ExitProcess(code);
            CHECK(25, !ReleasePseudoConsole(console)); // without programs the output ends
            while (ReadFile(out[0], seen, sizeof seen, &n, 0) && n) {}
            ClosePseudoConsole(console);
        } else {
            ClosePseudoConsole(console); // ends the program
            CHECK(26, !WaitForSingleObject(made.process, 10000) && GetExitCodeProcess(made.process, &code) && code != 107);
        }
        CloseHandle(made.process), CloseHandle(made.thread), CloseHandle(in[1]), CloseHandle(out[0]);
    }
    H library = LoadLibraryA("conpty.dll");
    CHECK(30, library && GetProcAddress(library, "ConptyCreatePseudoConsole") && GetProcAddress(library, "ConptyReleasePseudoConsole"));
    ExitProcess(0);
}
