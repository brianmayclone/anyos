// SPDX-License-Identifier: MIT
// A console program at every kind of standard stream. The first letter of the
// argument says what it does, the exit code is the failed line:
//   talk     a real console: asks for a line, shows colors. Ctrl+C
//            has to end it. It says TALK LOST if nothing happens in 60 s
//   nowhere  no streams, as after a double click: writes a lot, does not block,
//            and leaves what it saw in C:\nowhere.txt
//   copy     input to output until either end closes; 0 = all, 1 = nobody reads
//   code, last, bad  end with -1, -3 and 0xc0000005
//   parent   starts "cmd /c" and itself, whose output must arrive complete
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetStdHandle(U);
API(U) GetFileType(H);
API(U) GetLastError(void);
API(U) GetTickCount(void);
API(void) Sleep(U);
API(int) GetConsoleMode(H, U *);
API(int) ReadConsoleW(H, void *, U, U *, void *);
API(int) ReadConsoleA(H, void *, U, U *, void *);
API(int) SetConsoleTextAttribute(H, uint16_t);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) CloseHandle(H);
API(const W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(H, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(H) GlobalAlloc(U, uintptr_t);
API(void *) GlobalLock(H);
API(int) GlobalUnlock(H);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(int) OpenClipboard(H);
API(int) EmptyClipboard(void);
API(H) SetClipboardData(U, H);
API(int) CloseClipboard(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static H in, out, err;
static U length(const char *s) { U n = 0; while (s[n]) ++n; return n; }
static int put(H h, const char *s) { U done; return WriteFile(h, s, length(s), &done, 0) && done == length(s); }
static char *number(U v) {
    static char b[12];
    int i = 11;
    do b[--i] = (char)('0' + v % 10); while (v /= 10);
    return b + i;
}
static void talk(void) {
    U mode, n;
    W line[64];
    CHECK(GetFileType(in) == 2 && GetFileType(out) == 2 && GetConsoleMode(in, &mode) && GetConsoleMode(out, &mode));
    CHECK(SetConsoleTextAttribute(out, 0x0a) && put(out, "green ") && SetConsoleTextAttribute(out, 7) && put(out, "type hello: "));
    CHECK(ReadConsoleW(in, line, 64, &n, 0));
    CHECK(n == 7 && line[0] == 'h' && line[4] == 'o' && line[5] == '\r' && line[6] == '\n');
    // Short buffers get the line in parts, CR and LF as well.
    char part[4];
    U sum = 0;
    CHECK(put(out, "again: ") && ReadConsoleA(in, part, 4, &n, 0) && n == 4 && part[0] == 'h' && part[3] == 'l');
    CHECK(ReadConsoleW(in, line, 2, &n, 0) && n == 2 && line[0] == 'o' && line[1] == '\r');
    CHECK(ReadConsoleW(in, line, 2, &n, 0) && n == 1 && line[0] == '\n');
    // A character outside the first plane has two halves.
    // It is in the clipboard for whoever cannot type it.
    const H global = GlobalAlloc(2, 6);
    W *smile = GlobalLock(global);
    CHECK(smile);
    smile[0] = 0xd83d, smile[1] = 0xde00, smile[2] = 0;
    GlobalUnlock(global);
    const H owner = CreateWindowExW(0, L"STATIC", 0, 0, 0, 0, 1, 1, 0, 0, 0, 0);
    CHECK(owner && OpenClipboard(owner) && EmptyClipboard() && SetClipboardData(13, global) && CloseClipboard());
    CHECK(DestroyWindow(owner));
    CHECK(put(out, "paste the smile: "));
    CHECK(ReadConsoleW(in, line, 1, &n, 0) && n == 1 && line[0] == 0xd83d);
    CHECK(ReadConsoleW(in, line, 1, &n, 0) && n == 1 && line[0] == 0xde00);
    CHECK(ReadConsoleW(in, line, 1, &n, 0) && n == 1 && line[0] == '\r');
    // Nothing of a line is kept for the next one if the buffer cannot be written.
    CHECK(ReadConsoleW(in, line, 1, &n, 0) && n == 1 && line[0] == '\n');
    CHECK(put(out, "only Enter: ") && !ReadConsoleW(in, (void *)16, 1, &n, 0));
    CHECK(put(out, "type x: ") && ReadConsoleW(in, line, 1, &n, 0) && n == 1 && line[0] == 'x');
    CHECK(ReadConsoleW(in, line, 64, &n, 0) && n == 2 && line[0] == '\r' && line[1] == '\n');
    CHECK(!ReadConsoleA(out + 1000, part, 4, &sum, 0) && GetLastError() == 6);
    CHECK(put(out, "press Ctrl+C\r\n"));
    Sleep(60000);
    put(out, "TALK LOST\r\n");
}
static void nowhere(void) {
    static char block[65536];
    const U type_in = GetFileType(in), type_out = GetFileType(out), begin = GetTickCount();
    U done, failed = 0;
    for (U i = 0; i < sizeof block; ++i) block[i] = 'x';
    for (int i = 0; i < 16; ++i) {
        failed += !WriteFile(out, block, sizeof block, &done, 0);
        failed += !WriteFile(err, block, sizeof block, &done, 0);
    }
    const int got = ReadFile(in, block, 10, &done, 0);
    const U ms = GetTickCount() - begin;
    const H file = CreateFileW(L"C:\\nowhere.txt", 0x40000000, 0, 0, 2, 0x80, 0);
    put(file, "NOWHERE in="), put(file, number(type_in)), put(file, " out="), put(file, number(type_out));
    put(file, " failed="), put(file, number(failed)), put(file, " read="), put(file, number((U)got)), put(file, "/"), put(file, number(got ? done : 0));
    put(file, " ms="), put(file, number(ms)), put(file, "\n"), CloseHandle(file);
}
static void copy(void) {
    static char block[10000];
    U n, done;
    CHECK(GetFileType(in) != 2 && GetFileType(out) != 2);
    while (ReadFile(in, block, sizeof block, &n, 0) && n)
        for (U at = 0; at < n; at += done)
            if (!WriteFile(out, block + at, n - at, &done, 0) || !done) ExitProcess(1);
}
static U start(const W *program, W *line) {
    static struct { U size; W *text[3]; U numbers[7], flags; uint16_t show, more; void *data; H handles[3]; } startup;
    struct { H process, thread; U ids[2]; } process;
    U code = 0;
    startup.size = sizeof startup;
    CHECK(CreateProcessW(program, line, 0, 0, 1, 0, 0, 0, &startup, &process));
    CHECK(!WaitForSingleObject(process.process, 60000) && GetExitCodeProcess(process.process, &code));
    CloseHandle(process.process), CloseHandle(process.thread);
    return code;
}
static void parent(void) {
    static W self[300], shell[] = L"cmd /c echo from cmd", flood[] = L"x flood";
    CHECK(put(out, "parent first\r\n") && !start(0, shell));
    CHECK(GetModuleFileNameW(0, self, 300) && !start(self, flood) && put(out, "parent last\r\n"));
}
void mainCRTStartup(void) {
    in = GetStdHandle((U)-10), out = GetStdHandle((U)-11), err = GetStdHandle((U)-12);
    const W *c = GetCommandLineW();
    if (*c == '"') while (*++c && *c != '"') {}
    while (*c && *c != ' ') ++c;
    while (*c == ' ') ++c;
    switch (*c) {
    case 't': talk(); break;
    case 'c': if (c[2] == 'd') ExitProcess((U)-1); copy(); break;
    case 'l': ExitProcess((U)-3);
    case 'b': ExitProcess(0xc0000005);
    case 'p': parent(); break;
    case 'f': for (U i = 0; i < 10000; ++i) CHECK(put(out, "flood 12\r\n")); break;
    default: nowhere();
    }
    ExitProcess(0);
}
