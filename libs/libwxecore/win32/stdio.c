// SPDX-License-Identifier: MIT
// CRT file streams for both architectures. The first three FILE fields follow
// MSVCRT, where a zero count sends the inline getc and putc macros into the
// library. The element size matches the legacy standard-stream array.
#include <stddef.h>
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define CRT __declspec(dllexport)
#ifdef _M_IX86
#define IMPORT
#define API __stdcall
#else
#define IMPORT __declspec(dllimport)
#define API
#endif
IMPORT int *_errno(void);
#define crt_errno (*_errno())
IMPORT void *calloc(size_t, size_t);
IMPORT void *malloc(size_t);
IMPORT void free(void *);
IMPORT uintptr_t API CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
IMPORT int API CloseHandle(uintptr_t);
IMPORT int API ReadFile(uintptr_t, void *, u32, u32 *, void *);
IMPORT int API WriteFile(uintptr_t, const void *, u32, u32 *, void *);
IMPORT u32 API SetFilePointer(uintptr_t, int, int *, u32);
IMPORT u32 API GetLastError(void);
IMPORT void API SetLastError(u32);
IMPORT uintptr_t API GetStdHandle(int);
IMPORT int API SetStdHandle(u32, uintptr_t);
IMPORT u32 API GetCurrentThreadId(void);
#ifdef _M_IX86
u32 API GetFileType(u32);
#endif
IMPORT void API Sleep(u32);
typedef struct {
    char *ptr;
#ifdef _M_IX86
    int count;
#else
    int count, error;
#endif
    char *base;
    uintptr_t fd;
#ifdef _M_IX86
    // Keep room for one UTF-16 unit or its multibyte representation.
    u8 readable : 1, std_slot : 2, reopened : 1, writable : 1;
    u8 text, append, eof, pushed, high, pending, error;
#else
    u8 readable, writable, text, append, eof, pushed, pending;
#endif
    u32 owner, depth;
} Stream;
#ifdef _M_IX86
_Static_assert(sizeof(Stream) == 32 && offsetof(Stream, base) == 8, "FILE ABI");
CRT Stream _iob[20]; // msvcrt.dll exports the array itself
#define iob _iob
CRT Stream *__p__iob(void) { return iob; }
CRT Stream *__iob_func(void) { return iob; }
CRT Stream *__acrt_iob_func(unsigned i) {
    if (i < 3) return iob + i;
    crt_errno = 22;
    return NULL;
}
CRT int _get_stream_buffer_pointers(Stream *s, char ***base, char ***ptr, int **count) {
    if (!s) return crt_errno = 22;
    if (base) *base = &s->base;
    if (ptr) *ptr = &s->ptr;
    if (count) *count = &s->count;
    return 0;
}
#else
_Static_assert(sizeof(Stream) == 48 && offsetof(Stream, base) == 16, "FILE ABI");
IMPORT Stream *__acrt_iob_func(unsigned);
#endif
#define standard (__acrt_iob_func(0))

// Keep FILE and the MinGW critical section at their ABI offsets.
#ifdef _M_IX86
typedef struct {
    Stream stream;
    u32 section[6];
    u32 generation, mode_generation;
} OpenStream;
static u32 generations[3], mode_generations[3];
static void replace_slot(int slot) {
    __atomic_add_fetch(&generations[slot], 1, __ATOMIC_RELEASE);
}
#endif

static int standard_index(Stream *s) {
#ifdef _M_IX86
    if (s->std_slot) return s->std_slot - 1;
#endif
    for (int i = 0; i < 3; ++i)
        if (s == standard + i) return i;
    return -1;
}

