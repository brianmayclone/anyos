// SPDX-License-Identifier: MIT
// Functions of msvcrt.dll that PE32 programs of its time import by name. Newer
// compilers build most of them into the program instead.
#include "runtime.h"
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
extern int __stdcall SetCurrentDirectoryW(const u16 *);
extern int __stdcall CreateDirectoryA(const char *, const void *);
extern int __stdcall CreateDirectoryW(const u16 *, const u32 *);
extern int __stdcall MoveFileA(const char *, const char *);
extern u32 __stdcall GetFileAttributesA(const char *);
extern u32 __stdcall GetFileAttributesW(const u16 *);
extern int __stdcall SetFileAttributesW(const u16 *, u32);
extern int __stdcall SetFileAttributesA(const char *, u32);
extern int __stdcall RemoveDirectoryA(const char *);
extern int __stdcall RemoveDirectoryW(const u16 *);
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
    SYSTEM_ERRNO = e;
    return failed(e == 5 || e == 32 ? 13 : e == 183 || e == 80 ? 17 : e == 145 ? 41 : 2);
}

#include "crt_names.h"

// ---- Numbers
CRT long labs(long n) { return abs(n); }
CRT int64_t _abs64(int64_t n) { return n < 0 ? (int64_t)(0u - (uint64_t)n) : n; }
// The compiler keeps the names of the rotations for itself.
#pragma comment(linker, "/export:_rotl=_rotate_left")
#pragma comment(linker, "/export:_lrotl=_rotate_left")
#pragma comment(linker, "/export:_rotr=_rotate_right")
#pragma comment(linker, "/export:_lrotr=_rotate_right")
u32 rotate_left(u32 v, int n) { return v << (n & 31) | v >> (-n & 31); }
u32 rotate_right(u32 v, int n) { return v >> (n & 31) | v << (-n & 31); }
CRT double _copysign(double x, double y) { return __builtin_copysign(x, y); }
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

static char high(char c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
CRT char *_strlwr(char *s) {
    for (char *p = s; *p; ++p) *p = low(*p);
    return s;
}
CRT char *_strupr(char *s) {
    for (char *p = s; *p; ++p) *p = high(*p);
    return s;
}
CRT u16 *wcsncpy(u16 *out, const u16 *in, size_t n) {
    size_t i = 0;
    for (; i < n && in[i]; ++i) out[i] = in[i];
    for (; i < n; ++i) out[i] = 0;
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

CRT char *_itoa(int v, char *out, int base) {
    return base == 10 ? _i64toa(v, out, 10) : digits((u32)v, 0, out, (u32)base);
}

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
CRT int _wchdir(const u16 *path) { return !path ? failed(22) : SetCurrentDirectoryW(path) ? 0 : file_error(); }
CRT int _mkdir(const char *path) { return !path ? failed(22) : CreateDirectoryA(path, NULL) ? 0 : file_error(); }
CRT int _wmkdir(const u16 *path) { return !path ? failed(22) : CreateDirectoryW(path, NULL) ? 0 : file_error(); }
CRT int _rmdir(const char *path) { return !path ? failed(22) : RemoveDirectoryA(path) ? 0 : file_error(); }
CRT int _wrmdir(const u16 *path) { return !path ? failed(22) : RemoveDirectoryW(path) ? 0 : file_error(); }
CRT int rename(const char *from, const char *to) {
    if (!from || !to) return failed(22);
    return MoveFileA(from, to) ? 0 : file_error();
}
// Only _S_IWRITE controls the read-only attribute. NORMAL stands alone.
static u32 chmod_attributes(u32 attrs, int mode) {
    attrs &= ~0x80u;
    attrs = mode & 0x80 ? attrs & ~1u : attrs | 1u;
    return attrs ? attrs : 0x80;
}
CRT int _chmod(const char *path, int mode) {
    if (!path) return failed(22);
    u32 attrs = GetFileAttributesA(path);
    if (attrs == UINT32_MAX) return file_error();
    return SetFileAttributesA(path, chmod_attributes(attrs, mode)) ? 0 : file_error();
}
CRT int _wchmod(const u16 *path, int mode) {
    if (!path) return failed(22);
    u32 attrs = GetFileAttributesW(path);
    if (attrs == UINT32_MAX) return file_error();
    return SetFileAttributesW(path, chmod_attributes(attrs, mode)) ? 0 : file_error();
}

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
// struct _stati64: only the size has 64 bits, after four bytes without meaning.
typedef struct {
    u32 drive;
    u16 ino, mode;
    int16_t links, uid, gid, pad;
    u32 rdev, unused, size[2];
    int accessed, modified, created, end;
} StatI64;
_Static_assert(sizeof(StatI64) == 48 && offsetof(StatI64, size) == 24, "struct _stati64");
static int status_i64(u32 *data, int program, StatI64 *out) {
    const u32 high = data[7], low_part = data[8];
    data[7] = data[8] = 0; // the 32-bit record does not hold every size
    Stat s;
    if (status(data, program, &s)) return -1;
    const int folder = data[0] & 16;
    *out = (StatI64){s.drive, s.ino, s.mode, s.links, s.uid, s.gid, 0, s.rdev, 0,
                     {folder ? 0 : low_part, folder ? 0 : high}, s.accessed, s.modified, s.created, 0};
    return 0;
}

#define STAT(name, unit, query, record, convert)                                                          \
    CRT int name(const unit *path, record *out) {                                                         \
        u32 data[9];                                                                                      \
        if (!path || !out) return failed(22);                                                             \
        if (!query(path, 0, data)) return file_error();                                                   \
        unsigned n = 0;                                                                                   \
        while (path[n]) ++n;                                                                              \
        return convert(data, n > 4 && path[n - 4] == '.' &&                                               \
                                is_program((u16)path[n - 3], (u16)path[n - 2], (u16)path[n - 1]), out);   \
    }
STAT(_stat, char, GetFileAttributesExA, Stat, status)
STAT(_wstat, u16, GetFileAttributesExW, Stat, status)
STAT(_stati64, char, GetFileAttributesExA, StatI64, status_i64)
STAT(_wstati64, u16, GetFileAttributesExW, StatI64, status_i64)
