// SPDX-License-Identifier: MIT
// The same UCRT imports in both widths. Exit zero or the failed source line.
#include <stdint.h>
typedef unsigned U;
typedef void (__cdecl *Handler)(int);
typedef void (__cdecl *Invalid)(const unsigned short *, const unsigned short *, const unsigned short *, U, uintptr_t);
typedef struct Stream Stream;
#define I __declspec(dllimport)
I void __stdcall ExitProcess(U);
I int __stdcall DeleteFileA(const char *);
I int *_errno(void);
I Invalid _set_invalid_parameter_handler(Invalid);
I int _open(const char *, int, ...);
I int _close(int);
I int _read(int, void *, U);
I int _write(int, const void *, U);
I uintptr_t __stdcall GetStdHandle(int);
I int __stdcall SetStdHandle(int, uintptr_t);
I Stream *_fdopen(int, const char *);
I int _fileno(Stream *);
I long _lseek(int, long, int);
I int _setmode(int, int);
I int _dup2(int, int);
I Stream *__acrt_iob_func(U);
I Stream *fopen(const char *, const char *);
I int fputs(const char *, Stream *);
I unsigned short fputwc(unsigned short, Stream *);
I void setbuf(Stream *, char *);
I int fclose(Stream *);
I Handler signal(int, Handler);
I int raise(int);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ERROR(call, code) do { *_errno() = 0; CHECK((call) == -1 && *_errno() == (code)); } while (0)
enum { WRITE = 1, APPEND = 8, CREATE = 0x100, EXCLUSIVE = 0x400, TEXT = 0x4000, BINARY = 0x8000 };
#ifdef _M_IX86
static const char name[] = "C:\\Users\\Public\\io-signal32.tmp";
#else
static const char name[] = "C:\\Users\\Public\\io-signal64.tmp";
#endif

// Let the CRT report invalid descriptors and signal numbers to the caller.
static void __cdecl invalid(const unsigned short *e, const unsigned short *fn,
                            const unsigned short *file, U line, uintptr_t reserved) {
    (void)e; (void)fn; (void)file; (void)line; (void)reserved;
}

static void descriptors(void) {
    int fd = _open(name, WRITE | CREATE | EXCLUSIVE | APPEND | BINARY, 0x180);
    CHECK(fd > 2);
    CHECK(_dup2(fd, fd) == 0);
    ERROR(_dup2(-1, -1), 9);
    ERROR(_dup2(fd, -1), 9);
    ERROR(_setmode(-1, BINARY), 9);
    ERROR(_setmode(fd, 0x1234), 22);
    CHECK(_setmode(fd, TEXT) == BINARY);
    CHECK(_write(fd, "A\n", 2) == 2);
    CHECK(_setmode(fd, BINARY) == TEXT);
    CHECK(_lseek(fd, 0, 0) == 0 && _write(fd, "B\n", 2) == 2);
    CHECK(_setmode(fd, TEXT) == BINARY);
    CHECK(!_dup2(fd, 2) && !_dup2(2, 2));
    // The duplicate keeps its mode and owns a live handle after the source closes.
    CHECK(_setmode(fd, BINARY) == TEXT && !_close(fd));
    ERROR(_dup2(-1, 2), 9);
    CHECK(_lseek(2, 0, 0) == 0);
    CHECK(_write(2, "C\n", 2) == 2);
    CHECK(_setmode(2, BINARY) == TEXT);
    CHECK(_lseek(2, 0, 0) == 0 && _write(2, "D\n", 2) == 2);
    CHECK(_lseek(2, 0, 0) == 0 && fputs("G\n", __acrt_iob_func(2)) >= 0);
    Stream *alias = _fdopen(2, "wb");
    CHECK(alias && _fileno(alias) == 2);
    int next = _open(name, WRITE | APPEND | TEXT);
    CHECK(next > 2 && !_dup2(next, 2) && !_close(next));
    CHECK(_lseek(2, 0, 0) == 0);
    CHECK(fputwc('H', alias) == 'H');
    CHECK(fputwc('Z', alias) == 'Z');
    CHECK(fputs("\n", alias) >= 0);
    uintptr_t out = GetStdHandle(-11);
    CHECK(SetStdHandle(-11, GetStdHandle(-12)));
    CHECK(!fclose(alias));
    ERROR(_fileno(__acrt_iob_func(2)), 9);
    CHECK(_write(1, "I", 1) == 1 && !_close(1));
    CHECK(SetStdHandle(-11, out));
    CHECK(_dup2(2, 2) == -1);
    ERROR(_setmode(2, BINARY), 9);
}

