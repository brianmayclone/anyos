// SPDX-License-Identifier: MIT
// CRT descriptors in text mode, for appending, over pipes, and with the
// permissions of Unix programs. The exit code is the failed line.
#include <stdint.h>
#define CRT __declspec(dllimport)
#define API CRT __stdcall
API __declspec(noreturn) void ExitProcess(uint32_t);
API int DeleteFileW(const uint16_t *);
API uint32_t GetFileAttributesW(const uint16_t *);
API int SetFileAttributesW(const uint16_t *, uint32_t);
API int CreatePipe(uintptr_t *, uintptr_t *, const void *, uint32_t);
CRT int _open(const char *, int, ...);
CRT int _wopen(const uint16_t *, int, ...);
CRT int _sopen(const char *, int, int, ...);
CRT int _read(int, void *, unsigned);
CRT int _write(int, const void *, unsigned);
CRT int _close(int);
CRT int _dup(int);
CRT long _lseek(int, long, int);
CRT int _open_osfhandle(intptr_t, int);
CRT int _set_fmode(int);
CRT int *__p__fmode(void);
CRT int *_errno(void);
CRT void *fopen(const char *, const char *);
CRT size_t fwrite(const void *, size_t, size_t, void *);
CRT int fclose(void *);
enum { RDONLY, WRONLY, RDWR, APPEND = 8, TEMPORARY = 0x40, CREAT = 0x100, TRUNC = 0x200, EXCL = 0x400, TEXT = 0x4000, BINARY = 0x8000 };
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FILE_A "C:\\wxe-modes.txt"
#define FILE_W L"C:\\wxe-modes.txt"
static char got[4096];
// The bytes of the file as they are.
static int holds(const char *text, int n) {
    const int fd = _open(FILE_A, RDONLY | BINARY);
    const int size = _read(fd, got, sizeof got);
    if (_close(fd) || size != n) return 0;
    while (n--) if (got[n] != text[n]) return 0;
    return 1;
}
static int is(const char *text, int n) {
    while (n--) if (got[n] != text[n]) return 0;
    return 1;
}
void mainCRTStartup(void) {
    DeleteFileW(FILE_W);
    // A lock file as Git makes it: 0666, not there yet, no mode named.
    int fd = _wopen(FILE_W, RDWR | CREAT | EXCL, 0666);
    CHECK(fd > 2 && !(GetFileAttributesW(FILE_W) & 1));
    CHECK(_wopen(FILE_W, RDWR | CREAT | EXCL, 0666) == -1 && *_errno() == 17);
    // Text is the default.
    CHECK(_write(fd, "a\nbc\n", 5) == 5 && !_close(fd) && holds("a\r\nbc\r\n", 7));
    CHECK((fd = _open(FILE_A, RDONLY)) > 2);
    CHECK(_read(fd, got, 100) == 5 && is("a\nbc\n", 5) && !_read(fd, got, 100));
    // A CR at the end of a block belongs to the LF behind it.
    CHECK(!_lseek(fd, 0, 0) && _read(fd, got, 2) == 2 && is("a\n", 2) && _read(fd, got, 1) == 1 && got[0] == 'b');
    CHECK(!_close(fd));
    // Appending does not care about the position, the copy neither.
    CHECK((fd = _open(FILE_A, WRONLY | APPEND | BINARY)) > 2 && !_lseek(fd, 0, 0) && _write(fd, "x\r\ry\032z\n", 7) == 7);
    const int copy = _dup(fd);
    CHECK(copy > 2 && !_lseek(copy, 0, 0) && _write(copy, "!", 1) == 1 && !_close(copy) && !_close(fd));
    CHECK(holds("a\r\nbc\r\nx\r\ry\032z\n!", 15));
    // Ctrl+Z ends a text until the program moves away. A single CR stays.
    CHECK((fd = _open(FILE_A, RDONLY | TEXT)) > 2 && _read(fd, got, 100) == 9 && is("a\nbc\nx\r\ry", 9) && !_read(fd, got, 9));
    CHECK(_lseek(fd, 12, 0) == 12 && _read(fd, got, 9) == 3 && is("z\n!", 3) && !_close(fd));
    // More than one block.
    static char lines[3000];
    for (int i = 0; i < 3000; ++i) lines[i] = '\n';
    CHECK((fd = _sopen(FILE_A, WRONLY | TRUNC | TEXT, 0x40)) > 2 && _write(fd, lines, 3000) == 3000 && _lseek(fd, 0, 1) == 6000 && !_close(fd));
    // Each call reads one block, which gets shorter by its CRs.
    int sum = 0, n;
    CHECK((fd = _open(FILE_A, RDONLY)) > 2);
    while ((n = _read(fd, got, 4095)) > 0) {
        for (int i = 0; i < n; ++i) CHECK(got[i] == '\n');
        sum += n;
    }
    CHECK(!n && sum == 3000 && !_close(fd));
    // _fmode changes the default, for streams as well.
    CHECK(!_set_fmode(BINARY) && *__p__fmode() == BINARY);
    CHECK((fd = _open(FILE_A, WRONLY | CREAT | TRUNC, 0600)) > 2 && _write(fd, "1\n", 2) == 2 && !_close(fd) && holds("1\n", 2));
    void *stream = fopen(FILE_A, "w");
    CHECK(stream && fwrite("2\n", 1, 2, stream) == 2 && !fclose(stream) && holds("2\n", 2));
    CHECK((stream = fopen(FILE_A, "wt")) && fwrite("2\n", 1, 2, stream) == 2 && !fclose(stream) && holds("2\r\n", 3));
    CHECK(!_set_fmode(TEXT) && (stream = fopen(FILE_A, "w")) && fwrite("3\n", 1, 2, stream) == 2 && !fclose(stream) && holds("3\r\n", 3));
    // Without the right to write the new file is read-only, but this descriptor writes.
    CHECK(DeleteFileW(FILE_W) && (fd = _open(FILE_A, WRONLY | CREAT, 0444)) > 2 && _write(fd, "r", 1) == 1 && !_close(fd));
    CHECK(GetFileAttributesW(FILE_W) & 1 && _open(FILE_A, WRONLY) == -1 && *_errno() == 13);
    CHECK(SetFileAttributesW(FILE_W, 0x80) && DeleteFileW(FILE_W));
    CHECK(_open(FILE_A, RDONLY) == -1 && *_errno() == 2 && _close(-1) == -1 && *_errno() == 9);
    // A temporary file goes with its last descriptor.
    CHECK((fd = _open(FILE_A, RDWR | CREAT | TEMPORARY, 0600)) > 2 && _write(fd, "t", 1) == 1 && !_close(fd));
    CHECK(GetFileAttributesW(FILE_W) == UINT32_MAX);
    // Pipes: a CR without its LF is held back, the closed end is the end of the file.
    uintptr_t from, to;
    CHECK(CreatePipe(&from, &to, 0, 0));
    const int in = _open_osfhandle((intptr_t)from, TEXT), out = _open_osfhandle((intptr_t)to, 0);
    CHECK(in > 2 && out > 2 && _write(out, "p\r\nq\rs", 6) == 6);
    CHECK(_read(in, got, 5) == 4 && is("p\nq\r", 4) && _read(in, got, 5) == 1 && got[0] == 's');
    CHECK(!_close(out) && !_read(in, got, 5) && !_close(in));
    CHECK(_open_osfhandle(0x7ffffff0, 0) == -1 && *_errno() == 9);
    ExitProcess(0);
}
