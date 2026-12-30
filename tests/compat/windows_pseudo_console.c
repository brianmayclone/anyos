// SPDX-License-Identifier: MIT
// CreatePseudoConsole: a child finds a console of the wanted size, its output
// and what is typed go through the pipes of the creator. PE32+.
#include <stdint.h>
#include <stddef.h>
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
API int PeekNamedPipe(H, void *, U, U *, U *, U *);
API int CloseHandle(H);
API int GetConsoleMode(H, U *);
API H CreateNamedPipeW(const unsigned short *, U, U, U, U, U, U, void *);
API H CreateFileW(const unsigned short *, U, U, void *, U, U, H);
API int CreatePipe(H *, H *, void *, U);
API U ResumeThread(H);
API H CreateToolhelp32Snapshot(U, U);
API int Thread32First(H, void *);
API int Thread32Next(H, void *);
API U GetCurrentProcessId(void);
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

static H redirected;

static int start(void *console, Result *made, char role, int bad_dir) {
    static char path[260], list[512];
    char line[] = "probe child";
    if (role != 'c') { line[6] = role == 's' ? 'a' : role; line[7] = 0; }
    uintptr_t bytes = sizeof list;
    Startup s = {.size = sizeof s, .attributes = list};
    if (redirected) {
        s.flags = 0x100; // STARTF_USESTDHANDLES
        s.in = GetStdHandle((U)-10);
        s.out = s.err = redirected;
    }
    CHECK(10, GetModuleFileNameA(0, path, sizeof path));
    CHECK(11, InitializeProcThreadAttributeList(list, 1, 0, &bytes));
    CHECK(12, !UpdateProcThreadAttribute(list, 0, 0x20016, console, 4, 0, 0) && GetLastError() == 87);
    CHECK(13, UpdateProcThreadAttribute(list, 0, 0x20016, console, sizeof console, 0, 0));
    // The executable exists but cannot be used as a working directory.
    return CreateProcessA(path, line, 0, 0, redirected != 0, role == 's' ? 0x80004 : 0x80000, 0, bad_dir ? path : NULL, &s, made);
}

static __declspec(noreturn) void paired_child(char role) {
    U n;
    char line[32];
    H in = GetStdHandle((U)-10), out = GetStdHandle((U)-11);
    CHECK(110, WriteFile(out, role == 'a' ? "ready-A\n" : "ready-B\n", 8, &n, NULL));
    CHECK(111, ReadFile(in, line, sizeof line, &n, NULL) && n >= 4 &&
               line[0] == 'g' && line[1] == 'o' && line[2] == role);
    CHECK(112, WriteFile(out, role == 'a' ? "done-A\n" : "done-B\n", 7, &n, NULL));
    ExitProcess(42);
}

typedef struct { void *console; H writer, reader; Result made; } Pair;

static void open_pair(Pair *p, const unsigned short *name) {
    H input = CreateNamedPipeW(name, 1, 0, 1, 4096, 4096, 0, NULL), output;
    CHECK(40, input != (H)-1 && CreatePipe(&p->reader, &output, NULL, 0));
    p->writer = CreateFileW(name, 0x40000000, 0, NULL, 3, 0, 0);
    CHECK(41, p->writer != (H)-1);
    CHECK(42, !CreatePseudoConsole((Coord){97, 31}, input, output, 0, &p->console));
    CHECK(43, CloseHandle(input) && CloseHandle(output));
}

// A misrouted child can leave this pipe open without producing any bytes.
static int expect_pair(H reader, const char *text) {
    for (U i = 0; i < 500; ++i) {
        U available, n;
        if (!PeekNamedPipe(reader, NULL, 0, NULL, &available, NULL)) return 0;
        if (!available) { Sleep(10); continue; }
        if (length == sizeof seen || !ReadFile(reader, seen + length, sizeof seen - length, &n, NULL) || !n)
            return 0;
        length += n;
        if (contains(text)) return 1;
    }
    return 0;
}

