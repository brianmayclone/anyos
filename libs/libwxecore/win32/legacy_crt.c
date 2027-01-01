// SPDX-License-Identifier: MIT
// PE32 CRT entry points used by MSVCRT and MinGW programs in addition to the
// UCRT set. Conversions follow the C locale, where one byte is one character.
#include "runtime.h"
#include <stdarg.h>

#define ERRNO (*_errno())
int *_errno(void);
int remove(const char *);
void *malloc(size_t);
void free(void *);
void __declspec(noreturn) abort(void);
void __declspec(noreturn) __stdcall ExitProcess(u32);
void __stdcall OutputDebugStringA(const char *);
u32 __stdcall GetCurrentProcessId(void);
u32 __stdcall GetEnvironmentVariableA(const char *, char *, u32);
int64_t _time64(int64_t *);
#include "crt_signals.h"

// Per-thread CRT scratch between the canvas head (0x818) and the TLS
// generations (0x900): the rand seed, a struct tm and the strtok position.
#define SEED (*(u32 *)PTR(teb() + 0x820))
#define TM ((int *)PTR(teb() + 0x824))
#define TOKEN (*(char **)PTR(teb() + 0x848))

CRT void srand(u32 seed) { SEED = seed ^ 1u; }
CRT int rand(void) {
    u32 value = (SEED ^ 1u) * 214013u + 2531011u;
    SEED = value ^ 1u;
    return (value >> 16) & 0x7fff;
}

int _gmtime64_s(int *, const int64_t *);
CRT int *_gmtime64(const int64_t *seconds) { return _gmtime64_s(TM, seconds) ? NULL : TM; }
CRT int *_localtime64(const int64_t *seconds) { return _gmtime64(seconds); }
// MSVCRT for x86 keeps a 32-bit time_t.
CRT int *localtime(const int *seconds) {
    int64_t wide = seconds ? *seconds : -1;
    return _gmtime64(&wide);
}
CRT int *gmtime(const int *seconds) { return localtime(seconds); }
CRT int time(int *out) {
    int now = (int)_time64(NULL);
    if (out) *out = now;
    return now;
}

CRT int _getpid(void) { return (int)GetCurrentProcessId(); }
CRT int __mb_cur_max = 1; // msvcrt.dll exports the variable itself
CRT int *__p___mb_cur_max(void) { return &__mb_cur_max; }
CRT int _set_error_mode(int mode) {
    static int current;
    if (mode < 0 || mode > 3) {
        ERRNO = 22;
        return -1;
    }
    int old = current;
    if (mode != 3) current = mode;
    return old;
}
CRT void _assert(const char *text, const char *file, u32 line) {
    char digits[12];
    unsigned at = sizeof digits;
    digits[--at] = 0;
    digits[--at] = '\n';
    do digits[--at] = '0' + line % 10;
    while ((line /= 10) && at);
    OutputDebugStringA("Assertion failed: ");
    OutputDebugStringA(text);
    OutputDebugStringA(", ");
    OutputDebugStringA(file);
    OutputDebugStringA(":");
    OutputDebugStringA(digits + at);
    abort();
}
CRT void _amsg_exit(int code) {
    (void)code;
    OutputDebugStringA("WXE32: CRT start-up error\n");
    ExitProcess(255);
}

// Numbered MSVCRT locks are recursive and never destroyed.
static struct { u32 owner, depth; } locks[64];
CRT void _lock(unsigned i) {
    u32 self = DWORD(teb() + 0x24);
    i &= 63;
    if (__atomic_load_n(&locks[i].owner, __ATOMIC_RELAXED) != self)
        while (!__sync_bool_compare_and_swap(&locks[i].owner, 0, self)) Sleep(1);
    ++locks[i].depth;
}
CRT void _unlock(unsigned i) {
    i &= 63;
    if (!--locks[i].depth) __atomic_store_n(&locks[i].owner, 0, __ATOMIC_RELEASE);
}

