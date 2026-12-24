// SPDX-License-Identifier: MIT
// PE32+ exports of the old msvcrt.dll that programs built with MinGW import:
// printing with its own argument lists, C locale collation and startup hooks.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef uint8_t u8;
int *_errno(void);
int __stdio_common_vfprintf(uint64_t, void *, const char *, void *, const uintptr_t *);
int __stdio_common_vsnprintf_s(uint64_t, char *, size_t, size_t, const char *, void *, const uintptr_t *);
void *__acrt_iob_func(unsigned);
int _crt_atexit(void (*)(void));
int iswalpha(u16);
__declspec(noreturn) void _exit(int);
DISPATCH_IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int SetFileTime(uintptr_t, const uint64_t *, const uint64_t *, const uint64_t *);
DISPATCH_IMPORT void GetSystemTimeAsFileTime(uint64_t *);
DISPATCH_IMPORT u32 GetLastError(void);

CRT int fprintf(void *stream, const char *format, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int n = __stdio_common_vfprintf(0, stream, format, NULL, (const uintptr_t *)args);
    __builtin_va_end(args);
    return n;
}
CRT int printf(const char *format, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int n = __stdio_common_vfprintf(0, __acrt_iob_func(1), format, NULL, (const uintptr_t *)args);
    __builtin_va_end(args);
    return n;
}
CRT int _vsnprintf_s(char *out, size_t size, size_t count, const char *format, const uintptr_t *args) {
    return __stdio_common_vsnprintf_s(0, out, size, count, format, NULL, args);
}
CRT void _assert(const char *text, const char *file, unsigned line) {
    fprintf(__acrt_iob_func(2), "Assertion failed: %s, file %s, line %u\n", text, file, line);
    _exit(3);
}
CRT char *_ultoa(u32 value, char *out, int radix) {
    char digits[32];
    unsigned n = 0, at = 0;
    if (!out || radix < 2 || radix > 36) {
        *_errno() = 22;
        return out;
    }
    do digits[n++] = "0123456789abcdefghijklmnopqrstuvwxyz"[value % radix];
    while (value /= radix);
    while (n) out[at++] = digits[--n];
    out[at] = 0;
    return out;
}

// The C locale compares bytes, so a key is the text itself.
CRT int strcoll(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return ((u8)*a > (u8)*b) - ((u8)*a < (u8)*b);
}
CRT size_t strxfrm(char *out, const char *text, size_t size) {
    size_t n = 0;
    for (; text[n]; ++n)
        if (n < size) out[n] = text[n];
    if (n < size) out[n] = 0;
    return n;
}
CRT int __lconv_init(void) { return 0; } // localeconv needs no preparation
CRT u32 ___lc_codepage_func(void) { return 0; }

CRT int iswctype(u16 c, u16 mask) {
    unsigned kind = 0;
    if (c >= 'A' && c <= 'Z') kind |= 0x101;
    if (c >= 'a' && c <= 'z') kind |= 0x102;
    if (c >= '0' && c <= '9') kind |= 4;
    if ((c >= 9 && c <= 13) || c == ' ') kind |= 8;
    if (c > 32 && c < 127 && !(kind & 0x107)) kind |= 0x10;
    if (c < 32 || c == 127) kind |= 0x20;
    if (c == ' ' || c == '\t') kind |= 0x40;
    if ((c >= '0' && c <= '9') || (c < 128 && (c | 32) >= 'a' && (c | 32) <= 'f')) kind |= 0x80;
    if (c > 127 && iswalpha(c)) kind |= 0x100;
    return kind & mask;
}

typedef void (*Handler)(void);
CRT Handler _onexit(Handler f) { return _crt_atexit(f) ? NULL : f; }

CRT void _fpreset(void) {
    const u32 vector = 0x1f80;
    __asm__ volatile("fninit\n ldmxcsr %0" : : "m"(vector));
}

typedef struct { int64_t access, modified; } FileTimes;
CRT int _wutime64(const u16 *path, const FileTimes *times) {
    uint64_t now, stamp[2];
    GetSystemTimeAsFileTime(&now);
    for (int i = 0; i < 2; ++i) {
        int64_t t = !times ? 0 : i ? times->modified : times->access;
        if (t < 0 || t > 32535215999) return *_errno() = 22, -1;
        stamp[i] = times ? (uint64_t)t * 10000000 + 116444736000000000 : now;
    }
    // FILE_WRITE_ATTRIBUTES, shared with everybody, also for a folder
    uintptr_t file = path ? CreateFileW(path, 0x100, 7, NULL, 3, 0x02000000, 0) : UINTPTR_MAX;
    int ok = file != UINTPTR_MAX && SetFileTime(file, NULL, stamp, stamp + 1);
    if (!ok) *_errno() = path && GetLastError() == 5 ? 13 : 2;
    if (file != UINTPTR_MAX) dispatch_close(file);
    return ok ? 0 : -1;
}

int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, const uintptr_t *);
CRT int sprintf(char *out, const char *format, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int n = __stdio_common_vsprintf(0, out, SIZE_MAX, format, NULL, (const uintptr_t *)args);
    __builtin_va_end(args);
    return n;
}
