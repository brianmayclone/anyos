// SPDX-License-Identifier: MIT
// Functions of msvcrt.dll that PE32 programs of its time import by name. Newer
// compilers build most of them into the program instead.
#include "runtime.h"
#include "divide64.h"
#include <stddef.h>
typedef __builtin_va_list List;
extern int *_errno(void);
extern void *malloc(size_t);
extern void free(void *);
extern u32 __stdcall GetLastError(void);
extern u32 __stdcall GetFullPathNameA(const char *, u32, char *, char **);
extern u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
extern u32 __stdcall GetCurrentDirectoryA(u32, char *);
extern int __stdcall GetFileAttributesExA(const char *, u32, void *);
extern int __stdcall GetFileAttributesExW(const u16 *, u32, void *);
extern int __stdcall SetCurrentDirectoryA(const char *);
extern int __stdcall CreateDirectoryA(const char *, const void *);
extern int __stdcall RemoveDirectoryA(const char *);
extern int vfprintf(void *, const char *, List);
extern int _vsnwprintf(u16 *, size_t, const u16 *, List);
extern int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, List);
extern int _controlfp(u32, u32);

static int failed(int code) {
    *_errno() = code;
    return -1;
}
static int file_error(void) {
    const u32 e = GetLastError();
    return failed(e == 5 || e == 32 ? 13 : e == 183 || e == 80 ? 17 : e == 145 ? 41 : 2);
}

// ---- Numbers
CRT int abs(int n) { return n < 0 ? (int)(0u - (u32)n) : n; }
CRT long labs(long n) { return abs(n); }
CRT int64_t _abs64(int64_t n) { return n < 0 ? (int64_t)(0u - (uint64_t)n) : n; }
typedef struct { int quot, rem; } Quotient;
CRT Quotient div(int a, int b) { return (Quotient){a / b, a % b}; }
CRT Quotient ldiv(long a, long b) { return div(a, b); }
// The compiler keeps the names of the rotations for itself.
#pragma comment(linker, "/export:_rotl=_rotate_left")
#pragma comment(linker, "/export:_lrotl=_rotate_left")
#pragma comment(linker, "/export:_rotr=_rotate_right")
#pragma comment(linker, "/export:_lrotr=_rotate_right")
u32 rotate_left(u32 v, int n) { return v << (n & 31) | v >> (-n & 31); }
u32 rotate_right(u32 v, int n) { return v >> (n & 31) | v << (-n & 31); }
CRT double _hypot(double x, double y) { return __builtin_sqrt(x * x + y * y); }
CRT double _copysign(double x, double y) { return __builtin_copysign(x, y); }
CRT double _chgsign(double x) { return -x; }
CRT u32 _control87(u32 value, u32 mask) { return (u32)_controlfp(value, mask); }

// Old compilers call these for (int)x and (__int64)x: the value is on the
// floating point stack, the result in EDX:EAX, cut off towards zero.
#define TRUNCATE                                       \
    __asm__("subl $12, %esp\n\t"                       \
            "fnstcw (%esp)\n\t"                        \
            "movw (%esp), %ax\n\t"                     \
            "orb $0x0c, %ah\n\t"                       \
            "movw %ax, 2(%esp)\n\t"                    \
            "fldcw 2(%esp)\n\t"                        \
            "fistpll 4(%esp)\n\t"                      \
            "fldcw (%esp)\n\t"                         \
            "movl 4(%esp), %eax\n\t"                   \
            "movl 8(%esp), %edx\n\t"                   \
            "addl $12, %esp\n\t"                       \
            "ret")
CRT __attribute__((naked)) void _ftol(void) { TRUNCATE; }

// ---- Text
#define VARIADIC(call)              \
    List args;                      \
    __builtin_va_start(args, format); \
    int n = call;                   \
    __builtin_va_end(args);         \
    return n;
CRT int fprintf(void *f, const char *format, ...) { VARIADIC(vfprintf(f, format, args)) }
CRT int _snwprintf(u16 *out, size_t size, const u16 *format, ...) { VARIADIC(_vsnwprintf(out, size, format, args)) }
CRT int _scprintf(const char *format, ...) { VARIADIC(__stdio_common_vsprintf(2, NULL, 0, format, NULL, args)) }

