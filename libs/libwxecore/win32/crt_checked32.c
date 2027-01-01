// SPDX-License-Identifier: MIT
// PE32 CRT: functions with checked arguments and what the static parts of the
// Visual C++ 2015 libraries import. The 64-bit counterparts are in crt64.c.
#include "runtime.h"
extern int *_errno(void);
extern void _invalid_parameter_noinfo(void);
extern void *malloc(size_t);
extern void free(void *);
extern int mbtowc(u16 *, const char *, size_t);
extern size_t wcstombs(char *, const u16 *, size_t);
extern int _wcsnicmp(const u16 *, const u16 *, size_t);
extern double round(double);
extern void *fopen(const char *, const char *);
extern char *setlocale(int, const char *);
extern char *_strtime(char *);
extern int _localtime64_s(int *, const int64_t *);
void __stdcall GetSystemTimeAsFileTime(u32 *);
u32 __stdcall GetTimeZoneInformation(u32 *);
u32 __stdcall GetEnvironmentVariableA(const char *, char *, u32);
u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);
u32 __stdcall GetLastError(void);
int _access(const char *, int);
int _waccess(const u16 *, int);
int _stat(const char *, void *);
int _wstat(const u16 *, void *);

enum { NO_MEMORY = 12, BAD_ARGUMENT = 22, OUT_OF_DOMAIN = 33, OUT_OF_RANGE = 34 };
static int failed(int code) { return *_errno() = code; }

CRT int _get_errno(int *value) {
    if (!value) return BAD_ARGUMENT;
    *value = *_errno();
    return 0;
}
CRT int _set_errno(int value) {
    *_errno() = value;
    return 0;
}

CRT unsigned long _byteswap_ulong(unsigned long n) { return __builtin_bswap32(n); }
CRT uint64_t _byteswap_uint64(uint64_t n) { return __builtin_bswap64(n); }
CRT u16 _byteswap_ushort(u16 n) { return __builtin_bswap16(n); }

static int invalid_argument(int code) {
    failed(code);
    _invalid_parameter_noinfo();
    return code;
}

CRT int memcpy_s(void *out, size_t capacity, const void *src, size_t count) {
    if (!count) return 0;
    if (!out) return invalid_argument(BAD_ARGUMENT);
    if (!src || count > capacity) {
        __builtin_memset(out, 0, capacity);
        return invalid_argument(src ? OUT_OF_RANGE : BAD_ARGUMENT);
    }
    __builtin_memcpy(out, src, count);
    return 0;
}

CRT int wmemmove_s(u16 *out, size_t capacity, const u16 *src, size_t count) {
    if (!count) return 0;
    if (!out || !src) return invalid_argument(BAD_ARGUMENT);
    if (count > capacity || count > SIZE_MAX / sizeof(u16)) return invalid_argument(OUT_OF_RANGE);
    __builtin_memmove(out, src, count * sizeof(u16));
    return 0;
}

// _access and _waccess validate the mode and set errno on failure.
CRT int _access_s(const char *path, int mode) {
    return _access(path, mode) ? *_errno() : 0;
}
CRT int _waccess_s(const u16 *path, int mode) {
    return _waccess(path, mode) ? *_errno() : 0;
}