I int fflush(Stream *);
I int feof(Stream *);
I int ungetc(int, Stream *);
I int fgetc(Stream *);
static void streams(void) {
    char buffer[514];
    buffer[0] = 11;
    buffer[513] = 12;
    Stream *s = fopen(name, "ab");
    CHECK(s);
    setbuf(s, buffer + 1);
    CHECK(fputs("E\n", s) >= 0 && !fclose(s));
    CHECK(buffer[0] == 11 && buffer[513] == 12);
    s = fopen(name, "ab");
    CHECK(s);
    setbuf(s, 0);
    CHECK(fputs("F\n", s) >= 0 && !fclose(s));

    // Check the physical bytes including every inserted CR and the exact EOF.
    static const char expected[] = "A\r\nB\nC\r\nD\nG\nHZ\r\nIE\nF\n";
    int fd = _open(name, BINARY);
    CHECK(fd >= 0);
    char data[sizeof expected];
    CHECK(_read(fd, data, sizeof data) == (int)sizeof expected - 1);
    for (U i = 0; i < sizeof expected - 1; ++i) CHECK(data[i] == expected[i]);
    CHECK(!_read(fd, data, 1) && !_close(fd));
    fd = _open(name, BINARY);
    CHECK(fd > 2 && !_dup2(fd, 0) && !_close(fd));
    Stream *input = _fdopen(0, "rb");
    CHECK(input && _lseek(0, 0, 2) == (long)sizeof expected - 1);
    CHECK(fgetc(input) == -1 && feof(input));
    CHECK(_setmode(0, BINARY) == BINARY && feof(input));
    CHECK(ungetc('X', input) == 'X');
    CHECK(_setmode(0, TEXT) == BINARY && fgetc(input) == 'X');
    CHECK(fgetc(input) == -1 && feof(input));
    CHECK(fputs("no", input) < 0 && fflush(input) == -1);
    fd = _open(name, BINARY);
    CHECK(fd > 2 && !_dup2(fd, 0) && !_close(fd));
    CHECK(!fflush(input) && !feof(input) && fgetc(input) == 'A');
    CHECK(!fclose(input));
    CHECK(DeleteFileA(name));
}

static volatile int calls, received;
static void __cdecl catch_signal(int number) {
    ++calls;
    received = number;
}

static void signals(void) {
    const Handler ignore = (Handler)(uintptr_t)1;
    const Handler error = (Handler)UINTPTR_MAX;
    CHECK(!signal(15, catch_signal));
    CHECK(!raise(15) && calls == 1 && received == 15);
    // signal returns the previous handler. An ordinary handler resets to default.
    CHECK(!signal(15, ignore));
    CHECK(!raise(15) && !raise(15) && calls == 1);
    CHECK(signal(15, catch_signal) == ignore);
    *_errno() = 0;
    CHECK(signal(999, catch_signal) == error && *_errno() == 22);
    ERROR(raise(999), 22);
    CHECK(signal(15, 0) == catch_signal && calls == 1);
}

void mainCRTStartup(void) {
    Invalid old = _set_invalid_parameter_handler(invalid);
    signals();
    descriptors();
    streams();
    CHECK(_set_invalid_parameter_handler(old) == invalid);
    ExitProcess(0);
}
