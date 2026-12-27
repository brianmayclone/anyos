// SPDX-License-Identifier: MIT
// C runtime functions that MinGW programs such as Git import (PE32+): scanning
// a stream, characters byte by byte, the program's path and starting programs.
// The exit code is 0 or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define I __declspec(dllimport)
typedef struct Stream Stream;
typedef struct { unsigned value; uint16_t left, width; } State;
I __declspec(noreturn) void ExitProcess(unsigned);
I int *_errno(void);
I Stream *_wfopen(const wchar_t *, const wchar_t *);
I int fclose(Stream *);
I int fputs(const char *, Stream *);
I int fgetc(Stream *);
I int _wremove(const wchar_t *);
I int __stdio_common_vfscanf(uint64_t, Stream *, const char *, void *, __builtin_va_list);
I void setbuf(Stream *, char *);
I void perror(const char *);
I int _getmaxstdio(void);
I int _setmaxstdio(int);
I char *_getcwd(char *, int);
I void free(void *);
I size_t mbrtowc(wchar_t *, const char *, size_t, State *);
I size_t mbrlen(const char *, size_t, State *);
I const char *setlocale(int, const char *);
I wchar_t **__p__wpgmptr(void);
I intptr_t _spawnv(int, const char *, const char *const *);
I intptr_t _spawnvp(int, const char *, const char *const *);
I intptr_t _execl(const char *, const char *, ...);
I const char *GetCommandLineA(void);
I uintptr_t CreateRemoteThread(uintptr_t, void *, size_t, void *, void *, unsigned, unsigned *);
I uintptr_t GetCurrentProcess(void);
I unsigned WaitForSingleObject(uintptr_t, unsigned);
I int GetExitCodeThread(uintptr_t, unsigned *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
int _fltused;
static int scan(Stream *s, const char *format, ...) {
    __builtin_va_list list;
    __builtin_va_start(list, format);
    const int n = __stdio_common_vfscanf(0, s, format, 0, list);
    __builtin_va_end(list);
    return n;
}
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static unsigned thread(void *value) { return (unsigned)(uintptr_t)value + 1; }
static char path[1024];
void mainCRTStartup(void) {
    const char *line = GetCommandLineA();
    for (const char *p = line; *p; ++p) {
        if (same(p, "seven")) ExitProcess(7);
    }
    static const wchar_t name[] = L"C:\\Users\\Public\\crt-streams.txt";
    Stream *s = _wfopen(name, L"w");
    CHECK(s);
    setbuf(s, 0);
    CHECK(fputs("4711 host.example\n1e5 0x1f rest\nlast", s) >= 0 && !fclose(s));
    for (int mode = 0; mode < 2; ++mode) {
        uint64_t number = 0;
        char text[32] = "", c = 0;
        double value = 0;
        int hex = 0;
        CHECK((s = _wfopen(name, mode ? L"rb" : L"r")) != 0);
        CHECK(scan(s, "%llu%c%31s", &number, &c, text) == 3 && number == 4711 && c == ' ' && same(text, "host.example"));
        CHECK(fgetc(s) == (mode ? '\r' : '\n')); // the stream stands right behind
        CHECK(scan(s, "%lf %i", &value, &hex) == 2 && value == 100000 && hex == 31);
        CHECK(fgetc(s) == ' ' && scan(s, "%d", &hex) == 0 && fgetc(s) == 'r');
        CHECK(scan(s, "%*s %31s", text) == 1 && same(text, "last"));
        CHECK(scan(s, "%31s", text) == -1 && !fclose(s));
    }
    CHECK(!_wremove(name));
    // C locale: a byte is a character. UTF-8: pieces are kept.
    wchar_t w = 0;
    State state = {0};
    CHECK(mbrtowc(&w, "\xe4", 1, &state) == 1 && w == 0xe4 && !mbrtowc(&w, "", 1, &state) && !w);
    CHECK(setlocale(0, ".UTF-8"));
    CHECK(mbrtowc(&w, "\xe2", 1, &state) == (size_t)-2 && mbrtowc(&w, "\x82", 1, &state) == (size_t)-2);
    CHECK(mbrtowc(&w, "\xacx", 2, &state) == 1 && w == 0x20ac);
    CHECK(mbrlen("\xc3\xa4z", 3, 0) == 2 && mbrlen("z", 1, 0) == 1 && mbrlen("\xf0\x9f\x98\x80", 4, 0) == 4);
    *_errno() = 0;
    CHECK(mbrtowc(&w, "\xff", 1, &state) == (size_t)-1 && *_errno() == 42 && mbrtowc(&w, "a", 1, &state) == 1);
    CHECK(setlocale(0, "C"));
    // Directory, program and limits.
    char *own = _getcwd(0, 0);
    CHECK(own && own[1] == ':' && _getcwd(path, sizeof path) == path && same(own, path));
    CHECK(!_getcwd(path, 2) && *_errno() == 34);
    free(own);
    const wchar_t *program = *__p__wpgmptr();
    int n = 0;
    while (program[n]) ++n;
    CHECK(n > 8 && program[n - 4] == '.' && (program[n - 3] | 32) == 'e');
    CHECK(_getmaxstdio() == 512 && _setmaxstdio(1024) == 1024 && _getmaxstdio() == 1024 && _setmaxstdio(1) == -1);
    *_errno() = 2;
    perror("crt");
    // Programs.
    for (int i = 0; i <= n; ++i) path[i] = (char)program[i];
    const char *seven[] = {"crtstr64.exe", "seven", 0}, *none[] = {0};
    CHECK(_spawnv(0, path, seven) == 7);
    CHECK(_spawnv(0, "C:\\no such\\program.exe", seven) == -1 && *_errno() == 2);
    CHECK(_execl("C:\\no such\\program.exe", "program", "one", (char *)0) == -1 && *_errno() == 2);
    CHECK(_spawnvp(0, "no-such-program", seven) == -1 && *_errno() == 2 && _spawnv(0, path, none) == -1);
    unsigned id = 0, code = 0;
    const uintptr_t t = CreateRemoteThread(GetCurrentProcess(), 0, 0, thread, (void *)4, 0, &id);
    CHECK(t && id && !WaitForSingleObject(t, 5000) && GetExitCodeThread(t, &code) && code == 5);
    CHECK(!CreateRemoteThread(0, 0, 0, thread, 0, 0, 0));
    ExitProcess(0);
}
