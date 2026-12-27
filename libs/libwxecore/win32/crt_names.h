// SPDX-License-Identifier: MIT
// Functions of the old msvcrt.dll that need nothing of the system, for both
// widths. The unit defines CRT, u8, u16, u32 and failed().
#pragma once
#include "divide64.h"

CRT int abs(int n) { return n < 0 ? (int)(0u - (u32)n) : n; }
typedef struct { int quot, rem; } Quotient;
CRT Quotient div(int a, int b) { return (Quotient){a / b, a % b}; }
CRT Quotient ldiv(long a, long b) { return div(a, b); }
CRT double _hypot(double x, double y) { return __builtin_sqrt(x * x + y * y); }
CRT double _chgsign(double x) { return -x; }

static char low(char c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
CRT char *_strrev(char *s) {
    char *a = s, *b = s;
    while (*b) ++b;
    while (a < b && a < --b) {
        char c = *a;
        *a++ = *b;
        *b = c;
    }
    return s;
}
CRT char *_strset(char *s, int c) {
    for (char *p = s; *p; ++p) *p = (char)c;
    return s;
}
CRT char *_strnset(char *s, int c, size_t n) {
    for (char *p = s; n-- && *p; ++p) *p = (char)c;
    return s;
}
CRT int _memicmp(const void *left, const void *right, size_t n) {
    const char *a = left, *b = right;
    for (; n; --n, ++a, ++b) {
        int d = (u8)low(*a) - (u8)low(*b);
        if (d) return d;
    }
    return 0;
}
CRT void *_memccpy(void *to, const void *from, int stop, size_t n) {
    u8 *out = to;
    for (const u8 *in = from; n--;)
        if ((*out++ = *in++) == (u8)stop) return out;
    return NULL;
}
CRT u16 *wcsncat(u16 *out, const u16 *in, size_t n) {
    u16 *end = out;
    while (*end) ++end;
    while (n-- && *in) *end++ = *in++;
    *end = 0;
    return out;
}

static char *digits(uint64_t value, int negative, char *out, u32 base) {
    char text[66];
    unsigned n = 0;
    if (base < 2 || base > 36) {
        failed(22);
        return *out = 0, out;
    }
    do {
        const u32 digit = divide(&value, base);
        text[n++] = (char)(digit < 10 ? '0' + digit : 'a' + digit - 10);
    } while (value);
    char *p = out;
    if (negative) *p++ = '-';
    while (n) *p++ = text[--n];
    *p = 0;
    return out;
}
// Only a decimal number has a sign.
CRT char *_i64toa(int64_t v, char *out, int base) {
    const int negative = base == 10 && v < 0;
    return digits(negative ? 0u - (uint64_t)v : (uint64_t)v, negative, out, (u32)base);
}
CRT char *_ui64toa(uint64_t v, char *out, int base) { return digits(v, 0, out, (u32)base); }
CRT char *_ltoa(long v, char *out, int base) {
    return base == 10 ? _i64toa(v, out, 10) : digits((u32)v, 0, out, (u32)base);
}

#define SPLIT(name, unit)                                                                        \
    static void part_##name(unit *out, const unit *from, const unit *to, unsigned room) {        \
        if (!out) return;                                                                        \
        while (from < to && --room) *out++ = *from++;                                            \
        *out = 0;                                                                                \
    }                                                                                            \
    CRT void name(const unit *path, unit *drive, unit *folder, unit *file, unit *extension) {    \
        const unit *root = path[0] && path[1] == ':' ? path + 2 : path, *base = root, *end, *dot; \
        for (end = root; *end; ++end)                                                            \
            if (*end == '/' || *end == '\\') base = end + 1;                                     \
        for (dot = end; dot > base && *dot != '.';) --dot;                                       \
        if (*dot != '.') dot = end;                                                              \
        part_##name(drive, path, root, 3);                                                       \
        part_##name(folder, root, base, 256);                                                    \
        part_##name(file, base, dot, 256);                                                       \
        part_##name(extension, dot, end, 256);                                                   \
    }                                                                                            \
    static unit *add_##name(unit *p, const unit *text) {                                         \
        while (text && *text) *p++ = *text++;                                                    \
        return p;                                                                                \
    }
SPLIT(_splitpath, char)
SPLIT(_wsplitpath, u16)
#define JOIN(name, split, unit)                                                                       \
    CRT void name(unit *out, const unit *drive, const unit *folder, const unit *file, const unit *ext) { \
        unit *p = out;                                                                                \
        if (drive && *drive) *p++ = *drive, *p++ = ':';                                               \
        if (folder && *folder) {                                                                      \
            p = add_##split(p, folder);                                                               \
            if (p[-1] != '/' && p[-1] != '\\') *p++ = '\\';                                           \
        }                                                                                             \
        p = add_##split(p, file);                                                                     \
        if (ext && *ext && *ext != '.') *p++ = '.';                                                   \
        *add_##split(p, ext) = 0;                                                                     \
    }
JOIN(_makepath, _splitpath, char)
JOIN(_wmakepath, _wsplitpath, u16)
