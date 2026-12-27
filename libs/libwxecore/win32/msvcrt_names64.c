// SPDX-License-Identifier: MIT
// PE32+ exports of the old msvcrt.dll under its own names: text, numbers and
// times. Programs built with MinGW import them. Files are in crt_files64.c.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef uint8_t u8;
typedef __builtin_va_list List;
typedef struct Stream Stream;
typedef struct Time Time;
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
Stream *__acrt_iob_func(unsigned);
u16 fputwc(u16, Stream *);
int fputc(int, Stream *);
int iswctype(u16, u16);
int _putenv_s(const char *, const char *);
int _controlfp_s(u32 *, u32, u32);
int _vsnwprintf(u16 *, size_t, const u16 *, List);
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, List);
int __stdio_common_vswprintf(uint64_t, u16 *, size_t, const u16 *, void *, List);
int __stdio_common_vsnprintf_s(uint64_t, char *, size_t, size_t, const char *, void *, List);
int __stdio_common_vsnwprintf_s(uint64_t, u16 *, size_t, size_t, const u16 *, void *, List);
int __stdio_common_vsprintf_s(uint64_t, char *, size_t, const char *, void *, List);
int __stdio_common_vswprintf_s(uint64_t, u16 *, size_t, const u16 *, void *, List);
int __stdio_common_vsscanf(uint64_t, const char *, size_t, const char *, void *, List);
int __stdio_common_vswscanf(uint64_t, const u16 *, size_t, const u16 *, void *, List);
int64_t _time64(int64_t *);
int64_t _mktime64(Time *);
Time *_localtime64(const int64_t *);
Time *_gmtime64(const int64_t *);
char *asctime(const Time *);

static int failed(int code) {
    *_errno() = code;
    return -1;
}
#include "crt_names.h"

// ---- Numbers. The compiler keeps the names of the rotations for itself.
#pragma comment(linker, "/export:_rotl=rotate_left")
#pragma comment(linker, "/export:_lrotl=rotate_left")
#pragma comment(linker, "/export:_rotr=rotate_right")
#pragma comment(linker, "/export:_lrotr=rotate_right")
#pragma comment(linker, "/export:_rotl64=rotate_left64")
#pragma comment(linker, "/export:_rotr64=rotate_right64")
u32 rotate_left(u32 v, int n) { return v << (n & 31) | v >> (-n & 31); }
u32 rotate_right(u32 v, int n) { return v >> (n & 31) | v << (-n & 31); }
uint64_t rotate_left64(uint64_t v, int n) { return v << (n & 63) | v >> (-n & 63); }
uint64_t rotate_right64(uint64_t v, int n) { return v >> (n & 63) | v << (-n & 63); }
CRT u32 _controlfp(u32 value, u32 mask) {
    u32 now = 0;
    _controlfp_s(&now, value, mask);
    return now;
}

// ---- Text
CRT int _isctype(int c, int mask) { return (unsigned)c < 128 ? iswctype((u16)c, (u16)mask) : 0; }
#pragma comment(linker, "/export:_stricmp_l=_strcmpi")
CRT int _strcmpi(const char *a, const char *b) {
    while (*a && low(*a) == low(*b)) ++a, ++b;
    return (u8)low(*a) - (u8)low(*b);
}
CRT int _tolower_l(int c, const void *locale) { return (void)locale, c >= 'A' && c <= 'Z' ? c + 32 : c; }
CRT int _toupper_l(int c, const void *locale) { return (void)locale, c >= 'a' && c <= 'z' ? c - 32 : c; }
CRT int _putenv(const char *text) {
    size_t at = 0, end;
    while (text && text[at] && text[at] != '=') ++at;
    if (!text || !at || !text[at]) return failed(22);
    for (end = at; text[end];) ++end;
    char *name = malloc(end + 1);
    if (!name) return failed(12);
    for (size_t i = 0; i <= end; ++i) name[i] = text[i];
    name[at] = 0;
    const int error = _putenv_s(name, name + at + 1);
    free(name);
    return error ? -1 : 0;
}
#define VARIADIC(call)                \
    List args;                        \
    __builtin_va_start(args, format); \
    const int n = call;               \
    __builtin_va_end(args);           \
    return n;
