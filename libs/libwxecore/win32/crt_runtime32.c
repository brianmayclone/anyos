// SPDX-License-Identifier: MIT
// PE32 CRT: files by wide name, characters and texts of errors that the
// runtime of .NET imports next to the common functions.
#include "runtime.h"
extern int *_errno(void);
extern int iswctype(u16, u16);
extern int strerror_s(char *, size_t, int);
extern char *strerror(int);
extern void *__acrt_iob_func(unsigned);
extern int fprintf(void *, const char *, ...);
extern __declspec(noreturn) void abort(void);
int __stdcall DeleteFileW(const u16 *);
int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
u32 __stdcall GetLastError(void);

static int file_result(int done) {
    if (done) return 0;
    const u32 e = GetLastError();
    *_errno() = e == 2 || e == 3 ? 2 : e == 80 || e == 183 ? 17 : 13;
    return -1;
}
CRT int _wremove(const u16 *path) { return file_result(DeleteFileW(path)); }
CRT int _wunlink(const u16 *path) { return _wremove(path); }
CRT int _wrename(const u16 *from, const u16 *to) { return file_result(MoveFileExW(from, to, 2)); }

CRT int iswascii(u16 c) { return c < 128; }
CRT int iswupper(u16 c) { return iswctype(c, 1); }
CRT int iswlower(u16 c) { return iswctype(c, 2); }

CRT size_t __strncnt(const char *text, size_t limit) {
    size_t n = 0;
    while (n < limit && text[n]) ++n;
    return n;
}
CRT int _wcserror_s(u16 *out, size_t room, int error) {
    char text[96];
    if (!out || !room) return *_errno() = 22;
    strerror_s(text, sizeof text, error);
    size_t i = 0;
    for (; i + 1 < room && text[i]; ++i) out[i] = (u8)text[i];
    out[i] = 0;
    return 0;
}
CRT int _flushall(void) { return 0; } // streams write through

CRT void perror(const char *prefix) {
    const int code = *_errno();
    void *err = __acrt_iob_func(2);
    if (prefix && *prefix) fprintf(err, "%s: %s\n", prefix, strerror(code));
    else fprintf(err, "%s\n", strerror(code));
}

CRT __declspec(noreturn) void _wassert(const u16 *expression, const u16 *file, unsigned line) {
    fprintf(__acrt_iob_func(2), "Assertion failed: %ls, file %ls, line %u\n", expression, file, line);
    abort();
}