// Text
extern int _wcsupr_s(u16 *, size_t);
extern int _wcslwr_s(u16 *, size_t);
CRT u16 *_wcsupr(u16 *text) { return _wcsupr_s(text, SIZE_MAX) ? NULL : text; }
CRT u16 *_wcslwr(u16 *text) { return _wcslwr_s(text, SIZE_MAX) ? NULL : text; }
CRT int _wcsicmp_l(const u16 *a, const u16 *b, const void *locale) {
    (void)locale; // Only the C locale is available on PE32.
    if (!a || !b) return invalid_argument(BAD_ARGUMENT), 0x7fffffff;
    return _wcsnicmp(a, b, SIZE_MAX);
}
CRT size_t mbstowcs(u16 *out, const char *text, size_t limit) {
    if (!text) return failed(BAD_ARGUMENT), SIZE_MAX;
    for (size_t n = 0;; ++n) {
        if (out && n >= limit) return n;
        size_t room = 1;
        while (room < 3 && text[room - 1]) ++room;
        const int width = mbtowc(out ? out + n : 0, text, room);
        if (width < 0) return SIZE_MAX;
        if (!width) return n;
        text += width;
    }
}
// Counts characters, not bytes.
CRT size_t _mbstrlen(const char *text) { return mbstowcs(NULL, text, 0); }
CRT int wctomb_s(int *written, char *out, size_t size, u16 unit) {
    char bytes[8] = {0};
    const u16 text[2] = {unit, 0};
    if (written) *written = out ? -1 : 0;
    if (!out) return size ? failed(BAD_ARGUMENT) : 0; // no shift states
    size_t n = unit ? wcstombs(bytes, text, sizeof bytes) : 1;
    if (n == SIZE_MAX) return *_errno();
    if (n > size) return failed(OUT_OF_RANGE);
    for (size_t i = 0; i < n; ++i) out[i] = bytes[i];
    if (written) *written = (int)n;
    return 0;
}
CRT int _wcsset_s(u16 *text, size_t size, u16 value) {
    size_t n = 0;
    if (text) {
        while (n < size && text[n]) ++n;
        if (n < size) {
            for (size_t i = 0; i < n; ++i) text[i] = value;
            return 0;
        }
        if (size) *text = 0;
    }
    *_errno() = BAD_ARGUMENT;
    _invalid_parameter_noinfo();
    return BAD_ARGUMENT;
}
CRT int _strupr_s(char *text, size_t size) {
    size_t n = 0;
    if (!text) return failed(BAD_ARGUMENT);
    while (n < size && text[n]) ++n;
    if (n == size) {
        if (size) *text = 0;
        return failed(BAD_ARGUMENT);
    }
    for (; *text; ++text)
        if (*text >= 'a' && *text <= 'z') *text -= 32;
    return 0;
}
// LC_COLLATE is always "C" here, which compares code units.
CRT int _wcsnicoll(const u16 *a, const u16 *b, size_t n) { return _wcsnicmp(a, b, n); }
CRT const u16 *_wsetlocale(int category, const u16 *name) {
    char narrow[2] = {0};
    if (name && *name && (*name != 'C' || name[1])) return NULL;
    if (name) *narrow = (char)*name;
    return setlocale(category, name ? narrow : NULL) ? L"C" : NULL;
}
// Use the length reported by the same Win32 call that fills the buffer.
// Win32 includes the terminator only for size queries and short buffers.
static int checked_env(size_t *need, void *out, size_t size, const void *name, int wide) {
    if (out && size) {
        if (wide) *(u16 *)out = 0;
        else *(char *)out = 0;
    }
    if (need) *need = 0;
    if (!need || !name || (!out && size) || (out && !size))
        return invalid_argument(BAD_ARGUMENT);
    u32 count = wide ? GetEnvironmentVariableW(name, out, size)
                     : GetEnvironmentVariableA(name, out, size);
    if (!count) {
        u32 error = GetLastError();
        if (error == 203) return 0; // Variable not present.
        if (error || !size) return failed(error == 8 ? NO_MEMORY : BAD_ARGUMENT);
    }
    *need = count < size ? count + 1 : count;
    return size && count >= size ? failed(OUT_OF_RANGE) : 0;
}

CRT int getenv_s(size_t *need, char *out, size_t size, const char *name) {
    return checked_env(need, out, size, name, 0);
}

CRT int _wgetenv_s(size_t *need, u16 *out, size_t size, const u16 *name) {
    return checked_env(need, out, size, name, 1);
}

CRT int _dupenv_s(char **out, size_t *size, const char *name) {
    if (size) *size = 0;
    if (!out) return failed(BAD_ARGUMENT);
    *out = NULL;
    if (!name) return failed(BAD_ARGUMENT);
    const u32 need = GetEnvironmentVariableA(name, NULL, 0);
    if (!need) return 0;
    char *text = malloc(need);
    if (!text) return failed(NO_MEMORY);
    if (GetEnvironmentVariableA(name, text, need) >= need) *text = 0;
    *out = text;
    if (size) *size = need;
    return 0;
}

// Files
CRT int fopen_s(void **out, const char *path, const char *mode) {
    if (!out) return failed(BAD_ARGUMENT);
    *out = NULL;
    if (!path || !mode) return failed(BAD_ARGUMENT);
    *out = fopen(path, mode);
    return *out ? 0 : *_errno();
}
typedef struct {
    u32 drive;
    u16 ino, mode, links, uid, gid, pad;
    u32 rdev;
    int size, accessed, modified, created;
} Stat; // of msvcrt.dll, see msvcrt_names32.c
typedef struct {
    u32 drive;
    u16 ino, mode, links, uid, gid, pad;
    u32 rdev;
    int size;
    int64_t accessed, modified, created;
} Stat64i32;
_Static_assert(sizeof(Stat) == 36 && sizeof(Stat64i32) == 48, "struct _stat of msvcrt.dll and of the universal CRT");
static int widened(int result, const Stat *in, Stat64i32 *out) {
    if (!result)
        *out = (Stat64i32){in->drive, in->ino, in->mode, in->links, in->uid, in->gid, 0, in->rdev, in->size,
                           in->accessed, in->modified, in->created};
    return result;
}
CRT int _stat64i32(const char *path, Stat64i32 *out) {
    Stat s;
    return out ? widened(_stat(path, &s), &s, out) : (failed(BAD_ARGUMENT), -1);
}
CRT int _wstat64i32(const u16 *path, Stat64i32 *out) {
    Stat s;
    return out ? widened(_wstat(path, &s), &s, out) : (failed(BAD_ARGUMENT), -1);
}