#define UNBOUNDED ((size_t)INT32_MAX)
// This library is older than the standard: swprintf takes no size.
CRT int vswprintf(u16 *out, const u16 *format, List args) { return _vsnwprintf(out, UNBOUNDED, format, args); }
CRT int swprintf(u16 *out, const u16 *format, ...) { VARIADIC(vswprintf(out, format, args)) }
CRT int _snwprintf(u16 *out, size_t size, const u16 *format, ...) { VARIADIC(_vsnwprintf(out, size, format, args)) }
CRT int _scprintf(const char *format, ...) { VARIADIC(__stdio_common_vsprintf(2, NULL, 0, format, NULL, args)) }
CRT int _vscwprintf(const u16 *format, List args) { return __stdio_common_vswprintf(2, NULL, 0, format, NULL, args); }
CRT int _scwprintf(const u16 *format, ...) { VARIADIC(_vscwprintf(format, args)) }
CRT int vsprintf_s(char *out, size_t size, const char *format, List args) {
    return __stdio_common_vsprintf_s(0, out, size, format, NULL, args);
}
CRT int sprintf_s(char *out, size_t size, const char *format, ...) { VARIADIC(vsprintf_s(out, size, format, args)) }
CRT int vswprintf_s(u16 *out, size_t size, const u16 *format, List args) {
    return __stdio_common_vswprintf_s(0, out, size, format, NULL, args);
}
CRT int swprintf_s(u16 *out, size_t size, const u16 *format, ...) { VARIADIC(vswprintf_s(out, size, format, args)) }
CRT int _snprintf_s(char *out, size_t size, size_t count, const char *format, ...) {
    VARIADIC(__stdio_common_vsnprintf_s(0, out, size, count, format, NULL, args))
}
CRT int _vsnwprintf_s(u16 *out, size_t size, size_t count, const u16 *format, List args) {
    return __stdio_common_vsnwprintf_s(0, out, size, count, format, NULL, args);
}
CRT int _snwprintf_s(u16 *out, size_t size, size_t count, const u16 *format, ...) {
    VARIADIC(_vsnwprintf_s(out, size, count, format, args))
}
// 1: the size of each buffer follows its address
CRT int sscanf_s(const char *text, const char *format, ...) {
    VARIADIC(__stdio_common_vsscanf(1, text, SIZE_MAX, format, NULL, args))
}
CRT int swscanf_s(const u16 *text, const u16 *format, ...) {
    VARIADIC(__stdio_common_vswscanf(1, text, SIZE_MAX, format, NULL, args))
}
CRT int fputws(const u16 *text, Stream *s) {
    if (!text || !s) return failed(22);
    for (; *text; ++text)
        if (fputwc(*text, s) == UINT16_MAX && *text != UINT16_MAX) return -1;
    return 0;
}
CRT int _putws(const u16 *text) {
    Stream *out = __acrt_iob_func(1);
    return fputws(text, out) || fputwc('\n', out) == UINT16_MAX ? -1 : 0;
}

// ---- Searching an array without order
typedef int (*Compare)(const void *, const void *);
CRT void *_lfind(const void *key, const void *base, u32 *count, u32 width, Compare compare) {
    if (!key || !count || !compare || !width || (!base && *count)) return failed(22), NULL;
    const char *p = base;
    for (u32 i = 0; i < *count; ++i, p += width)
        if (!compare(key, p)) return (void *)p;
    return NULL;
}
CRT void *_lsearch(const void *key, void *base, u32 *count, u32 width, Compare compare) {
    if (!base) return failed(22), NULL;
    const int before = *_errno();
    *_errno() = 0;
    char *found = _lfind(key, base, count, width, compare);
    if (found || *_errno()) return found;
    *_errno() = before;
    found = (char *)base + (size_t)*count * width;
    for (u32 i = 0; i < width; ++i) found[i] = ((const char *)key)[i];
    ++*count;
    return found;
}

// ---- Times of 32 bits, until 2038
CRT int _time32(int *out) {
    const int64_t now = _time64(NULL);
    const int t = now > INT32_MAX ? -1 : (int)now;
    if (out) *out = t;
    return t;
}
CRT Time *_localtime32(const int *t) {
    const int64_t wide = t ? *t : -1;
    return _localtime64(&wide);
}
CRT Time *_gmtime32(const int *t) {
    const int64_t wide = t ? *t : -1;
    return _gmtime64(&wide);
}
CRT int _mktime32(Time *t) {
    const int64_t wide = _mktime64(t);
    return wide > INT32_MAX ? failed(22) : (int)wide;
}
CRT double _difftime32(int end, int start) { return end < 0 || start < 0 ? failed(22), 0 : (double)end - start; }
CRT char *_ctime64(const int64_t *t) {
    const Time *parts = t ? _localtime64(t) : NULL;
    return parts ? asctime(parts) : (failed(22), NULL);
}
CRT char *_ctime32(const int *t) {
    const int64_t wide = t ? *t : -1;
    return _ctime64(&wide);
}