// The CRT keeps its own copies. Programs may hold the pointer indefinitely,
// so replaced values stay allocated and unchanged values are returned again.
CRT char *getenv(const char *name) {
    static struct Value { struct Value *next; const char *name; char *text; } *values;
    if (!name || !*name) return NULL;
    u32 size = GetEnvironmentVariableA(name, NULL, 0), n = 0;
    if (!size) return NULL;
    while (name[n]) ++n;
    struct Value *v = malloc(sizeof *v + n + 1 + size);
    if (!v) return NULL;
    char *key = (char *)(v + 1);
    for (u32 i = 0; i <= n; ++i) key[i] = name[i];
    v->name = key;
    v->text = key + n + 1;
    if (GetEnvironmentVariableA(name, v->text, size) >= size) {
        free(v);
        return NULL;
    }
    _lock(7);
    for (struct Value *old = values; old; old = old->next) {
        const char *a = old->name, *b = name;
        while (*a && *a == *b) ++a, ++b;
        if (*a != *b) continue;
        for (a = old->text, b = v->text; *a && *a == *b; ++a, ++b) {}
        if (*a != *b) continue;
        _unlock(7);
        free(v);
        return old->text;
    }
    v->next = values;
    values = v;
    _unlock(7);
    return v->text;
}

CRT size_t mbrtowc(u16 *out, const char *text, size_t limit, u32 *state) {
    if (state) *state = 0;
    if (!text) return 0;
    if (!limit) return (size_t)-2;
    if (out) *out = (u8)*text;
    return *text != 0;
}
CRT size_t wcrtomb(char *out, u16 ch, u32 *state) {
    if (state) *state = 0;
    if (!out) return 1;
    if (ch > 255) {
        ERRNO = 42;
        return (size_t)-1;
    }
    *out = (char)ch;
    return 1;
}
CRT size_t mbsrtowcs(u16 *out, const char **text, size_t limit, u32 *state) {
    if (state) *state = 0;
    if (!text || !*text) {
        ERRNO = 22;
        return (size_t)-1;
    }
    const u8 *s = (const u8 *)*text;
    size_t n = 0;
    for (; !out || n < limit; ++n) {
        if (out) out[n] = s[n];
        if (s[n]) continue;
        if (out) *text = NULL;
        return n;
    }
    *text = (const char *)s + n;
    return n;
}

int iswalpha(u16);
static unsigned char_class(u16 c) {
    unsigned mask = 0;
    if (c >= 'A' && c <= 'Z') mask |= 0x101;
    if (c >= 'a' && c <= 'z') mask |= 0x102;
    if (c >= '0' && c <= '9') mask |= 4;
    if ((c >= 9 && c <= 13) || c == ' ') mask |= 8;
    if (c < 32 || c == 127) mask |= 0x20;
    if (c == ' ' || c == '\t') mask |= 0x40;
    if ((c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'f' && c < 128)) mask |= 0x80;
    if (c > 32 && c < 127 && !(mask & 0x107)) mask |= 0x10;
    if (c > 127 && iswalpha(c)) mask |= 0x100;
    return mask;
}
CRT int iswctype(u16 c, u16 mask) { return char_class(c) & mask; }
CRT int iswpunct(u16 c) { return iswctype(c, 0x10); }

// Collation in the C locale compares code units.
#define COLLATE(type, coll, xfrm)                                                        \
    CRT int coll(const type *a, const type *b) {                                         \
        while (*a && *a == *b) ++a, ++b;                                                 \
        return *a < *b ? -1 : *a > *b;                                                   \
    }                                                                                    \
    CRT size_t xfrm(type *out, const type *text, size_t limit) {                         \
        size_t n = 0;                                                                    \
        for (; text[n]; ++n)                                                             \
            if (n < limit) out[n] = text[n];                                             \
        if (n < limit) out[n] = 0;                                                       \
        return n;                                                                        \
    }
COLLATE(u16, wcscoll, wcsxfrm)
COLLATE(u8, strcoll, strxfrm)