// Time
enum { TIME_TEXT = 26 };
static char *digits(char *at, int value, int width, char blank) {
    for (int i = width; i--; value /= 10) at[i] = value || i == width - 1 ? (char)('0' + value % 10) : blank;
    return at + width;
}
CRT int asctime_s(char *out, size_t size, const int *tm) {
    static const char days[] = "SunMonTueWedThuFriSat", months[] = "JanFebMarAprMayJunJulAugSepOctNovDec";
    enum { SECOND, MINUTE, HOUR, DAY, MONTH, YEAR, WEEKDAY };
    if (out && size) *out = 0;
    if (!out || size < TIME_TEXT || !tm || (u32)tm[MONTH] > 11 || (u32)tm[WEEKDAY] > 6 || (u32)tm[HOUR] > 23 ||
        (u32)tm[MINUTE] > 59 || (u32)tm[SECOND] > 60 || tm[DAY] < 1 || tm[DAY] > 31 || (u32)tm[YEAR] > 8099)
        return failed(BAD_ARGUMENT);
    char *at = out;
    for (int i = 0; i < 3; ++i) *at++ = days[tm[WEEKDAY] * 3 + i];
    *at++ = ' ';
    for (int i = 0; i < 3; ++i) *at++ = months[tm[MONTH] * 3 + i];
    *at++ = ' ';
    at = digits(at, tm[DAY], 2, ' ');
    *at++ = ' ';
    at = digits(at, tm[HOUR], 2, '0');
    *at++ = ':';
    at = digits(at, tm[MINUTE], 2, '0');
    *at++ = ':';
    at = digits(at, tm[SECOND], 2, '0');
    *at++ = ' ';
    at = digits(at, tm[YEAR] + 1900, 4, '0');
    *at++ = '\n';
    *at = 0;
    return 0;
}
CRT int _ctime64_s(char *out, size_t size, const int64_t *seconds) {
    int tm[9];
    if (out && size) *out = 0;
    if (!out || size < TIME_TEXT || !seconds) return failed(BAD_ARGUMENT);
    const int error = _localtime64_s(tm, seconds);
    return error ? error : asctime_s(out, size, tm);
}
CRT int _strtime_s(char *out, size_t size) {
    if (out && size) *out = 0;
    if (!out || !size) return failed(BAD_ARGUMENT);
    if (size < 9) return failed(OUT_OF_RANGE);
    return _strtime(out) ? 0 : *_errno();
}
CRT int _wstrtime_s(u16 *out, size_t size) {
    char text[9];
    if (out && size) *out = 0;
    if (!out || !size) return failed(BAD_ARGUMENT);
    const int error = size < sizeof text ? failed(OUT_OF_RANGE) : _strtime_s(text, sizeof text);
    for (unsigned i = 0; !error && i < sizeof text; ++i) out[i] = (u8)text[i];
    return error;
}
typedef struct { int64_t seconds; u16 milliseconds; int16_t zone, summer, pad; } Moment;
CRT int _ftime64_s(Moment *out) {
    enum { TICKS_PER_SECOND = 10000000, TICKS_PER_MILLISECOND = 10000, ZONE_WORDS = 43 };
    if (!out) return failed(BAD_ARGUMENT);
    u32 now[2], zone[ZONE_WORDS], quotient, rest;
    GetSystemTimeAsFileTime(now);
    // The upper half is far below the divisor, so the quotient has 64 bits at most.
    const u32 upper = now[1] / TICKS_PER_SECOND;
    __asm__("divl %4" : "=a"(quotient), "=d"(rest) : "a"(now[0]), "d"(now[1] % TICKS_PER_SECOND), "r"((u32)TICKS_PER_SECOND));
    const u32 state = GetTimeZoneInformation(zone);
    *out = (Moment){(int64_t)((uint64_t)upper << 32 | quotient) - 11644473600ll, (u16)(rest / TICKS_PER_MILLISECOND),
                    state == UINT32_MAX ? 0 : (int16_t)(int)zone[0], state == 2, 0};
    return 0;
}
// msvcrt.dll keeps times of 32 bits.
typedef struct { int seconds; u16 milliseconds; int16_t zone, summer; } Moment32;
CRT void _ftime(Moment32 *out) {
    Moment now;
    if (!_ftime64_s(out ? &now : NULL)) *out = (Moment32){(int)now.seconds, now.milliseconds, now.zone, now.summer};
}
CRT char *ctime(const int *seconds) {
    static char text[TIME_TEXT];
    const int64_t wide = seconds ? *seconds : -1;
    return _ctime64_s(text, sizeof text, &wide) ? NULL : text;
}

// Mathematics
CRT float roundf(float x) { return (float)round(x); }
// The end of a function of the static math library: reports a result outside
// the domain or the range and gives the control word of the FPU back.
CRT double _except1(int flags, int function, double argument, double result, u32 control, u32 unused) {
    (void)flags, (void)function, (void)argument, (void)unused;
    enum { ALWAYS_SET = 0x40 }; // in every control word that comes from the FPU
    if (result != result) *_errno() = OUT_OF_DOMAIN;
    else if (!result || result - result != 0) *_errno() = OUT_OF_RANGE;
    if (control & ALWAYS_SET && control <= 0xffff) {
        const u16 word = (u16)control;
        __asm__ volatile("fldcw %0" : : "m"(word));
    }
    return result;
}
