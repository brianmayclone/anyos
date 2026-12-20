// SPDX-License-Identifier: MIT
// Win64 UCRT file streams. Match the first three FILE fields exposed by
// _get_stream_buffer_pointers and the shared legacy standard-stream stride.
#include <stddef.h>
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define CRT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
IMPORT int *_errno(void);
#define crt_errno (*_errno())
IMPORT void *calloc(size_t, size_t);
IMPORT void free(void *);
IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
IMPORT int CloseHandle(uintptr_t);
IMPORT int ReadFile(uintptr_t, void *, u32, u32 *, void *);
IMPORT int WriteFile(uintptr_t, const void *, u32, u32 *, void *);
IMPORT u32 SetFilePointer(uintptr_t, int, int *, u32);
IMPORT u32 GetLastError(void);
IMPORT void SetLastError(u32);
IMPORT uintptr_t GetStdHandle(u32);
IMPORT u32 GetCurrentThreadId(void);
IMPORT void Sleep(u32);
typedef struct {
    char *ptr;
    int count, error;
    char *base;
    uintptr_t fd;
    u8 readable, writable, text, append, eof;
    u32 owner, depth;
} Stream;
_Static_assert(sizeof(Stream) == 48 && offsetof(Stream, base) == 16, "FILE ABI");
IMPORT Stream *__acrt_iob_func(unsigned);
#define standard (__acrt_iob_func(0))

CRT void _lock_file(Stream *s) {
    u32 tid = GetCurrentThreadId();
    if (__atomic_load_n(&s->owner, __ATOMIC_RELAXED) != tid) {
        while (!__sync_bool_compare_and_swap(&s->owner, 0, tid))
            Sleep(1);
        for (int i = 0; i < 3; i++) {
            if (s == standard + i) {
                s->fd = GetStdHandle(-10 - i);
                s->readable = i == 0;
                s->writable = i != 0;
            }
        }
    }
    ++s->depth;
}
CRT void _unlock_file(Stream *s) {
    if (!--s->depth)
        __atomic_store_n(&s->owner, 0, __ATOMIC_RELEASE);
}

#include "win32/stdio_files.h"

CRT int _wfopen_s(Stream **out, const u16 *path, const u16 *mode) {
    if (!out)
        return crt_errno = 22;
    *out = _wfsopen(path, mode, 0x80);
    return *out ? 0 : crt_errno;
}
CRT int fflush(Stream *s) { return s && s->error ? -1 : 0; }
CRT int ferror(Stream *s) { return s ? s->error : 1; }
CRT int fputc(int c, Stream *s) {
    u8 ch = c;
    return fwrite(&ch, 1, 1, s) ? ch : -1;
}
CRT int fputs(const char *text, Stream *s) {
    size_t n = 0;
    while (text[n])
        n++;
    return fwrite(text, 1, n, s) == n ? 0 : -1;
}
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, const uintptr_t *);
CRT int __stdio_common_vfprintf(uint64_t opts, Stream *s, const char *fmt, void *locale, const uintptr_t *args) {
    int n = __stdio_common_vsprintf(opts, NULL, 0, fmt, locale, args);
    if (n <= 0)
        return n;
    char *buf = calloc((size_t)n + 1, 1);
    if (!buf) {
        crt_errno = 12;
        return -1;
    }
    int ok = __stdio_common_vsprintf(opts, buf, (size_t)n + 1, fmt, locale, args) == n &&
             fwrite(buf, 1, n, s) == (size_t)n;
    free(buf);
    return ok ? n : -1;
}

IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int write_wide(Stream *s, const u16 *text, int len) {
    if (!s)
        return -1;
    if (!s->text && s != standard + 1 && s != standard + 2)
        return fwrite(text, sizeof(u16), len, s) == (size_t)len ? len : -1;
    // Binary file streams store UTF-16 code units verbatim. Convert text
    // using the active ANSI code page, then let fwrite expand line endings.
    int n = WideCharToMultiByte(0, 0, text, len, NULL, 0, NULL, NULL);
    if (n <= 0) {
        crt_errno = 42;
        return -1;
    }
    char *bytes = calloc(n, 1);
    if (!bytes) {
        crt_errno = 12;
        return -1;
    }
    int ok = WideCharToMultiByte(0, 0, text, len, bytes, n, NULL, NULL) == n &&
             fwrite(bytes, 1, n, s) == (size_t)n;
    free(bytes);
    return ok ? len : -1;
}

CRT u16 fputwc(u16 c, Stream *s) {
    return write_wide(s, &c, 1) == 1 ? c : UINT16_MAX;
}

int __stdio_common_vswprintf(uint64_t, u16 *, size_t, const u16 *, void *, const uintptr_t *);
CRT int __stdio_common_vfwprintf(uint64_t opts, Stream *s, const u16 *fmt, void *locale, const uintptr_t *args) {
    int n = __stdio_common_vswprintf(opts, NULL, 0, fmt, locale, args);
    if (n <= 0)
        return n;
    u16 *buf = calloc((size_t)n + 1, sizeof(u16));
    if (!buf) {
        crt_errno = 12;
        return -1;
    }
    int ok = __stdio_common_vswprintf(opts, buf, (size_t)n + 1, fmt, locale, args) == n &&
             write_wide(s, buf, n) == n;
    free(buf);
    return ok ? n : -1;
}