static void finish_pair(Pair *p, char role) {
    U n, code;
    length = 0;
    CHECK(47, expect_pair(p->reader, role == 'a' ? "ready-A" : "ready-B"));
    CHECK(48, WriteFile(p->writer, role == 'a' ? "goa\r" : "gob\r", 4, &n, NULL) && n == 4);
    CHECK(49, expect_pair(p->reader, role == 'a' ? "done-A" : "done-B"));
    CHECK(50, !WaitForSingleObject(p->made.process, 10000) &&
              GetExitCodeProcess(p->made.process, &code) && code == 42);
    CHECK(53, WriteFile(p->writer, "", 0, &n, NULL) && !n);
    ClosePseudoConsole(p->console);
    // WXE validates the peer even for a zero-byte named-pipe write. Sending
    // real input here would wake a stuck pump and hide a leaked reader.
    for (U i = 0; ; ++i) {
        if (!WriteFile(p->writer, "", 0, &n, NULL)) {
            CHECK(51, GetLastError() == 109 && !n); // ERROR_BROKEN_PIPE
            break;
        }
        CHECK(52, i < 200);
        Sleep(10);
    }
    CloseHandle(p->made.process), CloseHandle(p->made.thread);
    CloseHandle(p->writer), CloseHandle(p->reader);
}

static void two_consoles(void) {
    Pair a, b;
    Result rejected;
    open_pair(&a, L"\\\\.\\pipe\\WxePseudoA");
    open_pair(&b, L"\\\\.\\pipe\\WxePseudoB");
    CHECK(44, !start(a.console, &rejected, 'a', 1));
    CHECK(45, start(b.console, &b.made, 'b', 0));
    CHECK(46, start(a.console, &a.made, 'a', 0));
    finish_pair(&b, 'b');
    finish_pair(&a, 'a'); // A must still work after closing B.
}

static U threads(void) {
    struct { U size, used, tid, pid; int base, delta; U flags; } t = { .size = sizeof t };
    H all = CreateToolhelp32Snapshot(4, 0);
    U count = 0, own = GetCurrentProcessId();
    CHECK(62, all != (H)-1);
    for (int more = Thread32First(all, &t); more; more = Thread32Next(all, &t))
        count += t.pid == own;
    CHECK(63, CloseHandle(all) && count);
    return count;
}

static void full_output(void) {
    static char page[4096]; // WXE anonymous pipe capacity
    U n, code, before = threads();
    H in[2], out[2];
    void *console = NULL;
    Result made;
    CHECK(64, CreatePipe(in, in + 1, NULL, 0) && CreatePipe(out, out + 1, NULL, 0));
    CHECK(65, WriteFile(out[1], page, sizeof page, &n, NULL) && n == sizeof page);
    CHECK(66, !CreatePseudoConsole((Coord){97, 31}, in[0], out[1], 0, &console));
    CHECK(67, CloseHandle(in[0]) && CloseHandle(out[1]));
    // Two inherited standard slots refer to the same writer. Attaching the
    // PTY replaces both and must release each of their references.
    struct { U bytes; void *descriptor; int inherit; } attrs = {sizeof attrs, NULL, 1};
    H reader;
    CHECK(75, CreatePipe(&reader, &redirected, &attrs, 0));
    CHECK(68, start(console, &made, 'f', 0));
    CHECK(76, CloseHandle(redirected));
    redirected = 0;
    CHECK(69, !WaitForSingleObject(made.process, 10000) &&
              GetExitCodeProcess(made.process, &code) && code == 42);
    CHECK(77, !PeekNamedPipe(reader, NULL, 0, NULL, &n, NULL) && GetLastError() == 109);
    CHECK(78, CloseHandle(reader));
    Sleep(100);
    CHECK(70, threads() == before + 2);
    ClosePseudoConsole(console);
    // Do not drain the pipe or close either end to help the pumps exit.
    for (U i = 0; threads() != before; ++i) {
        CHECK(71, i < 200);
        Sleep(10);
    }
    CHECK(72, ReadFile(out[0], page, sizeof page, &n, NULL) && n == sizeof page);
    CHECK(73, !PeekNamedPipe(out[0], NULL, 0, NULL, &n, NULL) && GetLastError() == 109);
    CloseHandle(made.process), CloseHandle(made.thread), CloseHandle(in[1]), CloseHandle(out[0]);
}

