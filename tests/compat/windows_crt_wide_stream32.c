// SPDX-License-Identifier: MIT
// Exercise the PE32 CRT stdio API set without reading from a real console.
// Exit zero on success or the source line of the first failed check.
#include <stdint.h>
typedef struct Stream Stream;
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(unsigned);
I int __stdcall DeleteFileA(const char *);
I Stream *__acrt_iob_func(unsigned);
I Stream *fopen(const char *, const char *);
I Stream *freopen(const char *, const char *, Stream *);
I int freopen_s(Stream **, const char *, const char *, Stream *);
I int fflush(Stream *);
I int fseek(Stream *, long, int);
I long ftell(Stream *);
I int fclose(Stream *);
I int feof(Stream *);
I int _fileno(Stream *);
I int _commit(int);
I Stream *_fdopen(int, const char *);
I int _sopen_s(int *, const char *, int, int, int);
I int _chsize(int, long);
I int _read(int, void *, unsigned);
I long _lseek(int, long, int);
I int _close(int);
I int putc(int, Stream *);
I int putchar(int);
I int getchar(void);
I uint16_t fputwc(uint16_t, Stream *);
I uint16_t fgetwc(Stream *);
I uint16_t ungetwc(uint16_t, Stream *);

static const char path[] = "wide-stream32.tmp";

static void redirected(void) {
    Stream *out = __acrt_iob_func(1), *in = __acrt_iob_func(0), *opened = 0;
    CHECK(out && in && out != in);
    CHECK(freopen(path, "wb", out) == out);
    CHECK(fputwc(0x1234, out) == 0x1234 && !fflush(out) && ftell(out) == 2);
    CHECK(freopen(path, "r+b", out) == out);
    CHECK(fgetwc(out) == 0x1234 && fgetwc(out) == UINT16_MAX);
    CHECK(!freopen_s(&opened, path, "wb", out) && opened == out);
    CHECK(putchar('A') == 'A' && putc('\r', out) == '\r');
    CHECK(putchar('\n') == '\n' && putc('B', out) == 'B');
    CHECK(!fflush(out) && !_commit(_fileno(out)));
    CHECK(freopen(path, "r+b", out) == out);
    CHECK(fgetwc(out) == 0x0d41 && !fseek(out, 0, 0));
    CHECK(putc('A', out) == 'A' && !fclose(out));
    CHECK(freopen(path, "rb", in) == in);
    CHECK(getchar() == 'A' && getchar() == '\r' && getchar() == '\n' && getchar() == 'B');
    CHECK(getchar() == -1 && feof(in));

    // The same bytes in text mode yield only one newline. Reopen resets EOF.
    CHECK(!freopen_s(&opened, path, "rt", in) && opened == in && !feof(in));
    CHECK(fgetwc(in) == 'A' && ungetwc('X', in) == 'X' && fgetwc(in) == 'X');
    CHECK(ungetwc(0xe4, in) == 0xe4 && fgetwc(in) == 0xe4);
    CHECK(fgetwc(in) == '\n' && fgetwc(in) == 'B');
    CHECK(fgetwc(in) == UINT16_MAX && feof(in));
    CHECK(ungetwc('Z', in) == 'Z' && !feof(in) && fgetwc(in) == 'Z');
    CHECK(fgetwc(in) == UINT16_MAX && feof(in));

    // Both FILE objects share descriptor zero. Reopening the alias must
    // clear stdin's EOF and switch the stream to UTF-16 binary reads.
    Stream *alias = _fdopen(0, "rt");
    CHECK(alias && alias != in && _fileno(alias) == 0);
    CHECK(!freopen_s(&opened, path, "rb", alias) && opened == alias);
    CHECK(!feof(in) && fgetwc(in) == 0x0d41 && fgetwc(alias) == 0x420a);
    CHECK(fgetwc(alias) == UINT16_MAX && feof(alias));
    CHECK(!freopen_s(&opened, path, "rt", in) && opened == in);
    CHECK(!feof(alias) && fgetwc(alias) == 'A' && fgetwc(alias) == '\n');
    CHECK(ungetwc('Y', alias) == 'Y');
    CHECK(!freopen_s(&opened, path, "rb", in) && opened == in);
    CHECK(fgetwc(alias) == 0x0d41 && _fileno(in) == 0);
    CHECK(!fclose(alias)); // also closes descriptor zero
}

static void binary(void) {
    Stream *s = fopen(path, "wb");
    CHECK(s && putc(0xac, s) == 0xac && putc(0x20, s) == 0x20);
    CHECK(putc(0, s) == 0 && putc(0, s) == 0 && !fflush(s));
    CHECK(freopen(path, "rb", s) == s);
    CHECK(fgetwc(s) == 0x20ac && ungetwc(0x20ac, s) == 0x20ac);
    CHECK(fgetwc(s) == 0x20ac && fgetwc(s) == 0);
    CHECK(ungetwc(0x441, s) == 0x441 && ftell(s) == 2);
    CHECK(ungetwc('X', s) == UINT16_MAX && fgetwc(s) == 0x441 && ftell(s) == 4);
    CHECK(ungetwc(UINT16_MAX, s) == UINT16_MAX);
    CHECK(fgetwc(s) == UINT16_MAX && feof(s) && !fclose(s));
}

static void resize_file(void) {
    enum { BINARY = 0x8000, UPDATE = 2, DENY_NONE = 0x40 };
    int fd = 123;
    CHECK(_sopen_s(&fd, path, BINARY | 3, DENY_NONE, 0) == 22 && fd == -1);
    CHECK(!_sopen_s(&fd, path, BINARY | UPDATE, DENY_NONE, 0) && fd > 2);
    CHECK(_lseek(fd, 0, 2) == 4 && _lseek(fd, 1, 0) == 1);
    CHECK(_chsize(fd, -1) == -1 && _lseek(fd, 0, 1) == 1);
    CHECK(_lseek(fd, 0, 2) == 4 && _lseek(fd, 1, 0) == 1);
    CHECK(!_chsize(fd, 2) && _lseek(fd, 0, 1) == 1);
    CHECK(!_commit(fd) && !_close(fd));
    unsigned char bytes[4];
    CHECK(!_sopen_s(&fd, path, BINARY, DENY_NONE, 0));
    CHECK(_read(fd, bytes, sizeof bytes) == 2 && bytes[0] == 0xac && bytes[1] == 0x20);
    CHECK(!_read(fd, bytes, 1) && !_close(fd));
    CHECK(_chsize(-1, 1) == -1 && _commit(-1) == -1);
}

void mainCRTStartup(void) {
    redirected();
    binary();
    resize_file();
    CHECK(DeleteFileA(path));
    Stream *out = __acrt_iob_func(2), *opened = out;
    CHECK(freopen_s(&opened, path, "rb", out) != 0 && !opened);
    int fd = 123;
    CHECK(_sopen_s(&fd, path, 0x8000, 0x40, 0) != 0 && fd == -1);
    ExitProcess(0);
}