static char low(char c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static char high(char c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
CRT char *_strlwr(char *s) {
    for (char *p = s; *p; ++p) *p = low(*p);
    return s;
}
CRT char *_strupr(char *s) {
    for (char *p = s; *p; ++p) *p = high(*p);
    return s;
}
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
CRT u16 *wcsncpy(u16 *out, const u16 *in, size_t n) {
    size_t i = 0;
    for (; i < n && in[i]; ++i) out[i] = in[i];
    for (; i < n; ++i) out[i] = 0;
    return out;
}
CRT u16 *wcsncat(u16 *out, const u16 *in, size_t n) {
    u16 *end = out;
    while (*end) ++end;
    while (n-- && *in) *end++ = *in++;
    *end = 0;
    return out;
}
CRT const u16 *wcsrchr(const u16 *s, u16 c) {
    const u16 *found = NULL;
    do
        if (*s == c) found = s;
    while (*s++);
    return found;
}
CRT const u16 *wcspbrk(const u16 *s, const u16 *set) {
    for (; *s; ++s)
        for (const u16 *p = set; *p; ++p)
            if (*p == *s) return s;
    return NULL;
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
CRT char *_itoa(int v, char *out, int base) {
    return base == 10 ? _i64toa(v, out, 10) : digits((u32)v, 0, out, (u32)base);
}
CRT char *_ltoa(long v, char *out, int base) { return _itoa(v, out, base); }

// ---- Paths and files
CRT char *_fullpath(char *out, const char *path, size_t room) {
    char *p = out;
    if (!path || !*path) path = ".";
    if (out && !room) return failed(22), NULL;
    if (!out) {
        room = GetFullPathNameA(path, 0, NULL, NULL);
        if (!room || !(p = malloc(room))) return failed(room ? 12 : 22), NULL;
    }
    const u32 n = GetFullPathNameA(path, room, p, NULL);
    if (n && n < room) return p;
    if (!out) free(p);
    failed(n ? 34 : 22);
    return NULL;
}
CRT char *_getcwd(char *out, int room) {
    if (out && room <= 0) return failed(22), NULL;
    const u32 need = GetCurrentDirectoryA(0, NULL);
    if (!need) return file_error(), NULL;
    if (out && need > (u32)room) return failed(34), NULL;
    const u32 size = out || room < (int)need ? need : (u32)room;
    char *p = out ? out : malloc(size);
    if (!p) return failed(12), NULL;
    if (GetCurrentDirectoryA(size, p) < size) return p;
    if (!out) free(p);
    return failed(34), NULL;
}
CRT int _chdir(const char *path) { return !path ? failed(22) : SetCurrentDirectoryA(path) ? 0 : file_error(); }
CRT int _mkdir(const char *path) { return !path ? failed(22) : CreateDirectoryA(path, NULL) ? 0 : file_error(); }
CRT int _rmdir(const char *path) { return !path ? failed(22) : RemoveDirectoryA(path) ? 0 : file_error(); }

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

// struct _stat of msvcrt.dll has 32 bits for the size and for each time.
typedef struct {
    u32 drive;
    u16 ino, mode;
    int16_t links, uid, gid, pad;
    u32 rdev;
    int size, accessed, modified, created;
} Stat;
_Static_assert(sizeof(Stat) == 36 && offsetof(Stat, size) == 20, "struct _stat");
static int seconds(const u32 *t) { // 0 for a time that a file does not have
    uint64_t ticks = (uint64_t)t[1] << 32 | t[0];
    if (!ticks) return 0;
    divide(&ticks, 10000000);
    return (int)(ticks - 11644473600ull);
}
static int status(const u32 *data, int program, Stat *out) {
    const int folder = data[0] & 16;
    if (!folder && (data[7] || data[8] > INT32_MAX)) return failed(132); // EOVERFLOW
    const int rights = (data[0] & 1 ? 0444 : 0666) | (folder || program ? 0111 : 0);
    const int modified = seconds(data + 5), accessed = seconds(data + 3), created = seconds(data + 1);
    *out = (Stat){2, 0, (u16)((folder ? 0x4000 : 0x8000) | rights), 1, 0, 0, 0, 2, folder ? 0 : (int)data[8],
                  accessed ? accessed : modified, modified, created ? created : modified};
    return 0;
}
static int is_program(u32 a, u32 b, u32 c) {
    const u32 kind = (a | 32) << 16 | (b | 32) << 8 | (c | 32);
    return kind == 0x657865 || kind == 0x636f6d || kind == 0x626174 || kind == 0x636d64; // exe com bat cmd
}
#define STAT(name, unit, query)                                                             \
    CRT int name(const unit *path, Stat *out) {                                             \
        u32 data[9];                                                                        \
        if (!path || !out) return failed(22);                                               \
        if (!query(path, 0, data)) return file_error();                                     \
        unsigned n = 0;                                                                     \
        while (path[n]) ++n;                                                                \
        return status(data, n > 4 && path[n - 4] == '.' &&                                  \
                                is_program((u16)path[n - 3], (u16)path[n - 2], (u16)path[n - 1]), out); \
    }
STAT(_stat, char, GetFileAttributesExA)
STAT(_wstat, u16, GetFileAttributesExW)