void mainCRTStartup(void) {
    const char *command = GetCommandLineA();
    while (*command && *command != ' ') ++command;
    if (*command == ' ' && command[1] == 'c') child();
    if (*command == ' ' && (command[1] == 'a' || command[1] == 'b')) paired_child(command[1]);
    U n, code;
    if (*command == ' ' && command[1] == 'f') {
        CHECK(74, WriteFile(GetStdHandle((U)-11), "output", 6, &n, NULL) && n == 6);
        ExitProcess(42);
    }
    full_output();
    static const unsigned short input[] = L"\\\\.\\pipe\\WxePseudoInput";
    static const unsigned short output[] = L"\\\\.\\pipe\\WxePseudoOutput";
    for (U round = 1; round <= 3; ++round) {
        H in[2], out[2];
        void *console = 0;
        Result made, paused;
        length = 0;
        if (round == 3) {
            in[0] = CreateNamedPipeW(input, 1, 0, 1, 4096, 4096, 0, NULL);
            out[1] = CreateNamedPipeW(output, 2, 0, 1, 4096, 4096, 0, NULL);
            CHECK(31, in[0] != (H)-1 && out[1] != (H)-1);
        } else {
            CHECK(1, CreatePipe(&in[0], &in[1], 0, 0) && CreatePipe(&out[0], &out[1], 0, 0));
        }
        CHECK(2, CreatePseudoConsole((Coord){0, 31}, in[0], out[1], 0, &console) == 0x80070057u && !console);
        CHECK(3, !CreatePseudoConsole((Coord){97, 31}, in[0], out[1], 0, &console) && console);
        CHECK(4, CloseHandle(in[0]) && CloseHandle(out[1])); // it has its own
        CHECK(14, start(console, &made, 'c', 0));
        if (round == 3) {
            // The console and child exist before the clients connect.
            Sleep(100);
            in[1] = CreateFileW(input, 0x40000000, 0, NULL, 2, 0, 0); // CREATE_ALWAYS
            CHECK(32, in[1] != (H)-1);
            out[0] = CreateFileW(output, 0x80000000, 0, NULL, 3, 0, 0); // OPEN_EXISTING
            CHECK(33, out[0] != (H)-1);
        }
        CHECK(20, expect(out[0], "ready"));
        if (round == 1) {
            CHECK(54, start(console, &paused, 's', 0)); // CREATE_SUSPENDED
            CHECK(55, !ReleasePseudoConsole(console));
        }
        CHECK(21, !ResizePseudoConsole(console, (Coord){60, 20}));
        CHECK(22, WriteFile(in[1], round == 2 ? "go2\r" : "go1\r", 4, &n, 0) && n == 4);
        CHECK(23, expect(out[0], "resized"));
        if (round != 2) {
            CHECK(24, !WaitForSingleObject(made.process, 10000) && GetExitCodeProcess(made.process, &code));
            CHECK(61, code == 42);
            if (round == 1) {
                // The first child has exited. The paused one still owns a place.
                length = 0;
                CHECK(56, ResumeThread(paused.thread) == 1);
                CHECK(57, expect_pair(out[0], "ready-A"));
                CHECK(58, WriteFile(in[1], "goa\r", 4, &n, NULL) && n == 4);
                CHECK(59, expect_pair(out[0], "done-A"));
                CHECK(60, !WaitForSingleObject(paused.process, 10000) &&
                          GetExitCodeProcess(paused.process, &code) && code == 42);
                CloseHandle(paused.process), CloseHandle(paused.thread);
            } else {
                CHECK(25, !ReleasePseudoConsole(console));
            }
            while (ReadFile(out[0], seen, sizeof seen, &n, 0) && n) {}
            ClosePseudoConsole(console);
        } else {
            ClosePseudoConsole(console); // ends the program
            CHECK(26, !WaitForSingleObject(made.process, 10000) && GetExitCodeProcess(made.process, &code) && code == 0xC000013Au);
        }
        CloseHandle(made.process), CloseHandle(made.thread), CloseHandle(in[1]), CloseHandle(out[0]);
    }
    two_consoles();
    H library = LoadLibraryA("conpty.dll");
    CHECK(30, library && GetProcAddress(library, "ConptyCreatePseudoConsole") && GetProcAddress(library, "ConptyReleasePseudoConsole"));
    ExitProcess(0);
}
