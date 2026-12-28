// SPDX-License-Identifier: MIT
// Native ARM64 console smoke test. Never consume a key from the user.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U32;
typedef uint16_t W;
typedef struct { short x, y; } Coord;
typedef struct {
    Coord size, cursor;
    W attributes;
    short left, top, right, bottom;
    Coord maximum;
} Screen;
_Static_assert(sizeof(Screen) == 22, "CONSOLE_SCREEN_BUFFER_INFO");

#define I __declspec(dllimport)
I __declspec(noreturn) void ExitProcess(U32);
I H GetStdHandle(U32);
I U32 GetLastError(void);
I U32 GetCurrentProcessId(void);
I U32 GetConsoleProcessList(U32 *, U32);
I U32 GetConsoleOutputCP(void);
I U32 GetConsoleCP(void);
I int SetConsoleCP(U32);
I int SetConsoleOutputCP(U32);
I int GetConsoleMode(H, U32 *);
I int SetConsoleMode(H, U32);
I int GetNumberOfConsoleInputEvents(H, U32 *);
I int GetConsoleScreenBufferInfo(H, Screen *);
I Coord GetLargestConsoleWindowSize(H);
I int SetConsoleTextAttribute(H, W);
I int SetConsoleTitleW(const W *);
I U32 GetConsoleTitleW(W *, U32);
I U32 GetConsoleTitleA(char *, U32);
I int WriteConsoleW(H, const W *, U32, U32 *, void *);
I H CreateFileW(const W *, U32, U32, void *, U32, U32, H);
I int CloseHandle(H);

static void title(void) {
    W old[512], wide[32];
    char narrow[32];
    static const char expected[] = "WXE ARM64";
    GetConsoleTitleW(old, 512);
    if (!SetConsoleTitleW(L"WXE ARM64")) ExitProcess(61);
    U32 w = GetConsoleTitleW(wide, 32);
    U32 a = GetConsoleTitleA(narrow, 32);
    if (!SetConsoleTitleW(old) || w != sizeof(expected) - 1 || a != w) ExitProcess(62);
    for (U32 i = 0; i <= w; ++i)
        if (wide[i] != (W)expected[i] || narrow[i] != expected[i]) ExitProcess(63);
}

I U32 SetErrorMode(U32);
I U32 GetErrorMode(void);
I int SetConsoleCtrlHandler(int (*)(U32), int);
static int handler(U32 code) { return code == 0; }

void mainCRTStartup(void) {
    U32 old = GetErrorMode();
    if (SetErrorMode(3) != old || GetErrorMode() != 3 || SetErrorMode(old) != 3) ExitProcess(81);
    if (!SetConsoleCtrlHandler(handler, 1) || !SetConsoleCtrlHandler(handler, 0) ||
        SetConsoleCtrlHandler(handler, 0) || GetLastError() != 87) ExitProcess(82);
    U32 ids[32], count = GetConsoleProcessList(ids, 32);
    if (!count || count > 32 || ids[0] != GetCurrentProcessId()) ExitProcess(64);
    if (GetConsoleCP() != 65001 || GetConsoleOutputCP() != 65001 ||
        !SetConsoleCP(65001) || !SetConsoleOutputCP(65001)) ExitProcess(65);
    if (SetConsoleCP(0) || GetLastError() != 87) ExitProcess(66);

    H in = GetStdHandle((U32)-10);
    H out = GetStdHandle((U32)-11);
    U32 mode, changed;
    if (GetConsoleMode(in, &mode)) {
        if (!GetNumberOfConsoleInputEvents(in, &count)) ExitProcess(67);
    } else if (GetLastError() != 6 || GetNumberOfConsoleInputEvents(in, &count)) {
        ExitProcess(68);
    }
    // A redirect is a file or pipe. Open the console explicitly in that case.
    int opened = !GetConsoleMode(out, &mode);
    if (opened) {
        if (GetLastError() != 6) ExitProcess(69);
        out = CreateFileW(L"CONOUT$", 0xc0000000, 3, 0, 3, 0, 0);
        if (!out || out == UINTPTR_MAX || !GetConsoleMode(out, &mode)) ExitProcess(70);
    }
    if (!SetConsoleMode(out, mode ^ 1) || !GetConsoleMode(out, &changed) ||
        changed != (mode ^ 1) || !SetConsoleMode(out, mode)) ExitProcess(71);
    if (GetNumberOfConsoleInputEvents(out, &count) || GetLastError() != 6) ExitProcess(72);
    Screen s;
    if (!GetConsoleScreenBufferInfo(out, &s) || s.size.x < 1 || s.size.y < 1)
        ExitProcess(73);
    Coord maximum = GetLargestConsoleWindowSize(out);
    if (maximum.x < s.size.x || maximum.y < s.size.y) ExitProcess(74);
    W saved = s.attributes;
    if (!SetConsoleTextAttribute(out, saved ^ 8) || !GetConsoleScreenBufferInfo(out, &s) ||
        !SetConsoleTextAttribute(out, saved) || s.attributes != (saved ^ 8)) ExitProcess(75);
    title();
    static const W text[] = L"wxe-term OK\r\n";
    U32 n = sizeof(text) / sizeof(W) - 1;
    if (!WriteConsoleW(out, text, n, &count, 0) || count != n) ExitProcess(76);
    if (opened && !CloseHandle(out)) ExitProcess(77);
    ExitProcess(42);
}