CRT char *strncat(char *out, const char *text, size_t limit) {
    char *end = out;
    while (*end) ++end;
    while (limit-- && *text) *end++ = *text++;
    *end = 0;
    return out;
}
static int member(char c, const char *set) {
    for (; *set; ++set)
        if (*set == c) return 1;
    return 0;
}
CRT char *strpbrk(const char *text, const char *set) {
    for (; *text; ++text)
        if (member(*text, set)) return (char *)text;
    return NULL;
}
CRT char *strtok(char *text, const char *set) {
    if (!text) text = TOKEN;
    if (!text) return NULL;
    while (*text && member(*text, set)) ++text;
    if (!*text) {
        TOKEN = NULL;
        return NULL;
    }
    char *start = text;
    while (*text && !member(*text, set)) ++text;
    TOKEN = *text ? text + 1 : NULL;
    *text = 0;
    return start;
}
CRT char *_ultoa(unsigned long value, char *out, int radix) {
    char digits[32];
    unsigned n = 0, at = 0;
    if (!out || radix < 2 || radix > 36) {
        ERRNO = 22;
        return out;
    }
    do {
        unsigned d = value % radix;
        digits[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
    } while (value /= radix);
    while (n) out[at++] = digits[--n];
    out[at] = 0;
    return out;
}
int __stdio_common_vsscanf(uint64_t, const char *, size_t, const char *, void *, const void *);
CRT int sscanf(const char *text, const char *format, ...) {
    va_list args;
    va_start(args, format);
    // Bit 0 selects the MSVCRT meaning of %s and %c.
    int n = __stdio_common_vsscanf(1, text, SIZE_MAX, format, NULL, (const void *)args);
    va_end(args);
    return n;
}

typedef struct {
    u32 device;
    u16 inode, mode;
    short links, uid, gid;
    u32 raw_device;
    int64_t size, access, modified, changed;
} Stat64;
_Static_assert(sizeof(Stat64) == 56, "struct _stat64");
int __stdcall GetFileInformationByHandle(u32, void *);
u32 __stdcall GetFileType(u32);
intptr_t _get_osfhandle(int);
static int64_t unix_time(const u32 *file) {
    // Divide the 64-bit count in two steps without a compiler helper.
    uint64_t ticks = file[0] | (uint64_t)file[1] << 32;
    if (ticks < 116444736000000000ULL) return 0;
    ticks -= 116444736000000000ULL;
    u32 high = (u32)(ticks >> 32), low = (u32)ticks, quotient, rest = high % 10000000;
    __asm__("divl %2" : "=a"(quotient), "+d"(rest) : "r"(10000000), "0"(low));
    return (int64_t)((uint64_t)(high / 10000000) << 32 | quotient);
}
CRT int _fstat64(int fd, Stat64 *out) {
    intptr_t handle = _get_osfhandle(fd);
    if (handle == -1 || !out) {
        if (!out) ERRNO = 22;
        return -1;
    }
    *out = (Stat64){.links = 1};
    u32 type = GetFileType(handle), info[13];
    if (type != 1) {
        out->mode = type == 3 ? 0x1000 : 0x2000;
        out->device = out->raw_device = fd;
        return 0;
    }
    if (!GetFileInformationByHandle(handle, info)) {
        ERRNO = 9;
        return -1;
    }
    out->mode = 0x8000 | (info[0] & 1 ? 0444 : 0666);
    out->access = unix_time(info + 3);
    out->modified = unix_time(info + 5);
    out->changed = unix_time(info + 1);
    out->size = (int64_t)((uint64_t)info[8] << 32 | info[9]);
    return 0;
}
// The UCRT _stat64i32 record keeps all three 64-bit times.
typedef struct {
    u32 device;
    u16 inode, mode;
    short links, uid, gid, pad;
    u32 raw_device;
    int size;
    int64_t access, modified, changed;
} Stat64i32;
_Static_assert(sizeof(Stat64i32) == 48 && offsetof(Stat64i32, size) == 20, "struct _stat64i32");
CRT int _fstat64i32(int fd, Stat64i32 *out) {
    Stat64 s;
    if (!out) return ERRNO = 22, -1;
    if (_fstat64(fd, &s)) return -1;
    if (s.size > INT32_MAX) return ERRNO = 132, -1; // EOVERFLOW
    *out = (Stat64i32){s.device, s.inode, s.mode, s.links, s.uid, s.gid, 0, s.raw_device,
                       (int)s.size, s.access, s.modified, s.changed};
    return 0;
}
// The _stat64 record with 32-bit time stamps.
CRT int _fstati64(int fd, u32 *out) {
    Stat64 s;
    if (!out || _fstat64(fd, &s)) {
        if (!out) ERRNO = 22;
        return -1;
    }
    __builtin_memcpy(out, &s, 32);
    out[8] = (u32)s.access;
    out[9] = (u32)s.modified;
    out[10] = (u32)s.changed;
    out[11] = 0;
    return 0;
}

// D3DX and old MSVC objects read the FDIV workaround flag directly. The PE32
// loader accepts exports from executable sections only.
__attribute__((section(".text"))) const int _adjust_fdiv = 0;

// Compiler intrinsics pass their operands on the x87 stack.
#define X87_1(name, function)                                                                \
    __declspec(dllexport) __declspec(naked) void name(void) {                                \
        __asm__("subl $8, %esp; fstpl (%esp); calll _" #function "; addl $8, %esp; retl"); \
    }
#define X87_2(name, function)                                                                                  \
    __declspec(dllexport) __declspec(naked) void name(void) {                                                  \
        __asm__("subl $16, %esp; fstpl 8(%esp); fstpl (%esp); calll _" #function "; addl $16, %esp; retl"); \
    }
X87_1(_CIsqrt, sqrt)
X87_1(_CIexp, exp)
X87_1(_CIsin, sin)
X87_1(_CIcos, cos)
X87_1(_CItan, tan)
X87_1(_CIatan, atan)
X87_2(_CIatan2, atan2)
X87_1(_CIlog, log)
X87_1(_CIlog10, log10)
X87_1(_CIasin, asin)
X87_1(_CIacos, acos)
X87_1(_CIsinh, sinh)
X87_1(_CIcosh, cosh)
X87_1(_CItanh, tanh)
X87_2(_CIpow, pow)
X87_2(_CIfmod, fmod)

// The abstract control word has fixed bits. Precision and rounding move to
// their x87 positions, and the exception masks are stored in reverse order.
CRT u32 _controlfp(u32 value, u32 mask) {
    static const u32 masks[6][2] = {{0x10, 1}, {0x80000, 2}, {8, 4}, {4, 8}, {2, 16}, {1, 32}};
    u16 word;
    __asm__ volatile("fnstcw %0" : "=m"(word));
    u32 state = 0;
    for (int i = 0; i < 6; ++i)
        if (word & masks[i][1]) state |= masks[i][0];
    state |= (word & 0xc00u) >> 2;
    u32 precision = (word >> 8) & 3;
    state |= precision == 3 ? 0 : precision == 2 ? 0x10000 : 0x20000;
    if (!mask) return state;
    mask &= ~0x80000u; // _controlfp never changes the denormal mask.
    state = (state & ~mask) | (value & mask);
    u16 next = word & 0xf0c0;
    for (int i = 0; i < 6; ++i)
        if (state & masks[i][0]) next |= (u16)masks[i][1];
    next |= (state & 0x300) << 2;
    next |= state & 0x20000 ? 0 : state & 0x10000 ? 0x200 : 0x300;
    __asm__ volatile("fldcw %0" : : "m"(next));
    return state;
}

int __stdcall GetDateFormatA(u32, u32, const void *, const char *, char *, int);
int __stdcall GetTimeFormatA(u32, u32, const void *, const char *, char *, int);
CRT char *_strdate(char *out) { return GetDateFormatA(0x409, 0, NULL, "MM/dd/yy", out, 9) ? out : NULL; }
CRT char *_strtime(char *out) { return GetTimeFormatA(0x409, 0, NULL, "HH:mm:ss", out, 9) ? out : NULL; }
u32 __stdcall GetTempFileNameA(const char *, const char *, u32, char *);
u32 __stdcall GetTempPathA(u32, char *);
int __stdcall DeleteFileA(const char *);
CRT char *_tempnam(const char *folder, const char *prefix) {
    char temp[260];
    if (!GetTempPathA(sizeof temp, temp)) return NULL;
    char *name = malloc(260);
    if (name && !GetTempFileNameA(temp, prefix ? prefix : "t", 0, name) &&
        !(folder && GetTempFileNameA(folder, prefix ? prefix : "t", 0, name))) {
        free(name);
        return NULL;
    }
    if (name) DeleteFileA(name);
    return name;
}

CRT void __declspec(noreturn) terminate(void) __asm__("?terminate@@YAXXZ");
void terminate(void) { abort(); }
// This CRT raises no C++ exceptions of its own. Let other handlers see a
// foreign one; the frame's destructors do not run during such an unwind.
CRT int __CxxFrameHandler(void *record, void *frame, void *context, void *dispatch) {
    (void)record; (void)frame; (void)context; (void)dispatch;
    return 1; // ExceptionContinueSearch
}

// Handlers in other modules receive the exception. The parameters are the
// ones every Microsoft runtime uses.
extern void __stdcall RaiseException(u32, u32, u32, const u32 *);
void __stdcall _CxxThrowException(void *object, const void *info) {
    const u32 args[3] = {0x19930520, U(object), U(info)};
    RaiseException(0xe06d7363, 1, 3, args);
    abort();
}
// Unhandled exceptions go on to the process filter.
CRT int _XcptFilter(u32 code, void *pointers) {
    (void)code; (void)pointers;
    return 0; // EXCEPTION_CONTINUE_SEARCH
}
CRT int64_t _filelengthi64(int fd) {
    Stat64 s;
    return _fstat64(fd, &s) ? -1 : s.size;
}
CRT int _filelength(int fd) {
    int64_t n = _filelengthi64(fd);
    if (n <= INT32_MAX) return (int)n;
    ERRNO = 132; // EOVERFLOW
    return -1;
}
// The name of a type_info belongs to the module that defines the type.
__declspec(dllexport) void __thiscall type_info_dtor(void *self) __asm__("??1type_info@@UAE@XZ");
void __thiscall type_info_dtor(void *self) { (void)self; }

double exp(double);
// Below one half the exponentials cancel, so use the odd series there.
CRT double sinh(double x) {
    double a = x < 0 ? -x : x;
    if (a < 0.5) {
        double s = x * x;
        return x * (1 + s / 6 * (1 + s / 20 * (1 + s / 42 * (1 + s / 72 * (1 + s / 110 * (1 + s / 156))))));
    }
    // Halve the argument near the overflow limit.
    double e = a > 709 ? exp(a / 2) : exp(a);
    double r = a > 709 ? e / 2 * e : (e - 1 / e) / 2;
    return x < 0 ? -r : r;
}
CRT double cosh(double x) {
    double a = x < 0 ? -x : x;
    double e = a > 709 ? exp(a / 2) : exp(a);
    return a > 709 ? e / 2 * e : (e + 1 / e) / 2;
}
CRT double tanh(double x) {
    if (x > 20 || x < -20) return x > 0 ? 1 : -1;
    return sinh(x) / cosh(x);
}

CRT int _unlink(const char *path) { return remove(path); }

static void swap_items(u8 *a, u8 *b, size_t width) {
    while (width--) {
        u8 t = *a;
        *a++ = *b;
        *b++ = t;
    }
}
// Heap sort needs neither memory nor recursion for any input order.
CRT void qsort_s(void *base, size_t count, size_t width, int (*compare)(void *, const void *, const void *), void *context) {
    u8 *items = base;
    if (count < 2 || !width) return;
    size_t start = count / 2, end = count;
    while (end > 1) {
        if (start) {
            --start;
        } else {
            swap_items(items, items + --end * width, width);
        }
        for (size_t root = start, child; (child = 2 * root + 1) < end; root = child) {
            if (child + 1 < end && compare(context, items + child * width, items + (child + 1) * width) < 0) ++child;
            if (compare(context, items + root * width, items + child * width) >= 0) break;
            swap_items(items + root * width, items + child * width, width);
        }
    }
}
