// SPDX-License-Identifier: MIT
// PE32+ CRT: text, conversion, signal, environment and path functions that
// large console programs import next to the common ones.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef uint8_t u8;
DISPATCH_IMPORT int *_errno(void);
#define crt_errno (*_errno())
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void *realloc(void *, size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int ___mb_cur_max_func(void);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT u32 FlsAlloc(void (*)(void *));
DISPATCH_IMPORT void *FlsGetValue(u32);
DISPATCH_IMPORT int FlsSetValue(u32, void *);
DISPATCH_IMPORT int FlsFree(u32);
DISPATCH_IMPORT void ExitProcess(u32);
DISPATCH_IMPORT uintptr_t GetCurrentProcess(void);
DISPATCH_IMPORT void GetSystemTimeAsFileTime(uint64_t *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT u32 GetEnvironmentVariableW(const u16 *, u16 *, u32);
DISPATCH_IMPORT int SetEnvironmentVariableW(const u16 *, const u16 *);
DISPATCH_IMPORT int SetCurrentDirectoryW(const u16 *);
DISPATCH_IMPORT int RemoveDirectoryW(const u16 *);
DISPATCH_IMPORT u32 GetFileAttributesW(const u16 *);
DISPATCH_IMPORT int SetFileAttributesW(const u16 *, u32);
int GetProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
size_t _msize(void *);
int mbtowc(u16 *, const char *, size_t);
size_t wcstombs(char *, const u16 *, size_t);
int _controlfp_s(u32 *, u32, u32);
int _wmkdir(const u16 *);
int _wremove(const u16 *);
int _wrename(const u16 *, const u16 *);
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, const uintptr_t *);

static int failed(int code) {
    crt_errno = code;
    return -1;
}

// State that each thread keeps between calls.
typedef struct {
    char *next;
    void *handler;
    unsigned long os_error;
    char date[26];
} ThreadState;
static ThreadState *thread_state(void) {
    static u32 slot = UINT32_MAX;
    static ThreadState shared; // only without memory for a private one
    u32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        u32 fresh = FlsAlloc(free);
        if (fresh == UINT32_MAX) return &shared;
        if (__atomic_compare_exchange_n(&slot, &index, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) index = fresh;
        else FlsFree(fresh);
    }
    ThreadState *s = FlsGetValue(index);
    if (s) return s;
    if (!(s = malloc(sizeof *s))) return &shared;
    *s = (ThreadState){0};
    if (FlsSetValue(index, s)) return s;
    free(s);
    return &shared;
}

// Text

static int in_set(unsigned c, const char *set) {
    while (*set && (u8)*set != c) ++set;
    return *set != 0;
}
CRT char *strpbrk(const char *text, const char *set) {
    for (; *text; ++text)
        if (in_set((u8)*text, set)) return (char *)text;
    return 0;
}
CRT u16 *wcspbrk(const u16 *text, const u16 *set) {
    for (; *text; ++text)
        for (const u16 *s = set; *s; ++s)
            if (*s == *text) return (u16 *)text;
    return 0;
}
CRT char *strtok(char *text, const char *set) {
    ThreadState *s = thread_state();
    if (!text) text = s->next;
    if (!text) return 0;
    while (*text && in_set((u8)*text, set)) ++text;
    if (!*text) {
        s->next = 0;
        return 0;
    }
    char *start = text;
    while (*text && !in_set((u8)*text, set)) ++text;
    s->next = *text ? text + 1 : 0;
    *text = 0;
    return start;
}
CRT char *strcat(char *out, const char *text) {
    char *at = out;
    while (*at) ++at;
    while ((*at++ = *text++)) {}
    return out;
}
CRT size_t __strncnt(const char *text, size_t limit) {
    size_t n = 0;
    while (n < limit && text[n]) ++n;
    return n;
}
CRT char *_strlwr(char *text) {
    for (char *p = text; *p; ++p)
        if (*p >= 'A' && *p <= 'Z') *p += 32;
    return text;
}
CRT char *_strupr(char *text) {
    for (char *p = text; *p; ++p)
        if (*p >= 'a' && *p <= 'z') *p -= 32;
    return text;
}
CRT int _strupr_s(char *text, size_t cap) {
    if (!text || !cap) return crt_errno = 22;
    if (__strncnt(text, cap) == cap) {
        text[0] = 0;
        return crt_errno = 34;
    }
    _strupr(text);
    return 0;
}
CRT u16 *_wcsupr(u16 *text) {
    for (u16 *p = text; *p; ++p)
        if (*p >= 'a' && *p <= 'z') *p -= 32;
    return text;
}
CRT u16 *_wcsrev(u16 *text) {
    size_t n = 0;
    while (text[n]) ++n;
    for (size_t i = 0; i < n / 2; ++i) {
        u16 c = text[i];
        text[i] = text[n - 1 - i];
        text[n - 1 - i] = c;
    }
    return text;
}
// LC_COLLATE is always "C" here, which compares code units.
CRT int wcscoll(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a < *b ? -1 : *a > *b;
}
CRT size_t wcsxfrm(u16 *out, const u16 *text, size_t limit) {
    size_t n = 0;
    while (text[n]) ++n;
    for (size_t i = 0; i < limit && i <= n; ++i) out[i] = text[i];
    return n;
}

CRT size_t mbstowcs(u16 *out, const char *text, size_t limit) {
    if (!text) return (size_t)failed(22);
    int utf8 = ___mb_cur_max_func() > 1;
    for (size_t n = 0;; ++n) {
        if (out && n >= limit) return n;
        const u8 *p = (const u8 *)text;
        if (utf8 && *p >= 0xf0) { // four bytes make a surrogate pair
            if (*p > 0xf4 || (p[1] & 0xc0) != 0x80 || (p[2] & 0xc0) != 0x80 || (p[3] & 0xc0) != 0x80)
                return (size_t)failed(42);
            u32 value = (*p & 7u) << 18 | (p[1] & 63u) << 12 | (p[2] & 63u) << 6 | (p[3] & 63u);
            if (value < 0x10000 || value > 0x10ffff) return (size_t)failed(42);
            if (out && n + 1 >= limit) return n;
            if (out) {
                out[n] = (u16)(0xd800 + ((value - 0x10000) >> 10));
                out[n + 1] = (u16)(0xdc00 | (value & 0x3ff));
            }
            ++n;
            text += 4;
            continue;
        }
        size_t room = 1;
        while (room < 3 && text[room - 1]) ++room;
        int width = mbtowc(out ? out + n : 0, text, room);
        if (width < 0) return SIZE_MAX;
        if (!width) return n;
        text += width;
    }
}
CRT int wctomb(char *out, u16 unit) {
    if (!out) return 0; // no shift states
    if (!unit) {
        *out = 0;
        return 1;
    }
    u16 text[2] = {unit, 0};
    char bytes[4];
    size_t n = wcstombs(bytes, text, sizeof bytes);
    if (n == SIZE_MAX) return -1;
    for (size_t i = 0; i < n; ++i) out[i] = bytes[i];
    return (int)n;
}
CRT size_t wcrtomb(char *out, u16 unit, int *state) {
    if (state) *state = 0;
    if (!out) return 1;
    int n = wctomb(out, unit);
    return n < 0 ? SIZE_MAX : (size_t)n;
}

CRT char *_itoa(int value, char *out, int radix) {
    if (!out || radix < 2 || radix > 36) {
        failed(22);
        return out;
    }
    char digits[33];
    int n = 0, negative = radix == 10 && value < 0;
    u32 rest = negative ? 0u - (u32)value : (u32)value;
    do {
        u32 d = rest % (u32)radix;
        digits[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
    } while (rest /= (u32)radix);
    char *at = out;
    if (negative) *at++ = '-';
    while (n) *at++ = digits[--n];
    *at = 0;
    return out;
}
CRT int64_t _abs64(int64_t value) { return value < 0 ? (int64_t)(0 - (uint64_t)value) : value; }

// count significant digits without sign and point. *point tells where the
// decimal point belongs.
CRT int _ecvt_s(char *out, size_t size, double value, int count, int *point, int *sign) {
    if (!out || !size || !point || !sign) return crt_errno = 22;
    *out = 0;
    if (count < 0) count = 0;
    if ((size_t)count + 1 > size) return crt_errno = 34;
    union { double d; uintptr_t bits; } v = {value};
    *sign = (int)(v.bits >> 63);
    v.bits &= INT64_MAX;
    *point = 0;
    if (!count) return 0;
    if (count > 400) return crt_errno = 34;
    char text[420];
    uintptr_t args[] = {(uintptr_t)count - 1, v.bits};
    int n = __stdio_common_vsprintf(0, text, sizeof text, "%.*e", 0, args);
    if (n <= 0) return crt_errno = 22;
    int i = 0, used = 0;
    for (; i < n && text[i] != 'e'; ++i)
        if (text[i] >= '0' && text[i] <= '9' && used < count) out[used++] = text[i];
    out[used] = 0;
    if (i + 1 < n && v.d) {
        int minus = text[i + 1] == '-', exponent = 0;
        for (i += 2; i < n; ++i) exponent = exponent * 10 + text[i] - '0';
        *point = (minus ? -exponent : exponent) + 1;
    }
    return 0;
}

// Time

CRT long clock(void) {
    uint64_t start, end, kernel, user, now;
    if (!GetProcessTimes(GetCurrentProcess(), &start, &end, &kernel, &user)) return -1;
    GetSystemTimeAsFileTime(&now);
    uint64_t ms = now > start ? (now - start) / 10000 : 0;
    return ms > INT32_MAX ? -1 : (long)ms;
}
CRT char *asctime(const int *tm) {
    static const char days[] = "SunMonTueWedThuFriSat", months[] = "JanFebMarAprMayJunJulAugSepOctNovDec";
    if (!tm || tm[0] < 0 || tm[0] > 60 || tm[1] < 0 || tm[1] > 59 || tm[2] < 0 || tm[2] > 23 || tm[3] < 1 ||
        tm[3] > 31 || (u32)tm[4] > 11 || tm[5] < 0 || tm[5] > 8099 || (u32)tm[6] > 6) {
        failed(22);
        return 0;
    }
    char *out = thread_state()->date, *p = out;
    for (int i = 0; i < 3; ++i) *p++ = days[tm[6] * 3 + i];
    *p++ = ' ';
    for (int i = 0; i < 3; ++i) *p++ = months[tm[4] * 3 + i];
    *p++ = ' ';
    static const char after[] = " ::  ";
    const int parts[] = {tm[3], tm[2], tm[1], tm[0]};
    for (int i = 0; i < 4; ++i) {
        *p++ = (char)('0' + parts[i] / 10);
        *p++ = (char)('0' + parts[i] % 10);
        *p++ = after[i == 3 ? 3 : i];
    }
    int year = tm[5] + 1900;
    for (int scale = 1000; scale; scale /= 10) *p++ = (char)('0' + year / scale % 10);
    *p++ = '\n';
    *p = 0;
    return out;
}

// Signals and error handling

typedef void (*Handler)(int);
static Handler handlers[7];
static int signal_slot(int number) {
    static const u8 numbers[] = {2, 4, 8, 11, 15, 21, 22};
    if (number == 6) number = 22; // SIGABRT_COMPAT
    for (int i = 0; i < 7; ++i)
        if (numbers[i] == number) return i;
    return -1;
}
CRT Handler signal(int number, Handler next) {
    int slot = signal_slot(number);
    if (slot < 0 || (uintptr_t)next == 2 || (uintptr_t)next == 3 || (uintptr_t)next == 4) {
        failed(22);
        return (Handler)(uintptr_t)-1; // SIG_ERR
    }
    return __atomic_exchange_n(&handlers[slot], next, __ATOMIC_ACQ_REL);
}
CRT int raise(int number) {
    int slot = signal_slot(number);
    if (slot < 0) return failed(22);
    Handler h = __atomic_exchange_n(&handlers[slot], 0, __ATOMIC_ACQ_REL);
    if ((uintptr_t)h == 1) { // SIG_IGN stays
        __atomic_store_n(&handlers[slot], h, __ATOMIC_RELEASE);
        return 0;
    }
    if (!h) ExitProcess(3);
    h(number);
    return 0;
}
CRT u32 _set_abort_behavior(u32 flags, u32 mask) {
    static u32 behavior = 3; // _WRITE_ABORT_MSG | _CALL_REPORTFAULT
    u32 old = behavior;
    behavior = (old & ~mask) | (flags & mask);
    return old;
}
CRT int _set_error_mode(int mode) {
    static int current;
    if (mode == 3) return current; // _REPORT_ERRMODE
    if ((u32)mode > 2) return failed(22);
    return __atomic_exchange_n(&current, mode, __ATOMIC_ACQ_REL);
}
static void *invalid_handler, *new_handler;
CRT void *_set_invalid_parameter_handler(void *next) { return __atomic_exchange_n(&invalid_handler, next, __ATOMIC_ACQ_REL); }
CRT void *_set_thread_local_invalid_parameter_handler(void *next) {
    ThreadState *s = thread_state();
    void *old = s->handler;
    s->handler = next;
    return old;
}
CRT void *_set_new_handler(void *next) { return __atomic_exchange_n(&new_handler, next, __ATOMIC_ACQ_REL); }
CRT __declspec(noreturn) void _invalid_parameter_noinfo_noreturn(void) {
    void (*handler)(const u16 *, const u16 *, const u16 *, u32, uintptr_t) = thread_state()->handler;
    if (!handler) handler = __atomic_load_n(&invalid_handler, __ATOMIC_ACQUIRE);
    if (handler) handler(0, 0, 0, 0, 0);
    ExitProcess(0xc0000417); // STATUS_INVALID_CRUNTIME_PARAMETER
    __builtin_unreachable();
}
CRT unsigned long *__doserrno(void) { return &thread_state()->os_error; }

CRT u32 _control87(u32 value, u32 mask) {
    u32 now = 0;
    _controlfp_s(&now, value, mask);
    return now;
}
// FE_INEXACT is 1 and FE_INVALID is 16. MXCSR counts the other way round and
// has the denormal flag in between.
static const u8 fe_bits[] = {32, 16, 8, 4, 1};
CRT int fetestexcept(int wanted) {
    u32 state = __builtin_ia32_stmxcsr();
    int found = 0;
    for (int i = 0; i < 5; ++i)
        if (state & fe_bits[i]) found |= 1 << i;
    return found & wanted;
}
CRT int feclearexcept(int flags) {
    u32 state = __builtin_ia32_stmxcsr();
    for (int i = 0; i < 5; ++i)
        if (flags & 1 << i) state &= ~(u32)fe_bits[i];
    __builtin_ia32_ldmxcsr(state);
    return 0;
}

CRT void *_recalloc(void *old, size_t count, size_t width) {
    if (width && count > SIZE_MAX / 2 / width) {
        failed(12);
        return 0;
    }
    size_t bytes = count * width, before = old ? _msize(old) : 0;
    u8 *next = realloc(old, bytes);
    for (size_t i = before; next && i < bytes; ++i) next[i] = 0;
    return next;
}

// Environment. A returned value stays valid until the variable is read again.

static struct Entry { struct Entry *link; u16 *value; u32 cap; u16 name[]; } *entries;
static void *entries_lock;
DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
static u16 upper(u16 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
#include "narrow_environ.h"
CRT u16 *_wgetenv(const u16 *name) {
    if (!name || !*name) return 0;
    u32 length = 0;
    while (name[length]) ++length;
    AcquireSRWLockExclusive(&entries_lock);
    struct Entry *e = entries;
    for (; e; e = e->link) {
        u32 i = 0;
        while (i <= length && upper(e->name[i]) == upper(name[i])) ++i;
        if (i > length) break;
    }
    u16 *result = 0;
    u32 need = GetEnvironmentVariableW(name, 0, 0);
    if (need && !e && (e = malloc(sizeof *e + (length + 1) * sizeof(u16)))) {
        for (u32 i = 0; i <= length; ++i) e->name[i] = name[i];
        e->value = 0;
        e->cap = 0;
        e->link = entries;
        entries = e;
    }
    if (need && e) {
        if (need > e->cap) {
            u16 *grown = realloc(e->value, need * sizeof(u16));
            if (grown) {
                e->value = grown;
                e->cap = need;
            }
        }
        if (need <= e->cap) {
            u32 n = GetEnvironmentVariableW(name, e->value, e->cap);
            if (n < e->cap) result = e->value;
        }
    }
    ReleaseSRWLockExclusive(&entries_lock);
    return result;
}
CRT int _wputenv_s(const u16 *name, const u16 *value) {
    if (!name || !*name || !value) return crt_errno = 22;
    for (const u16 *p = name; *p; ++p)
        if (*p == '=') return crt_errno = 22;
    if (!SetEnvironmentVariableW(name, *value ? value : 0) && (*value || GetLastError() != 203)) return crt_errno = 22;
    AcquireSRWLockExclusive(&entries_lock);
    const int noted = note_variable(name, value);
    ReleaseSRWLockExclusive(&entries_lock);
    return noted ? 0 : (crt_errno = 12);
}
CRT int _putenv_s(const char *name, const char *value) {
    if (!name || !value) return crt_errno = 22;
    int n = MultiByteToWideChar(0, 0, name, -1, 0, 0), v = MultiByteToWideChar(0, 0, value, -1, 0, 0);
    if (n <= 0 || v <= 0) return crt_errno = 22;
    u16 *wide = malloc(((size_t)n + (size_t)v) * sizeof(u16));
    if (!wide) return crt_errno = 12;
    int error = 22;
    if (MultiByteToWideChar(0, 0, name, -1, wide, n) && MultiByteToWideChar(0, 0, value, -1, wide + n, v))
        error = _wputenv_s(wide, wide + n);
    free(wide);
    return error ? crt_errno = error : 0;
}
CRT int _wputenv(const u16 *text) {
    if (!text) return failed(22);
    u32 at = 0;
    while (text[at] && text[at] != '=') ++at;
    if (!at || !text[at]) return failed(22);
    u16 *name = malloc((at + 1) * sizeof(u16));
    if (!name) return failed(12);
    for (u32 i = 0; i < at; ++i) name[i] = text[i];
    name[at] = 0;
    int error = _wputenv_s(name, text + at + 1);
    free(name);
    return error ? -1 : 0;
}

// Paths

static int path_error(void) {
    u32 e = GetLastError();
    return failed(e == 2 || e == 3 || e == 123 || e == 267 ? 2 : e == 145 ? 41 : e == 183 ? 17 : e == 87 ? 22 : 13);
}
static int narrow_path(const char *path, u16 out[1024]) {
    return (path && *path && MultiByteToWideChar(0, 0, path, -1, out, 1024)) || (failed(path && *path ? 38 : 2), 0);
}
CRT int _mkdir(const char *path) {
    u16 wide[1024];
    return narrow_path(path, wide) ? _wmkdir(wide) : -1;
}
CRT int _unlink(const char *path) {
    u16 wide[1024];
    return narrow_path(path, wide) ? _wremove(wide) : -1;
}
CRT int _wunlink(const u16 *path) { return _wremove(path); }
// Each function holds one path: both together need a stack probe.
__attribute__((noinline)) static int rename_to(const u16 *from, const char *to) {
    u16 wide[1024];
    return narrow_path(to, wide) ? _wrename(from, wide) : -1;
}
CRT int rename(const char *from, const char *to) {
    u16 wide[1024];
    return narrow_path(from, wide) ? rename_to(wide, to) : -1;
}
CRT int _wrmdir(const u16 *path) {
    if (!path) return failed(22);
    return RemoveDirectoryW(path) ? 0 : path_error();
}
CRT int _wchdir(const u16 *path) {
    if (!path) return failed(22);
    return SetCurrentDirectoryW(path) ? 0 : path_error();
}
// Only the write permission exists. It is the DOS read-only flag. Unix
// programs pass more bits, which mean nothing here.
CRT int _wchmod(const u16 *path, int mode) {
    if (!path) return failed(22);
    u32 now = GetFileAttributesW(path);
    if (now == UINT32_MAX) return path_error();
    return SetFileAttributesW(path, mode & 0x80 ? now & ~1u : now | 1u) ? 0 : path_error();
}
static int creation_mask;
CRT int _umask(int mask) {
    return __atomic_exchange_n(&creation_mask, mask & 0x180, __ATOMIC_ACQ_REL);
}

typedef struct {
    u32 drive;
    u16 ino, mode, links, uid, gid, reserved;
    u32 rdev, pad;
    int64_t size, accessed, modified, created;
} Stat64;
typedef struct {
    u32 drive;
    u16 ino, mode, links, uid, gid, reserved;
    u32 rdev;
    int size;
    int64_t accessed, modified, created;
} Stat64i32;
int _wstat64(const u16 *, Stat64 *);
CRT int _stat64(const char *path, Stat64 *out) {
    u16 wide[1024];
    return narrow_path(path, wide) ? _wstat64(wide, out) : -1;
}
CRT int _wstat64i32(const u16 *path, Stat64i32 *out) {
    if (!out) return failed(22);
    Stat64 s;
    if (_wstat64(path, &s)) return -1;
    if (s.size > INT32_MAX) return failed(132);
    *out = (Stat64i32){s.drive, s.ino, s.mode, s.links, s.uid, s.gid, 0, s.rdev, (int)s.size,
                       s.accessed, s.modified, s.created};
    return 0;
}
CRT int _stat64i32(const char *path, Stat64i32 *out) {
    u16 wide[1024];
    return narrow_path(path, wide) ? _wstat64i32(wide, out) : -1;
}

// Child processes. The CRT joins the arguments with spaces and leaves quoting
// to the caller.

DISPATCH_IMPORT int CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
DISPATCH_IMPORT u32 WaitForSingleObject(uintptr_t, u32);
DISPATCH_IMPORT int GetExitCodeProcess(uintptr_t, u32 *);
DISPATCH_IMPORT int CloseHandle(uintptr_t);
static u16 *joined(const u16 *const *list, u16 between) {
    size_t total = 2;
    for (const u16 *const *p = list; *p; ++p)
        for (const u16 *t = *p;; ++t) {
            ++total;
            if (!*t) break;
        }
    u16 *out = malloc(total * sizeof(u16)), *at = out;
    if (!out) return 0;
    for (const u16 *const *p = list; *p; ++p) {
        for (const u16 *t = *p; *t; ++t) *at++ = *t;
        if (p[1] || !between) *at++ = between;
    }
    at[0] = at[1] = 0;
    return out;
}
CRT intptr_t _wspawnve(int mode, const u16 *path, const u16 *const *args, const u16 *const *env) {
    if (!path || !*path || !args || !args[0] || (u32)mode > 4) return failed(22);
    u16 *line = joined(args, ' '), *block = env ? joined(env, 0) : 0;
    struct { u32 size, pad; void *names[3]; u32 numbers[8]; u16 show, extra; void *rest[4]; } startup = {.size = 104};
    _Static_assert(sizeof startup == 104, "STARTUPINFOW");
    struct { uintptr_t process, thread; u32 ids[2]; } child;
    intptr_t result = -1;
    if (!line || (env && !block)) failed(12);
    else if (!CreateProcessW(path, line, 0, 0, 1, 0x400 | (mode == 4 ? 8 : 0), block, 0, &startup, &child)) path_error();
    else {
        CloseHandle(child.thread);
        u32 code = 0;
        switch (mode) {
        case 0: // _P_WAIT
            WaitForSingleObject(child.process, UINT32_MAX);
            GetExitCodeProcess(child.process, &code);
            CloseHandle(child.process);
            result = (int)code;
            break;
        case 2: // _P_OVERLAY
            ExitProcess(0);
            break;
        case 4: // _P_DETACH
            CloseHandle(child.process);
            result = 0;
            break;
        default: result = (intptr_t)child.process;
        }
    }
    free(line);
    free(block);
    return result;
}
CRT intptr_t _wspawnv(int mode, const u16 *path, const u16 *const *args) { return _wspawnve(mode, path, args, 0); }
CRT intptr_t _wexecve(const u16 *path, const u16 *const *args, const u16 *const *env) { return _wspawnve(2, path, args, env); }
CRT intptr_t _wexecv(const u16 *path, const u16 *const *args) { return _wspawnve(2, path, args, 0); }
CRT intptr_t _cwait(int *status, intptr_t process, int action) {
    (void)action;
    u32 code;
    if (WaitForSingleObject((uintptr_t)process, UINT32_MAX) || !GetExitCodeProcess((uintptr_t)process, &code))
        return failed(10); // ECHILD
    if (status) *status = (int)code;
    CloseHandle((uintptr_t)process);
    return process;
}
CRT int _wsystem(const u16 *command) {
    static const u16 shell[] = L"C:\\Windows\\System32\\cmd.exe";
    if (!command) return GetFileAttributesW(shell) != UINT32_MAX;
    const u16 *args[] = {L"cmd.exe", L"/c", command, 0};
    return (int)_wspawnve(0, shell, args, 0);
}

CRT long labs(long value) { return value < 0 ? (long)(0ul - (unsigned long)value) : value; }
CRT unsigned long _byteswap_ulong(unsigned long value) { return __builtin_bswap32(value); }
CRT uint64_t _byteswap_uint64(uint64_t value) { return __builtin_bswap64(value); }

CRT int _heapwalk(void *entry) {
    (void)entry;
    return -5; // _HEAPEND: the blocks are not enumerated
}
int _chsize_s(int fd, int64_t size);
CRT int _chsize(int fd, int32_t size) { return _chsize_s(fd, size) ? -1 : 0; }

DISPATCH_IMPORT void SetLastError(u32);
// Unique until the computer restarts: later than every earlier value.
CRT int AllocateLocallyUniqueId(uint64_t *out) {
    static uint64_t last;
    uint64_t now, old = __atomic_load_n(&last, __ATOMIC_RELAXED);
    GetSystemTimeAsFileTime(&now);
    do {
        if (now <= old) now = old + 1;
    } while (!__atomic_compare_exchange_n(&last, &old, now, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED));
    *out = now;
    return 1;
}

// A call of a pure virtual function goes to the handler of the program first.
typedef void (*PureHandler)(void);
static PureHandler pure_handler;
CRT PureHandler _set_purecall_handler(PureHandler fn) { return __atomic_exchange_n(&pure_handler, fn, __ATOMIC_ACQ_REL); }
CRT PureHandler _get_purecall_handler(void) { return __atomic_load_n(&pure_handler, __ATOMIC_ACQUIRE); }
CRT __declspec(noreturn) int _purecall(void) {
    PureHandler fn = _get_purecall_handler();
    if (fn) fn();
    raise(22); // SIGABRT, as abort does
    ExitProcess(3);
    __builtin_unreachable();
}