CRT void _lock_file(Stream *s) {
    u32 tid = GetCurrentThreadId();
    if (__atomic_load_n(&s->owner, __ATOMIC_RELAXED) != tid) {
        while (!__sync_bool_compare_and_swap(&s->owner, 0, tid))
            Sleep(1);
        int i = standard_index(s);
        if (i >= 0) {
#ifdef _M_IX86
            if (s->std_slot) {
                OpenStream *alias = (OpenStream *)s;
                u32 current = __atomic_load_n(&generations[i], __ATOMIC_ACQUIRE);
                u32 mode = __atomic_load_n(&mode_generations[i], __ATOMIC_ACQUIRE);
                if (alias->generation != current || alias->mode_generation != mode) {
                    s->text = standard[i].text;
                    alias->mode_generation = mode;
                }
                if (alias->generation != current) {
                    s->append = standard[i].append;
                    s->eof = s->pushed = s->pending = s->error = 0;
                    alias->generation = current;
                }
            }
#endif
            s->fd = GetStdHandle(-10 - i);
            if (s == standard + i
#ifdef _M_IX86
                && !s->reopened
#endif
            ) {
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

#include "descriptor_mode.h"
#include "stdio_files.h"

CRT int _wfopen_s(Stream **out, const u16 *path, const u16 *mode) {
    if (!out)
        return crt_errno = 22;
    *out = _wfsopen(path, mode, 0x80);
    return *out ? 0 : crt_errno;
}
CRT int ferror(Stream *s) {
    if (!s) return 1;
    _lock_file(s);
    int error = s->error;
    _unlock_file(s);
    return error;
}
CRT int fflush(Stream *s) { return s && ferror(s) ? -1 : 0; }
// Streams write through, so every requested buffer mode is already satisfied.
CRT int setvbuf(Stream *s, char *buffer, int mode, size_t size) {
    (void)buffer;
    if (s && (mode == 4 || ((!mode || mode == 0x40) && size >= 2 && size <= INT32_MAX))) return 0;
    crt_errno = 22;
    return -1;
}
CRT int fgetc(Stream *s) {
    u8 byte;
    return fread(&byte, 1, 1, s) ? byte : -1;
}

CRT int getc(Stream *s) { return fgetc(s); }
CRT char *fgets(char *buf, int capacity, Stream *s) {
    if (!buf || !s || capacity < 1) {
        crt_errno = 22;
        return NULL;
    }
    _lock_file(s);
    int used = 0;
    while (used < capacity - 1) {
        int ch = fgetc(s);
        if (ch < 0) {
            if (s->error || used == 0) {
                _unlock_file(s);
                return NULL;
            }
            break;
        }
        buf[used++] = (char)ch;
        if (ch == '\n') break;
    }
    buf[used] = 0;
    _unlock_file(s);
    return buf;
}

CRT int ungetc(int c, Stream *s) {
    if (!s || c == -1)
        return -1;
    _lock_file(s);
    int result = -1;
    if (s->readable && !s->pending) {
        s->pending = 1;
        s->eof = 0;
        result = s->pushed = (u8)c;
    }
    _unlock_file(s);
    return result;
}

CRT int fputc(int c, Stream *s) {
    u8 ch = c;
    return fwrite(&ch, 1, 1, s) ? ch : -1;
}

// Legacy getc and putc decrement FILE's count before calling these helpers.
// WXE keeps no bytes in the inline buffer, so reset the count on every call.
CRT int _filbuf(Stream *s) {
    if (!s) return crt_errno = 22, -1;
    s->count = 0;
    return fgetc(s);
}
CRT int _flsbuf(int c, Stream *s) {
    if (!s) return crt_errno = 22, -1;
    s->count = 0;
    return fputc((unsigned char)c, s);
}

CRT int fputs(const char *text, Stream *s) {
    size_t n = 0;
    while (text[n])
        n++;
    return fwrite(text, 1, n, s) == n ? 0 : -1;
}
CRT int puts(const char *text) { return fputs(text, __acrt_iob_func(1)) < 0 || fputs("\n", __acrt_iob_func(1)) < 0 ? -1 : 0; }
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

IMPORT int API WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int write_wide_locked(Stream *s, const u16 *text, int len) {
    int console = s == standard + 1 || s == standard + 2;
#ifdef _M_IX86
    console = console && !s->reopened;
#endif
    if (!s->text && !console)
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

static int write_wide(Stream *s, const u16 *text, int len) {
    if (!s) return -1;
    // Resolve a redirected stream before choosing the encoding. fwrite
    // recursively takes the same lock while writing the converted bytes.
    _lock_file(s);
    int result = write_wide_locked(s, text, len);
    _unlock_file(s);
    return result;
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

#ifdef _M_IX86
extern void _invalid_parameter_noinfo(void);
// The formatter validates the complete text before any bytes reach the stream.
static int checked_print(uint64_t opts, Stream *s, const void *fmt, void *locale,
                         const uintptr_t *args, int wide) {
    if (s && fmt) {
        opts |= UINT64_C(1) << 62; // checked_stream in format.c
        int n = wide ? __stdio_common_vfwprintf(opts, s, fmt, locale, args)
                     : __stdio_common_vfprintf(opts, s, fmt, locale, args);
        if (n >= 0 || crt_errno != 22) return n;
    }
    crt_errno = 22;
    _invalid_parameter_noinfo();
    return -1;
}

CRT int __stdio_common_vfprintf_s(uint64_t opts, Stream *s, const char *fmt, void *locale, const uintptr_t *args) {
    return checked_print(opts, s, fmt, locale, args, 0);
}
CRT int __stdio_common_vfwprintf_s(uint64_t opts, Stream *s, const u16 *fmt, void *locale, const uintptr_t *args) {
    return checked_print(opts, s, fmt, locale, args, 1);
}
#endif

#include "lowio.h"

// Legacy Win64 MSVCRT callers share the UCRT unbuffered streams. Narrow
// paths use the process ANSI code page, including its terminating NUL.
IMPORT int API MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
CRT Stream *_fsopen(const char *path, const char *mode, int sharing) {
    u16 name[1024], flags[64];
    if (!path || !mode || !MultiByteToWideChar(0, 0, path, -1, name, 1024) ||
        !MultiByteToWideChar(0, 0, mode, -1, flags, 64))
        return open_failed(22);
    return _wfsopen(name, flags, sharing);
}
CRT Stream *fopen(const char *path, const char *mode) {
    return _fsopen(path, mode, 0x40); // _SH_DENYNO
}

CRT int _fileno(Stream *s) {
    if (!s) return crt_errno = 9, -1;
    int slot = standard_index(s);
    uintptr_t h = slot >= 0 ? GetStdHandle(-10 - slot) : s->fd;
    if (h == UINTPTR_MAX) return crt_errno = 9, -1;
    return slot >= 0 ? slot : (int)h;
}

// The stream takes ownership of the descriptor.
CRT Stream *_fdopen(int fd, const char *mode) {
    if (fd < 0 || !mode || (*mode != 'r' && *mode != 'w' && *mode != 'a')) return open_failed(fd < 0 ? 9 : 22);
    Stream *s = new_stream();
    if (!s) return open_failed(12);
    int update = 0, binary = 0, plain = 1;
    for (const char *p = mode + 1; *p; ++p) {
        update |= *p == '+';
        binary |= *p == 'b';
        plain &= *p != 't';
    }
#ifdef _M_IX86
    if (fd < 3) {
        s->std_slot = fd + 1;
        ((OpenStream *)s)->mode_generation = __atomic_load_n(&mode_generations[fd], __ATOMIC_ACQUIRE);
        ((OpenStream *)s)->generation = __atomic_load_n(&generations[fd], __ATOMIC_ACQUIRE);
    }
#endif
    s->fd = fd < 3 ? GetStdHandle(-10 - fd) : (uintptr_t)fd;
    s->readable = *mode == 'r' || update;
    s->writable = *mode != 'r' || update;
    s->append = *mode == 'a';
    s->text = !binary && !(plain && default_binary());
    return s;
}
CRT int64_t _telli64(int fd) { return _lseeki64(fd, 0, 1); }
CRT int fgetpos(Stream *s, int64_t *pos) {
    if (!pos) {
        crt_errno = 22;
        return -1;
    }
    int64_t n = _ftelli64(s);
    if (n < 0)
        return -1;
    *pos = n;
    return 0;
}
CRT int fsetpos(Stream *s, const int64_t *pos) {
    if (!pos) {
        crt_errno = 22;
        return -1;
    }
    return _fseeki64(s, *pos, 0);
}
CRT int vfprintf(Stream *s, const char *fmt, const uintptr_t *args) {
    return __stdio_common_vfprintf(0, s, fmt, NULL, args);
}

// MSVCRT's optional creation mode is present only for _O_CREAT.
CRT int _sopen(const char *path, int flags, int sharing, ...) {
    u16 name[1024];
    if (!path || !MultiByteToWideChar(0, 0, path, -1, name, 1024)) {
        crt_errno = 22;
        return -1;
    }
    int fd, mode = 0;
    if (flags & 0x100) {
        __builtin_va_list args;
        __builtin_va_start(args, sharing);
        mode = __builtin_va_arg(args, int);
        __builtin_va_end(args);
    }
    return _wsopen_s(&fd, name, flags, sharing, mode & 0x180) ? -1 : fd;
}
CRT int _wsopen(const u16 *path, int flags, int sharing, ...) {
    int fd, mode = 0;
    if (flags & 0x100) {
        __builtin_va_list args;
        __builtin_va_start(args, sharing);
        mode = __builtin_va_arg(args, int);
        __builtin_va_end(args);
    }
    return _wsopen_s(&fd, path, flags, sharing, mode & 0x180) ? -1 : fd;
}

IMPORT int API DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
CRT int _dup(int fd) {
    uintptr_t copy;
    // Duplicate only the current process's descriptor with identical access.
    uintptr_t handle = fd >= 0 && fd < 3 ? GetStdHandle(-10 - fd) : (uintptr_t)fd;
    if (fd < 0 || !DuplicateHandle(UINTPTR_MAX, handle, UINTPTR_MAX, &copy, 0, 0, 2)) {
        crt_errno = fd >= 0 && GetLastError() == 4 ? 24 : 9;
        return -1;
    }
    const DescriptorMode *m = mode_of(fd);
    set_mode_of((int)copy, m ? m->flags & (FD_TEXT | FD_APPEND) : 0);
    return (int)copy;
}

CRT void setbuf(Stream *s, char *buffer) { setvbuf(s, buffer, buffer ? 0 : 4, 512); }

// The three standard streams share the mode with their descriptors.
CRT int _setmode(int fd, int mode) {
    if (mode != 0x4000 && mode != 0x8000) {
        crt_errno = 22;
        return -1;
    }
    if (fd < 0 || !GetFileType(handle_of(fd))) {
        crt_errno = 9;
        return -1;
    }
    const DescriptorMode *m = mode_of(fd);
    const u32 flags = m ? m->flags : 0;
    if (!set_mode_of(fd, (flags & FD_APPEND) | (mode == 0x4000 ? FD_TEXT : 0))) {
        crt_errno = 24;
        return -1;
    }
    if (fd < 3) {
        standard[fd].text = mode == 0x4000;
#ifdef _M_IX86
        __atomic_add_fetch(&mode_generations[fd], 1, __ATOMIC_RELEASE);
#endif
    }
    return flags & FD_TEXT ? 0x4000 : 0x8000;
}
// A descriptor is its handle, so only the standard ones can be replaced.
CRT int _dup2(int from, int to) {
    uintptr_t copy, source = handle_of(from);
    if (from < 0 || !GetFileType(source) || (from != to && (unsigned)to > 2)) {
        crt_errno = 9;
        return -1;
    }
    if (from == to) return 0;
    if (!DuplicateHandle(UINTPTR_MAX, source, UINTPTR_MAX, &copy, 0, 1, 2)) {
        crt_errno = 24;
        return -1;
    }
    const DescriptorMode *m = mode_of(from);
    u32 flags = m ? m->flags & (FD_TEXT | FD_APPEND) : 0;
    Stream *stream = standard + to;
    _lock_file(stream);
    uintptr_t old = stream->fd;
    if (!SetStdHandle(-10 - to, copy)) {
        _unlock_file(stream);
        CloseHandle(copy);
        crt_errno = 9;
        return -1;
    }
    set_mode_of(to, flags);
    stream->fd = copy;
    stream->text = !!(flags & FD_TEXT);
    stream->append = !!(flags & FD_APPEND);
    stream->eof = stream->pushed = stream->pending = stream->error = 0;
#ifdef _M_IX86
    stream->reopened = 0;
    replace_slot(to);
#endif
    _unlock_file(stream);
    // The other standard descriptors can still refer to the old handle.
    if (old > 2 && old <= INT32_MAX && old != source &&
        old != GetStdHandle(-10) && old != GetStdHandle(-11) && old != GetStdHandle(-12))
        CloseHandle(old);
    return 0;
}

#include "stdio_extra.h"
#ifdef _M_IX86
#include "stdio_reopen32.h"
#else
#include "stdio_more64.h"
#endif
