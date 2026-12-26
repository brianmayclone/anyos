// SPDX-License-Identifier: MIT
// A program with windows opens a console of its own: size, title, text in
// cells and, with the argument "keys", one key typed by the test.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API const char *GetCommandLineA(void);
API int AllocConsole(void);
API int FreeConsole(void);
API H GetStdHandle(U);
API U GetLastError(void);
API int SetConsoleMode(H, U);
API int SetConsoleTitleA(const char *);
API int WriteFile(H, const void *, U, U *, void *);
API void Sleep(U);
API H CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API int CloseHandle(H);
API int GetConsoleMode(H, U *);
API H CreateFileA(const char *, U, U, void *, U, U, H);
typedef struct { short x, y; } Coord;
typedef struct { short left, top, right, bottom; } Rect;
typedef struct { Coord size, cursor; unsigned short attributes; Rect window; Coord maximum; } Screen;
API int GetConsoleScreenBufferInfo(H, Screen *);
API int SetConsoleScreenBufferSize(H, Coord);
API int SetConsoleWindowInfo(H, int, const Rect *);
API int SetConsoleCursorPosition(H, Coord);
typedef struct { unsigned short type, pad; int down; unsigned short repeat, key, scan; char c, pad2; U control; } Input;
API U WaitForSingleObject(H, U);
API U WaitForMultipleObjects(U, const H *, int, U);
API H CreateEventA(void *, int, int, const char *);
API int SetEvent(H);
typedef struct { U bytes, index; short width, height; U family, weight; unsigned short face[32]; } Font;
API int GetCurrentConsoleFontEx(H, int, Font *);
#ifdef _M_IX86
API int WriteConsoleOutputCharacterA(H, const char *, U, Coord, U *);
#endif
API int ReadConsoleInputA(H, Input *, U, U *);
API int GetNumberOfConsoleInputEvents(H, U *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

// Runs since before AllocConsole and opens the new console by its name.
static volatile U opened, result;
static U __stdcall other(void *unused) {
    (void)unused;
    while (!opened) Sleep(10);
    Screen s;
    U n;
    H out = CreateFileA("CONOUT$", 0xc0000000, 3, 0, 3, 0, 0);
    int good = out != (H)-1 && GetConsoleScreenBufferInfo(out, &s) && s.size.x == 80 && s.size.y == 35;
    good = good && WriteFile(out, "other thread\r\n", 14, &n, 0) && n == 14 && GetConsoleMode(out, &n) && SetConsoleMode(out, n);
    // The standard output stays open.
    good = good && CloseHandle(out) && GetConsoleScreenBufferInfo(GetStdHandle((U)-11), &s);
    result = good ? 1 : 2;
    return 0;
}

void mainCRTStartup(void) {
    U n;
    Screen s;
    CHECK(24, CreateThread(0, 0, other, 0, 0, 0));
    CHECK(1, AllocConsole());
    CHECK(2, !AllocConsole() && GetLastError() == 5);
    H in = GetStdHandle((U)-10), out = GetStdHandle((U)-11);
    CHECK(3, GetConsoleScreenBufferInfo(out, &s) && s.size.x > 0 && s.size.y > 0);
    Font font = {.bytes = sizeof font};
    CHECK(28, GetCurrentConsoleFontEx(out, 0, &font) && font.width && font.height && font.family == 54 && font.face[0]);
    font.bytes = 4;
    CHECK(29, !GetCurrentConsoleFontEx(out, 0, &font) && GetLastError() == 87);
    Rect part = {0, 0, 9, 4};
    CHECK(4, SetConsoleWindowInfo(out, 1, &part));
    CHECK(5, SetConsoleScreenBufferSize(out, (Coord){80, 35}));
    CHECK(6, GetConsoleScreenBufferInfo(out, &s) && s.size.x == 80 && s.size.y == 35);
    CHECK(7, s.window.right == 79 && s.window.bottom == 34 && s.maximum.x >= 80 && s.maximum.y >= 35);
    Rect whole = {0, 0, 79, 34}, beyond = {0, 0, 80, 34};
    CHECK(8, SetConsoleWindowInfo(out, 1, &whole) && !SetConsoleWindowInfo(out, 1, &beyond));
    CHECK(9, SetConsoleTitleA("Console test") && SetConsoleMode(in, 0));
    CHECK(10, WriteFile(out, "first line\r\n", 12, &n, 0) && n == 12);
    opened = 1;
    for (n = 0; !result && n < 500; ++n) Sleep(10);
    CHECK(25, result == 1);
#ifdef _M_IX86
    // The text goes on in the next row, the rest behind the last cell is cut.
    CHECK(11, WriteConsoleOutputCharacterA(out, "0123456789", 10, (Coord){75, 3}, &n) && n == 10);
    CHECK(12, WriteConsoleOutputCharacterA(out, "corner", 6, (Coord){76, 34}, &n) && n == 4);
    CHECK(13, SetConsoleCursorPosition(out, (Coord){0, 5}));
#endif
    H objects[2] = {in, CreateEventA(0, 1, 0, 0)};
    CHECK(14, WaitForSingleObject(in, 50) == 258 && WaitForMultipleObjects(2, objects, 0, 50) == 258);
    CHECK(27, SetEvent(objects[1]) && WaitForMultipleObjects(2, objects, 0, 50) == 1);
    CHECK(26, GetNumberOfConsoleInputEvents(in, &n) && !n);
    const char *args = GetCommandLineA();
    while (*args) ++args;
    if (args[-1] == 's') { // "keys"
        Input e;
        CHECK(15, WaitForSingleObject(in, 20000) == 0 && WaitForMultipleObjects(2, objects, 0, 0) == 0);
        CHECK(16, ReadConsoleInputA(in, &e, 1, &n) && n == 1 && e.type == 1 && e.down && e.key == 'B' && e.c == 'b');
        CHECK(17, ReadConsoleInputA(in, &e, 1, &n) && n == 1 && !e.down && e.key == 'B');
        CHECK(18, ReadConsoleInputA(in, &e, 1, &n) && n == 1 && e.down && e.key == 0x26 && !e.c);
    }
    Sleep(3000);
    CHECK(20, FreeConsole());
    CHECK(21, !FreeConsole() && GetLastError() == 87);
    CHECK(22, AllocConsole() && GetConsoleScreenBufferInfo(GetStdHandle((U)-11), &s));
    ExitProcess(0);
}
