// SPDX-License-Identifier: MIT
// SetConsoleCtrlHandler and GenerateConsoleCtrlEvent: order of the handlers,
// process groups, the end without a handler, handlers that hang, and that the
// thread behind them is neither listed nor holds up the end of a program. The
// exit code is the line of the failed check. PE32 and PE32+.
//
// With an argument it is a program to try in a terminal by hand:
// "r" and "R" wait for lines, "s" takes a second when the window closes.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API void __stdcall ExitThread(U);
API void __stdcall Sleep(U);
API H __stdcall LoadLibraryW(const W *);
#ifndef _M_IX86
API int __stdcall OpenProcessToken(H, U, H *);
API int __stdcall CreateRestrictedToken(H, U, U, void *, U, void *, U, void *, H *);
API int __stdcall CreateProcessAsUserW(H, const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
#endif
API U __stdcall GetTickCount(void);
API U __stdcall GetLastError(void);
API void __stdcall SetLastError(U);
API U __stdcall GetCurrentProcessId(void);
API const W *__stdcall GetCommandLineW(void);
API U __stdcall GetModuleFileNameW(H, W *, U);
API H __stdcall GetStdHandle(U);
API int __stdcall WriteFile(H, const void *, U, U *, void *);
API int __stdcall ReadFile(H, void *, U, U *, void *);
API int __stdcall ReadConsoleW(H, void *, U, U *, void *);
API H __stdcall CreateEventW(const void *, int, int, const W *);
API int __stdcall SetEvent(H);
API U __stdcall WaitForSingleObject(H, U);
API int __stdcall CloseHandle(H);
API int __stdcall GetExitCodeProcess(H, U *);
API int __stdcall TerminateProcess(H, U);
API int __stdcall CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API H __stdcall CreateToolhelp32Snapshot(U, U);
API int __stdcall Process32FirstW(H, void *);
API int __stdcall Process32NextW(H, void *);
API int __stdcall Thread32First(H, void *);
API int __stdcall Thread32Next(H, void *);
typedef int(__stdcall *Handler)(U);
API int __stdcall SetConsoleCtrlHandler(Handler, int);
API int __stdcall GenerateConsoleCtrlEvent(U, U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ENDED 0xC000013Au
enum { GROUP = 0x200 };

typedef struct { H process, thread; U pid, tid; } Child;
typedef struct { U size, used, pid; H heap; U module, threads, parent; int priority; U flags; W name[260]; } Process;
typedef struct { U size, used, tid, pid; int base, delta; U flags; } Thread;
static H ready, seen;
static volatile U first, second;

static void say(const char *s) {
    U n = 0, done;
    while (s[n]) ++n;
    WriteFile(GetStdHandle((U)-11), s, n, &done, NULL);
}
static int __stdcall older(U event) {
    first = event + 1;
    SetEvent(seen);
    return 1;
}
static int __stdcall newer(U event) {
    if (first) return 1;
    second = event + 1;
    return 0;
}
static int __stdcall hangs(U event) {
    (void)event;
    SetEvent(seen);
    for (;;) Sleep(1000);
}
static int __stdcall saves(U event) {
    say(event == 2 ? "closing\n" : "interrupted\n");
    if (event != 2) return 1;
    Sleep(1000);
    say("saved\n");
    H done = CreateEventW(NULL, 1, 0, L"wxe-events-saved");
    SetEvent(done);
    return 1;
}

// What a child does, by the letter behind its name.
static void child(W role) {
    if (role == 'h') SetConsoleCtrlHandler(older, 1), SetConsoleCtrlHandler(newer, 1);
    if (role == 'f') SetConsoleCtrlHandler(newer, 1);
    if (role == 'g') SetConsoleCtrlHandler(hangs, 1);
    if (role == 'c') SetConsoleCtrlHandler(NULL, 0);
    if (role == 'q') {
        SetConsoleCtrlHandler(older, 1);
        ExitProcess(5);
    }
    if (role == 'e') {
        SetConsoleCtrlHandler(older, 1);
        ExitThread(0);
    }
    if (role == 'd') {
        // A library that sets its handler in DllMain
        CHECK(LoadLibraryW(sizeof(H) == 8 ? L"C:\\Users\\Public\\events64.dll" : L"C:\\Users\\Public\\events32.dll"));
    }
    SetEvent(ready);
    if (role == 'h') {
        WaitForSingleObject(seen, 10000);
        ExitProcess(first == 2 && second == 2 ? 7 : 8);
    }
    Sleep(20000);
    ExitProcess(9);
}
static Child begin(W role, U flags) {
    static W path[300], line[4];
    static unsigned char startup[104];
    Child c = {0};
    line[0] = 'x', line[1] = ' ', line[2] = role, line[3] = 0;
    *(U *)startup = sizeof(H) == 8 ? 104 : 68;
    CHECK(GetModuleFileNameW(0, path, 300));
    WaitForSingleObject(ready, 0); // left over from a child nobody waited for
    CHECK(CreateProcessW(path, line, NULL, NULL, 0, flags, NULL, NULL, startup, &c));
    if (role != 'q' && role != 'e') CHECK(!WaitForSingleObject(ready, 10000));
    return c;
}
static U end(Child c, U ms);
#ifndef _M_IX86
// Runs with a restricted token. The program in group `other` has none.
static void limited(U other) {
    static W path[300], line[] = L"x n";
    static unsigned char startup[104];
    Child c;
    CHECK(!GenerateConsoleCtrlEvent(1, other) && GetLastError() == 5);
    // Its own children have the same limits.
    *(U *)startup = 104;
    CHECK(GetModuleFileNameW(0, path, 300));
    CHECK(CreateProcessW(path, line, NULL, NULL, 0, GROUP, NULL, NULL, startup, &c));
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == ENDED);
    ExitProcess(0);
}
static void with_limits(void) {
    static W path[300], line[20] = L"x ";
    static unsigned char startup[104];
    H own = 0, token = 0;
    Child other = begin('n', GROUP), c;
    U n = 2, digit = 1000000000;
    for (; digit; digit /= 10) line[n++] = (W)('0' + other.pid / digit % 10);
    line[n++] = ' ', line[n++] = 'l';
    *(U *)startup = 104;
    CHECK(GetModuleFileNameW(0, path, 300) && OpenProcessToken((H)-1, 0xf01ff, &own));
    CHECK(CreateRestrictedToken(own, 4, 0, 0, 0, 0, 0, 0, &token)); // LUA_TOKEN
    CHECK(CreateProcessAsUserW(token, path, line, 0, 0, 0, 0, 0, 0, startup, &c));
    U code = end(c, 15000);
    if (code) ExitProcess(code);
    CHECK(WaitForSingleObject(other.process, 0) == 258);
    CHECK(GenerateConsoleCtrlEvent(1, other.pid) && end(other, 5000) == ENDED);
}
#endif
static U end(Child c, U ms) {
    U code = 0;
    if (WaitForSingleObject(c.process, ms)) {
        TerminateProcess(c.process, 1);
        return 258;
    }
    CHECK(GetExitCodeProcess(c.process, &code));
    CloseHandle(c.process), CloseHandle(c.thread);
    return code;
}
// Threads of this process, listed one by one and as a number.
static U threads(void) {
    static Process p;
    static Thread t;
    U listed = 0, counted = 0, own = GetCurrentProcessId();
    H all = CreateToolhelp32Snapshot(6, 0);
    CHECK(all != (H)-1);
    p.size = sizeof p, t.size = sizeof t;
    for (int more = Process32FirstW(all, &p); more; more = Process32NextW(all, &p))
        if (p.pid == own) counted = p.threads;
    for (int more = Thread32First(all, &t); more; more = Thread32Next(all, &t)) listed += t.pid == own;
    CloseHandle(all);
    CHECK(listed == counted);
    return listed;
}
static void by_hand(W role) {
    char bytes[64];
    W units[64];
    U n = 9;
    SetConsoleCtrlHandler(saves, 1);
    say("ready\n");
    for (;;) {
        SetLastError(0);
        int ok = role == 's' ? (Sleep(200), n = 1) : role == 'R' ? ReadConsoleW(GetStdHandle((U)-10), units, 64, &n, NULL)
                                                     : ReadFile(GetStdHandle((U)-10), bytes, 64, &n, NULL);
        if (ok && !n && GetLastError() == 995) say("aborted\n");
        else if (role != 's') say(ok && n ? "line\n" : "end\n");
        if (role != 's' && !n && GetLastError() != 995) ExitProcess(3);
    }
}

void __stdcall start(void) {
    const W *line = GetCommandLineW();
    U n = 0;
    while (line[n]) ++n;
    W role = n > 2 && line[n - 2] == ' ' ? line[n - 1] : 0;
    ready = CreateEventW(NULL, 0, 0, L"wxe-events-ready"), seen = CreateEventW(NULL, 0, 0, L"wxe-events-seen");
    if (role == 'r' || role == 'R' || role == 's') by_hand(role);
#ifndef _M_IX86
    if (role == 'l') {
        U other = 0;
        for (U i = n - 3, unit = 1; i && line[i] >= '0' && line[i] <= '9'; --i, unit *= 10) other += (line[i] - '0') * unit;
        CHECK(other);
        limited(other);
    }
#endif
    if (role) child(role);

    CHECK(threads() == 1);
    CHECK(!SetConsoleCtrlHandler(older, 0) && GetLastError() == 87);
    CHECK(SetConsoleCtrlHandler(older, 1) && threads() == 1);
    CHECK(SetConsoleCtrlHandler(older, 0) && !SetConsoleCtrlHandler(older, 0));
    CHECK(!GenerateConsoleCtrlEvent(2, 0) && GetLastError() == 87);
    CHECK(!GenerateConsoleCtrlEvent(1, 0x7ffffff0));

    // Without a handler, and with one that leaves it to the default
    Child c = begin('n', GROUP);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == ENDED);
    c = begin('f', GROUP);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == ENDED);
    // The latest handler first, until one returns TRUE
    c = begin('h', GROUP);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == 7);
    // A new group ignores Ctrl+C until it says otherwise
    c = begin('n', GROUP);
    CHECK(GenerateConsoleCtrlEvent(0, c.pid) && WaitForSingleObject(c.process, 500) == 258);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == ENDED);
    c = begin('c', GROUP);
    CHECK(GenerateConsoleCtrlEvent(0, c.pid) && end(c, 5000) == ENDED);
    // A child in the group of its creator inherits that it ignores Ctrl+C
    CHECK(SetConsoleCtrlHandler(NULL, 1));
    c = begin('n', 0);
    CHECK(!GenerateConsoleCtrlEvent(1, c.pid));
    CHECK(WaitForSingleObject(c.process, 0) == 258 && TerminateProcess(c.process, 3) && end(c, 5000) == 3);
    // The thread behind the handlers does not hold up the end
    U before = GetTickCount();
    CHECK(end(begin('q', GROUP), 5000) == 5 && GetTickCount() - before < 3000);
    CHECK(!end(begin('e', GROUP), 5000));
    c = begin('d', GROUP);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == 11);
#ifndef _M_IX86
    with_limits();
#endif
    // One that hangs protects the program only for a while
    c = begin('g', GROUP);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && !WaitForSingleObject(seen, 5000));
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && WaitForSingleObject(c.process, 5500) == 258);
    CHECK(GenerateConsoleCtrlEvent(1, c.pid) && end(c, 5000) == ENDED);
    ExitProcess(0);
}
