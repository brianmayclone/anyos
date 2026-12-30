// SPDX-License-Identifier: MIT
// WXE PE64 #2848. A nonzero exit code identifies the failed line.
#include <stdint.h>
#define I __declspec(dllimport)
I void __stdcall ExitProcess(unsigned);
I int __stdcall DeleteFileA(const char *);
I uintptr_t __stdcall GetStdHandle(int);
I int __stdcall SetStdHandle(int, uintptr_t);
I unsigned __stdcall GetLastError(void);
I unsigned __stdcall GetFileType(uintptr_t);
I uintptr_t _get_osfhandle(int);
I int _open(const char *, int, ...);
I int _close(int);
I int _read(int, void *, unsigned);
I int _write(int, const void *, unsigned);
I long _lseek(int, long, int);
I int _setmode(int, int);
I int _dup2(int, int);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { ERR = -12, WRITE = 1, APPEND = 8, CREATE = 0x100, EXCLUSIVE = 0x400,
       TEXT = 0x4000, BINARY = 0x8000 };
static const char name[] = "C:\\Users\\Public\\dup2848-64.tmp";

void mainCRTStartup(void) {
    uintptr_t original = GetStdHandle(ERR);
    CHECK(original && original != UINTPTR_MAX);
    int fd = _open(name, WRITE | CREATE | EXCLUSIVE | APPEND | TEXT, 0x180);
    CHECK(fd > 2);
    uintptr_t source = _get_osfhandle(fd);
    CHECK(source && source != UINTPTR_MAX && source != original);
    CHECK(SetStdHandle(ERR, source));
    CHECK(GetStdHandle(ERR) == source);
    CHECK(_get_osfhandle(2) == source);
    CHECK(!SetStdHandle(-13, original) && GetLastError() == 87);
    CHECK(GetStdHandle(-9) == UINTPTR_MAX && GetLastError() == 87);
    CHECK(SetStdHandle(ERR, original));
    CHECK(GetStdHandle(ERR) == original);

    CHECK(_write(fd, "A", 1) == 1);
    CHECK(!_dup2(fd, 2));
    uintptr_t copy = GetStdHandle(ERR);
    CHECK(copy && copy != UINTPTR_MAX && copy != source && copy != original);
    CHECK(_get_osfhandle(2) == copy);
    uintptr_t previous = copy;
    CHECK(!_dup2(fd, 2));
    copy = GetStdHandle(ERR);
    CHECK(copy != previous && copy != source && GetFileType(copy) == 1);
    CHECK(!GetFileType(previous));
    CHECK(_get_osfhandle(2) == copy);
    CHECK(_setmode(fd, BINARY) == TEXT);
    CHECK(!_close(fd));
    CHECK(GetStdHandle(ERR) == copy);
    CHECK(_lseek(2, 0, 0) == 0);
    CHECK(_write(2, "B\n", 2) == 2);
    CHECK(_setmode(2, BINARY) == TEXT);
    CHECK(_lseek(2, 0, 0) == 0);
    CHECK(_write(2, "C\n", 2) == 2);
    CHECK(!_close(2));
    CHECK(!GetFileType(copy));
    CHECK(GetStdHandle(ERR) == UINTPTR_MAX);
    CHECK(_get_osfhandle(2) == UINTPTR_MAX);
    CHECK(SetStdHandle(ERR, original));
    CHECK(GetStdHandle(ERR) == original);

    static const char expected[] = "AB\r\nC\n";
    char data[sizeof expected];
    fd = _open(name, BINARY);
    CHECK(fd > 2);
    CHECK(_read(fd, data, sizeof data) == (int)sizeof expected - 1);
    for (unsigned i = 0; i < sizeof expected - 1; ++i) CHECK(data[i] == expected[i]);
    CHECK(!_read(fd, data, 1));
    CHECK(!_close(fd));
    CHECK(DeleteFileA(name));
    ExitProcess(0);
}
