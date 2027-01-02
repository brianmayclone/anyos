// SPDX-License-Identifier: MIT
// Win32 and Win64 string and CRT startup helpers. All pointers refer to PE user memory.
#include <stdint.h>
#include <stddef.h>

#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
typedef uint16_t Unit;
#ifdef _M_IX86
#include "win32/runtime.h"
Unit *__stdcall GetCommandLineW(void);
unsigned char *__stdcall GetCommandLineA(void);
int *_errno(void);
unsigned __stdcall GetFileAttributesA(const char *);
unsigned __stdcall GetFileAttributesW(const Unit *);
void *__stdcall CoTaskMemAlloc(uint32_t);
#define API(name, n) WIN(name, n)
#else
#define API(name, n) EXPORT
IMPORT void *CoTaskMemAlloc(size_t);
IMPORT void SetLastError(unsigned);
IMPORT Unit *GetCommandLineW(void);
IMPORT unsigned char *GetCommandLineA(void);
IMPORT int *_errno(void);
IMPORT unsigned GetFileAttributesA(const char *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
#endif

// CRT write checks use the DOS read-only flag only for regular files.
static int check_access(const void *path, int mode, int wide) {
    if (!path || (mode & ~6)) {
        *_errno() = 22;
        return -1;
    }
    unsigned attrs = wide ? GetFileAttributesW(path) : GetFileAttributesA(path);
    if (attrs == UINT32_MAX) {
        *_errno() = 2;
        return -1;
    }
    if ((mode & 2) && (attrs & 1) && !(attrs & 16)) {
        *_errno() = 13;
        return -1;
    }
    return 0;
}
EXPORT int _access(const char *path, int mode) { return check_access(path, mode, 0); }
EXPORT int _waccess(const Unit *path, int mode) { return check_access(path, mode, 1); }

#ifdef _M_IX86
unsigned __stdcall GetEnvironmentVariableW(const Unit *, Unit *, unsigned);
unsigned __stdcall GetLastError(void);
#else
IMPORT unsigned GetEnvironmentVariableW(const Unit *, Unit *, unsigned);
IMPORT unsigned GetLastError(void);
#endif
void *malloc(size_t);
void free(void *);

EXPORT int _wdupenv_s(Unit **out, size_t *length, const Unit *name) {
    if (out)
        *out = NULL;
    if (length)
        *length = 0;
    if (!out || !name)
        return *_errno() = 22;
    // The WXE store distinguishes an absent variable (error 203) from
    // an empty one (one unit for the terminator). Retry a growing value.
    unsigned need = GetEnvironmentVariableW(name, NULL, 0);
    for (unsigned attempt = 0; need && attempt < 8; ++attempt) {
        if (need > SIZE_MAX / sizeof(Unit))
            return *_errno() = 12;
        Unit *value = malloc((size_t)need * sizeof(Unit));
        if (!value)
            return *_errno() = 12;
        unsigned written = GetEnvironmentVariableW(name, value, need);
        if (!written && GetLastError() == 203) {
            free(value);
            return 0;
        }
        if (written < need) {
            value[written] = 0;
            *out = value;
            if (length)
                *length = (size_t)written + 1;
            return 0;
        }
        free(value);
        need = written;
    }
    return need ? (*_errno() = 34) : 0;
}

typedef struct { Unit from, to; } CaseMap;
static Unit mapped_case(Unit c, const CaseMap *table, size_t hi) {
    size_t lo = 0;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (table[mid].from < c)
            lo = mid + 1;
        else if (table[mid].from > c)
            hi = mid;
        else
            return table[mid].to;
    }
    return c;
}

Unit wxe_uppercase(Unit c) {
    if (c < 128)
        return c >= 'a' && c <= 'z' ? c - 32 : c;
    static const CaseMap table[] = {
#include "uppercase.inc"
    };
    return mapped_case(c, table, sizeof table / sizeof *table);
}

static Unit lowercase(Unit c) {
    if (c < 128)
        return c >= 'A' && c <= 'Z' ? c + 32 : c;
    static const CaseMap table[] = {
#include "lowercase.inc"
    };
    return mapped_case(c, table, sizeof table / sizeof *table);
}

static int checked_case(Unit *text, size_t cap, int upper) {
    if (!text || !cap)
        return (*_errno() = 22);
    size_t n = 0;
    while (n < cap && text[n])
        ++n;
    if (n == cap) {
        text[0] = 0;
        return (*_errno() = 34);
    }
    for (size_t i = 0; i < n; ++i)
        text[i] = upper ? wxe_uppercase(text[i]) : lowercase(text[i]);
    return 0;
}

EXPORT int _wcsupr_s(Unit *text, size_t cap) { return checked_case(text, cap, 1); }
#ifndef _M_IX86
EXPORT Unit *wcsstr(const Unit *text, const Unit *part) {
    if (!*part)
        return (Unit *)text;
    for (; *text; ++text) {
        size_t i = 0;
        while (part[i] && text[i] == part[i])
            ++i;
        if (!part[i])
            return (Unit *)text;
    }
    return NULL;
}
EXPORT Unit *_wcslwr(Unit *text) {
    return checked_case(text, SIZE_MAX, 0) ? NULL : text;
}
#endif
EXPORT int _wcslwr_s(Unit *text, size_t cap) { return checked_case(text, cap, 0); }

#ifndef _M_IX86
EXPORT Unit RtlUpcaseUnicodeChar(Unit c) { return wxe_uppercase(c); }
#endif

enum { LESS = 1, EQUAL = 2, GREATER = 3 };
enum { IGNORE_CASE = 1 };
enum { INVALID_PARAMETER = 87, INVALID_FLAGS = 1004 };

// Negative counts use the terminating NUL. For counted strings an embedded
// NUL is data and a zero count must not access the buffer at all.
enum { IGNORE_KANA = 0x10000, IGNORE_WIDTH = 0x20000 };
// Hiragana and katakana, full and half width forms compare equal on request.
static Unit same_script(Unit c, unsigned flags) {
    static const Unit half[] = u"\u30fb\u30f2\u30a1\u30a3\u30a5\u30a7\u30a9\u30e3\u30e5\u30e7\u30c3\u30fc"
        u"\u30a2\u30a4\u30a6\u30a8\u30aa\u30ab\u30ad\u30af\u30b1\u30b3\u30b5\u30b7\u30b9\u30bb\u30bd\u30bf\u30c1\u30c4"
        u"\u30c6\u30c8\u30ca\u30cb\u30cc\u30cd\u30ce\u30cf\u30d2\u30d5\u30d8\u30db\u30de\u30df\u30e0\u30e1\u30e2\u30e4"
        u"\u30e6\u30e8\u30e9\u30ea\u30eb\u30ec\u30ed\u30ef\u30f3\u309b\u309c";
    if (flags & IGNORE_WIDTH) {
        if (c >= 0xff01 && c <= 0xff5e) c -= 0xfee0;
        else if (c == 0x3000) c = ' ';
        else if (c >= 0xff65 && c <= 0xff9f) c = half[c - 0xff65];
    }
    return flags & IGNORE_KANA && c >= 0x30a1 && c <= 0x30f6 ? c - 0x60 : c;
}
static int compare(const Unit *a, int na, const Unit *b, int nb, int fold, int linguistic) {
    if (!a || !b) {
        SetLastError(INVALID_PARAMETER);
        return 0;
    }
    int secondary = EQUAL;
    for (;;) {
        int enda = !na || (na < 0 && !*a);
        int endb = !nb || (nb < 0 && !*b);
        if (enda || endb)
            return enda == endb ? secondary : enda ? LESS : GREATER;
        Unit x = same_script(*a++, linguistic), y = same_script(*b++, linguistic);
        if (na > 0) na--;
        if (nb > 0) nb--;
        if (x == y) continue;
        Unit ax = fold || linguistic ? wxe_uppercase(x) : x;
        Unit by = fold || linguistic ? wxe_uppercase(y) : y;
        if (ax != by)
            return ax < by ? LESS : GREATER;
        // Case is a tie-breaker after the primary comparison. Lowercase
        // precedes uppercase in the default locale.
        if (!fold && secondary == EQUAL)
            secondary = x == ax ? GREATER : y == by ? LESS : x < y ? LESS : GREATER;
    }
}

API(CompareStringOrdinal, 20) int CompareStringOrdinal(const Unit *a, int na, const Unit *b, int nb, int fold) {
    if (na < -1 || nb < -1 || (unsigned)fold > 1) {
        SetLastError(INVALID_PARAMETER);
        return 0;
    }
    return compare(a, na, b, nb, fold, 0);
}

#ifdef _M_IX86
unsigned __stdcall LocaleNameToLCID(const Unit *, unsigned);
#else
unsigned LocaleNameToLCID(const Unit *, unsigned);
#endif
// All known locales share one order. Reject unknown locales and unsupported
// collation options explicitly.
API(CompareStringEx, 36) int CompareStringEx(const Unit *locale, unsigned flags, const Unit *a, int na,
                           const Unit *b, int nb, const void *version,
                           const void *reserved, intptr_t param) {
    // Linguistic case folding differs from the file system's only for Turkic
    // and a few other scripts, for which there are no locales here.
    enum { LINGUISTIC_IGNORE_CASE = 0x10, STRING_SORT = 0x1000, LINGUISTIC_CASING = 0x08000000 };
    if (version || reserved || param || (locale && *locale && !LocaleNameToLCID(locale, 0x08000000))) {
        SetLastError(INVALID_PARAMETER);
        return 0;
    }
    if (flags & ~(IGNORE_CASE | LINGUISTIC_IGNORE_CASE | STRING_SORT | LINGUISTIC_CASING | IGNORE_KANA | IGNORE_WIDTH)) {
        SetLastError(INVALID_FLAGS);
        return 0;
    }
    return compare(a, na, b, nb, flags & (IGNORE_CASE | LINGUISTIC_IGNORE_CASE) ? IGNORE_CASE : 0,
                   1 | (flags & (IGNORE_KANA | IGNORE_WIDTH)));
}

// Keep the LCID and locale-name APIs on the same comparison path on
// both PE architectures. Unknown LCIDs are rejected.
#ifdef _M_IX86
int __stdcall LCIDToLocaleName(unsigned, Unit *, int, unsigned);
#else
int LCIDToLocaleName(unsigned, Unit *, int, unsigned);
#endif
API(CompareStringW, 24) int CompareStringW(unsigned locale, unsigned flags,
                                         const Unit *a, int na, const Unit *b, int nb) {
    // The upper half selects one of the sort orders of a language.
    // The default selectors are always valid. All supported locales use
    // the same order, so resolving the user's registry choice adds no information.
    unsigned language = locale & 0xffff;
    if (language && language != 0x400 && language != 0x800 &&
        !LCIDToLocaleName(language, NULL, 0, 0x08000000)) {
        SetLastError(INVALID_PARAMETER);
        return 0;
    }
    return CompareStringEx(NULL, flags, a, na, b, nb, NULL, NULL, 0);
}

#ifdef _M_IX86
int __stdcall MultiByteToWideChar(unsigned, unsigned, const char *, int, Unit *, int);
#else
IMPORT int MultiByteToWideChar(unsigned, unsigned, const char *, int, Unit *, int);
#endif

API(CompareStringA, 24) int
    CompareStringA(unsigned locale, unsigned flags, const char *a, int na, const char *b, int nb) {
    if (!a || !b || na < -1 || nb < -1) {
        SetLastError(87);
        return 0;
    }
    int x = na ? MultiByteToWideChar(0, 0, a, na, NULL, 0) : 0;
    int y = nb ? MultiByteToWideChar(0, 0, b, nb, NULL, 0) : 0;
    if ((na && !x) || (nb && !y))
        return 0;
    size_t units = (size_t)x + y;
    if (units > SIZE_MAX / 2) {
        SetLastError(8);
        return 0;
    }
    Unit local[256], *buf = units > 256 ? malloc(units * 2) : local;
    if (!buf) {
        SetLastError(8);
        return 0;
    }
    int result = 0;
    if ((!na || MultiByteToWideChar(0, 0, a, na, buf, x)) &&
        (!nb || MultiByteToWideChar(0, 0, b, nb, buf + x, y)))
        result = CompareStringW(locale, flags, buf, x - (na < 0), buf + x, y - (nb < 0));
    if (buf != local)
        free(buf);
    return result;
}

// lstrcmp variants return the sign of the locale comparison rather
// than the CSTR_* constants exposed by CompareString.
static int compare_wide(const Unit *a, const Unit *b, unsigned flags) {
    // The lstrcmp family accepts absent strings and orders them before
    // even an empty string. CompareStringW itself rejects null buffers.
    if (!a || !b) return (a != NULL) - (b != NULL);
    return CompareStringW(0x400, flags, a, -1, b, -1) - EQUAL;
}
API(lstrcmpW, 8) int lstrcmpW(const Unit *a, const Unit *b) {
    return compare_wide(a, b, 0);
}
API(lstrcmpiW, 8) int lstrcmpiW(const Unit *a, const Unit *b) {
    return compare_wide(a, b, IGNORE_CASE);
}
#ifdef _M_IX86
API(StrCmpIW, 8) int StrCmpIW(const Unit *a, const Unit *b) {
    return lstrcmpiW(a, b);
}
API(StrCmpW, 8) int StrCmpW(const Unit *a, const Unit *b) {
    return lstrcmpW(a, b);
}
static int compare_prefix(const Unit *a, const Unit *b, int limit, unsigned flags) {
    if (!limit) return 0;
    if (limit < 0 || !a || !b) return compare_wide(a, b, flags);
    int na = 0, nb = 0;
    while (na < limit && a[na]) ++na;
    while (nb < limit && b[nb]) ++nb;
    return CompareStringW(0x400, flags, a, na, b, nb) - EQUAL;
}
API(StrCmpNW, 12) int StrCmpNW(const Unit *a, const Unit *b, int limit) {
    return compare_prefix(a, b, limit, 0);
}
API(StrCmpNIW, 12) int StrCmpNIW(const Unit *a, const Unit *b, int limit) {
    return compare_prefix(a, b, limit, IGNORE_CASE);
}
#endif
API(lstrcmpiA, 8) int lstrcmpiA(const char *a, const char *b) {
    return CompareStringA(0x400, 1, a, -1, b, -1) - EQUAL;
}
API(lstrcmpA, 8) int lstrcmpA(const char *a, const char *b) {
    return CompareStringA(0x400, 0, a, -1, b, -1) - EQUAL;
}

API(StringFromGUID2, 12) int StringFromGUID2(const uint8_t *guid, Unit *out, int capacity) {
    if (!guid || !out || capacity < 39)
        return 0;
    static const char hex[] = "0123456789ABCDEF";
    static const uint8_t order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    *out++ = '{';
    for (unsigned i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10) *out++ = '-';
        uint8_t b = guid[order[i]];
        *out++ = hex[b >> 4];
        *out++ = hex[b & 15];
    }
    *out++ = '}';
    *out = 0;
    return 39;
}

// The caller owns the UTF-16 copy and releases it with CoTaskMemFree.
API(SHStrDupW, 8) uint32_t SHStrDupW(const Unit *src, Unit **out) {
    if (!out)
        return 0x80070057;
    *out = NULL;
    if (!src)
        return 0x80070057;
    size_t units = 1;
    while (src[units - 1]) {
        if (units == SIZE_MAX / sizeof(Unit))
            return 0x8007000e;
        ++units;
    }
    Unit *copy = CoTaskMemAlloc(units * sizeof(Unit));
    if (!copy)
        return 0x8007000e;
    __builtin_memcpy(copy, src, units * sizeof(Unit));
    *out = copy;
    return 0;
}

API(StringFromCLSID, 8) uint32_t StringFromCLSID(const uint8_t *guid, Unit **out) {
    if (!out)
        return 0x80070057;
    *out = NULL;
    if (!guid)
        return 0x80070057;
#ifdef _M_IX86
    Unit *text = CoTaskMemAlloc(39 * sizeof(Unit));
#else
    // The WXE64 task allocator uses the process heap.
    Unit *text = HeapAlloc(GetProcessHeap(), 0, 39 * sizeof(Unit));
#endif
    if (!text)
        return 0x8007000e;
    StringFromGUID2(guid, text, 39);
    *out = text;
    return 0;
}

API(StringFromIID, 8) uint32_t StringFromIID(const uint8_t *guid, Unit **out) {
    return StringFromCLSID(guid, out);
}

EXPORT size_t strnlen(const char *s, size_t max) {
    size_t i = 0;
    while (i < max && s[i]) i++;
    return i;
}

// Count elements, including when a caller supplies a byte rather than
// a wide string. Preserve the final slot for the required NUL.
static int copy_bounded(void *out, size_t cap, const void *src, size_t count, int wide) {
    if (!out && !cap && !count)
        return 0;
    if (!out || !cap)
        return *_errno() = 22;
    if (!src && count) {
        if (wide) *(Unit *)out = 0;
        else *(char *)out = 0;
        return *_errno() = 22;
    }
    size_t i = 0;
    while (i < count && (wide ? ((const Unit *)src)[i] : ((const char *)src)[i])) {
        if (i == cap - 1) {
            size_t end = count == SIZE_MAX ? i : 0;
            if (wide) ((Unit *)out)[end] = 0;
            else ((char *)out)[end] = 0;
            if (count == SIZE_MAX) return 80; // STRUNCATE
            return *_errno() = 34; // ERANGE
        }
        if (wide) ((Unit *)out)[i] = ((const Unit *)src)[i];
        else ((char *)out)[i] = ((const char *)src)[i];
        i++;
    }
    if (wide) ((Unit *)out)[i] = 0;
    else ((char *)out)[i] = 0;
    return 0;
}

EXPORT int wcsncpy_s(Unit *out, size_t cap, const Unit *src, size_t count) {
    return copy_bounded(out, cap, src, count, 1);
}

EXPORT int strncpy_s(char *out, size_t cap, const char *src, size_t count) {
    return copy_bounded(out, cap, src, count, 0);
}

// A failed append clears the entire destination (unless _TRUNCATE
// explicitly requests a prefix), not just the suffix passed to copy_bounded.
static int append_bounded(void *out, size_t cap, const void *src, size_t count, int wide) {
    if (!out && !cap && !count)
        return 0;
    if (!out || !cap)
        return *_errno() = 22;
    size_t i = 0;
    while (i < cap && (wide ? ((const Unit *)out)[i] : ((const char *)out)[i])) i++;
    int result = 22;
    if (i < cap) {
        void *suffix = wide ? (void *)((Unit *)out + i) : (void *)((char *)out + i);
        result = copy_bounded(suffix, cap - i, src, count, wide);
        if (!result || result == 80) return result;
    }
    if (wide) *(Unit *)out = 0;
    else *(char *)out = 0;
    return *_errno() = result;
}

EXPORT int strncat_s(char *out, size_t cap, const char *src, size_t count) {
    return append_bounded(out, cap, src, count, 0);
}
EXPORT int wcsncat_s(Unit *out, size_t cap, const Unit *src, size_t count) {
    return append_bounded(out, cap, src, count, 1);
}

#ifndef _M_IX86
// The CRT slot is writable, even to NULL. Initialise it only once and keep
// the loader's command line independent of later assignments to the slot.
EXPORT unsigned char **__p__acmdln(void) {
    static unsigned char pending;
    static unsigned char *line = &pending;
    unsigned char *expected = &pending;
    if (__atomic_load_n(&line, __ATOMIC_ACQUIRE) == expected)
        __atomic_compare_exchange_n(&line, &expected, GetCommandLineA(), 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
    return &line;
}
#endif

// WinMain receives the original argument text after the executable name.
// Retain the caller's quoting and whitespace inside the argument tail.
#define WINMAIN_TAIL(name, unit, get) \
    EXPORT unit *name(void) { \
        unit *p = get(); \
        int quoted = 0; \
        while (*p && (quoted || *p > ' ')) { \
            if (*p == '"') quoted = !quoted; \
            p++; \
        } \
        while (*p && *p <= ' ') p++; \
        return p; \
    }
WINMAIN_TAIL(_get_narrow_winmain_command_line, unsigned char, GetCommandLineA)
WINMAIN_TAIL(_get_wide_winmain_command_line, Unit, GetCommandLineW)

// The C locale uses the ASCII classification ranges. Preserve EOF.
EXPORT int islower(int ch) { return (unsigned)ch - 'a' < 26; }
EXPORT int isupper(int ch) { return (unsigned)ch - 'A' < 26; }
EXPORT int tolower(int ch) { return isupper(ch) ? ch + 32 : ch; }
EXPORT int toupper(int ch) { return islower(ch) ? ch - 32 : ch; }
EXPORT int isalpha(int ch) { return islower(ch) || isupper(ch); }
EXPORT int isdigit(int ch) { return (unsigned)ch - '0' < 10; }
EXPORT int isalnum(int ch) { return isalpha(ch) || isdigit(ch); }
EXPORT int isxdigit(int ch) { return isdigit(ch) || (unsigned)tolower(ch) - 'a' < 6; }
#ifndef _M_IX86
EXPORT int isblank(int ch) { return ch == ' ' || ch == 9; }
#endif
EXPORT int isspace(int ch) { return ch == ' ' || (unsigned)ch - 9 < 5; }
EXPORT int isprint(int ch) { return (unsigned)ch - 32 < 95; }
EXPORT int isgraph(int ch) { return (unsigned)ch - 33 < 94; }
EXPORT int iscntrl(int ch) { return (unsigned)ch < 32 || ch == 127; }
EXPORT int ispunct(int ch) { return isprint(ch) && !isalnum(ch) && ch != ' '; }
EXPORT Unit towlower(Unit ch) { return (Unit)tolower(ch); }
EXPORT Unit towupper(Unit ch) { return (Unit)toupper(ch); }
EXPORT int iswspace(Unit ch) { return isspace(ch); }
EXPORT int iswalpha(Unit ch) { return isalpha(ch); }
EXPORT int iswalnum(Unit ch) { return isalnum(ch); }
EXPORT int iswdigit(Unit ch) { return isdigit(ch); }
EXPORT int iswxdigit(Unit ch) { return isxdigit(ch); }

static int delimiter(Unit ch, const Unit *set) {
    while (*set)
        if (*set++ == ch)
            return 1;
    return 0;
}
EXPORT Unit *wcstok_s(Unit *text, const Unit *sep, Unit **cursor) {
    if (!sep || !cursor || (!text && !*cursor)) {
        *_errno() = 22;
        return NULL;
    }
    if (!text)
        text = *cursor;
    while (*text && delimiter(*text, sep))
        text++;
    Unit *first = text;
    while (*text && !delimiter(*text, sep))
        text++;
    if (*text)
        *text++ = 0;
    *cursor = text;
    return *first ? first : NULL;
}
EXPORT int wcsncmp(const Unit *a, const Unit *b, size_t n) {
    while (n && *a && *a == *b) {
        a++;
        b++;
        n--;
    }
    return n ? (int)*a - (int)*b : 0;
}
EXPORT int wmemcpy_s(Unit *dst, size_t cap, const Unit *src, size_t count) {
    if (!count)
        return 0;
    if (!dst || cap > SIZE_MAX / sizeof *dst)
        return *_errno() = 22;
    if (!src || cap < count) {
        for (size_t i = 0; i < cap; ++i)
            dst[i] = 0;
        return *_errno() = src ? 34 : 22;
    }
    for (size_t i = 0; i < count; ++i)
        dst[i] = src[i];
    return 0;
}

static size_t string_span(const char *text, const char *set, int accept) {
    uint32_t mask[8] = {0};
    for (const uint8_t *p = (const uint8_t *)set; *p; ++p)
        mask[*p >> 5] |= 1u << (*p & 31);
    size_t i = 0;
    while (text[i]) {
        unsigned c = (uint8_t)text[i];
        if (!!(mask[c >> 5] & (1u << (c & 31))) != accept)
            break;
        ++i;
    }
    return i;
}
EXPORT size_t wcscspn(const Unit *text, const Unit *reject) {
    size_t i = 0;
    for (; text[i]; ++i) {
        for (const Unit *r = reject; *r; ++r)
            if (text[i] == *r)
                return i;
    }
    return i;
}
EXPORT size_t wcsspn(const Unit *text, const Unit *accept) {
    size_t i = 0;
    for (; text[i]; ++i) {
        const Unit *a = accept;
        while (*a && *a != text[i]) ++a;
        if (!*a) break;
    }
    return i;
}
// The case of the C locale changes ASCII letters only.
EXPORT int _strlwr_s(char *text, size_t cap) {
    size_t n = 0;
    while (text && n < cap && text[n]) ++n;
    if (!text || n == cap) {
        if (text && cap) text[0] = 0;
        return *_errno() = 22;
    }
    while (n--)
        if (text[n] >= 'A' && text[n] <= 'Z') text[n] += 32;
    return 0;
}
// An odd last byte is left out.
EXPORT void _swab(char *from, char *to, int bytes) {
    if (!from || !to || bytes < 0) {
        *_errno() = 22;
        return;
    }
    for (; bytes > 1; bytes -= 2, from += 2, to += 2) {
        char first = from[0];
        to[0] = from[1];
        to[1] = first;
    }
}
EXPORT size_t strcspn(const char *text, const char *reject) {
    return string_span(text, reject, 0);
}
EXPORT size_t strspn(const char *text, const char *accept) {
    return string_span(text, accept, 1);
}

// Drive contributes the letter only, directory keeps its existing separator,
// and extension may be supplied with or without a leading dot.
EXPORT int _wmakepath_s(Unit *out, size_t cap, const Unit *drive, const Unit *dir,
                        const Unit *name, const Unit *ext) {
    if (!out || !cap)
        return *_errno() = 22;
    size_t n = 0;
    const Unit *parts[] = {dir, name, ext};
    if (drive && *drive) {
        if (cap < 3)
            goto range;
        out[n++] = drive[0];
        out[n++] = ':';
    }
    for (unsigned i = 0; i < 3; ++i) {
        const Unit *p = parts[i];
        if (!p || !*p)
            continue;
        if (i == 2 && *p != '.') {
            if (n >= cap - 1)
                goto range;
            out[n++] = '.';
        }
        while (*p) {
            if (n >= cap - 1)
                goto range;
            out[n++] = *p++;
        }
        if (i == 0 && out[n - 1] != '/' && out[n - 1] != '\\') {
            if (n >= cap - 1)
                goto range;
            out[n++] = '\\';
        }
    }
    out[n] = 0;
    return 0;
range:
    *out = 0;
    return *_errno() = 34;
}

// Each capacity includes the terminator and counts elements of the caller's type.
static Unit path_unit(const void *path, size_t i, size_t width) {
    return width == 1 ? ((const uint8_t *)path)[i] : ((const Unit *)path)[i];
}

static int split_checked(const void *path, size_t width, void **out, const size_t *cap) {
    int error = 22;
    for (unsigned i = 0; i < 4; ++i)
        if (!!out[i] != !!cap[i])
            goto fail;
    if (!path)
        goto fail;

    size_t start = path_unit(path, 0, width) && path_unit(path, 1, width) == ':' ? 2 : 0;
    size_t file = start, dot = SIZE_MAX, end = start;
    for (;; ++end) {
        Unit c = path_unit(path, end, width);
        if (!c) break;
        if (c == '/' || c == '\\') {
            file = end + 1;
            dot = SIZE_MAX;
        } else if (c == '.') {
            dot = end;
        }
    }
    size_t part[] = {0, start, file, dot == SIZE_MAX ? end : dot, end};
    for (unsigned i = 0; i < 4; ++i)
        if (out[i] && part[i + 1] - part[i] >= cap[i]) {
            error = 34;
            goto fail;
        }
    for (unsigned i = 0; i < 4; ++i) {
        if (!out[i])
            continue;
        size_t bytes = (part[i + 1] - part[i]) * width;
        uint8_t *dst = out[i];
        const uint8_t *src = (const uint8_t *)path + part[i] * width;
        for (size_t j = 0; j < bytes; ++j)
            dst[j] = src[j];
        for (size_t j = 0; j < width; ++j)
            dst[bytes + j] = 0;
    }
    return 0;
fail:
    for (unsigned i = 0; i < 4; ++i)
        if (out[i] && cap[i])
            for (size_t j = 0; j < width; ++j)
                ((uint8_t *)out[i])[j] = 0;
    return *_errno() = error;
}

EXPORT int _wsplitpath_s(const Unit *path, Unit *drive, size_t drive_n,
                         Unit *dir, size_t dir_n, Unit *name, size_t name_n,
                         Unit *ext, size_t ext_n) {
    void *out[] = {drive, dir, name, ext};
    size_t cap[] = {drive_n, dir_n, name_n, ext_n};
    return split_checked(path, sizeof *path, out, cap);
}

EXPORT int _splitpath_s(const char *path, char *drive, size_t drive_n,
                         char *dir, size_t dir_n, char *name, size_t name_n,
                         char *ext, size_t ext_n) {
    void *out[] = {drive, dir, name, ext};
    size_t cap[] = {drive_n, dir_n, name_n, ext_n};
    return split_checked(path, sizeof *path, out, cap);
}

EXPORT size_t wcsnlen(const Unit *s, size_t max) {
    size_t i = 0;
    while (i < max && s[i]) i++;
    return i;
}
EXPORT int _wcsnicmp(const Unit *a, const Unit *b, size_t count) {
    while (count--) {
        Unit x = wxe_uppercase(*a++), y = wxe_uppercase(*b++);
        if (x != y || !x) return (int)x - y;
    }
    return 0;
}
#ifdef _M_IX86
EXPORT int _wcsicmp(const Unit *a, const Unit *b) {
    return _wcsnicmp(a, b, SIZE_MAX);
}
#endif
EXPORT int _strnicmp(const char *a, const char *b, size_t count) {
    while (count--) {
        unsigned x = (uint8_t)*a++, y = (uint8_t)*b++;
        if (x >= 'a' && x <= 'z') x -= 32;
        if (y >= 'a' && y <= 'z') y -= 32;
        if (x != y || !x) return (int)x - (int)y;
    }
    return 0;
}
// WXE currently exposes only the C locale.
EXPORT int _strnicmp_l(const char *a, const char *b, size_t count, const void *locale) {
    (void)locale;
    return _strnicmp(a, b, count);
}
EXPORT int _stricmp(const char *a, const char *b) {
    return _strnicmp(a, b, SIZE_MAX);
}
EXPORT int strcat_s(char *out, size_t cap, const char *src) {
    return append_bounded(out, cap, src, SIZE_MAX-1, 0);
}
#ifdef _M_IX86
EXPORT int wcscat_s(Unit *out, size_t cap, const Unit *src) {
    return append_bounded(out, cap, src, SIZE_MAX-1, 1);
}
#endif
EXPORT int strcpy_s(char *out, size_t cap, const char *src) {
    return copy_bounded(out, cap, src, SIZE_MAX-1, 0);
}
#ifdef _M_IX86
EXPORT int wcscpy_s(Unit *out, size_t cap, const Unit *src) {
    return copy_bounded(out, cap, src, SIZE_MAX-1, 1);
}
#endif

#ifdef _M_X64
// Win64 CRT controls SSE2 only. Preserve pending status, the denormal
// operand mask and the x87 control word, even when changing all masks.
EXPORT int _controlfp_s(uint32_t *out, uint32_t value, uint32_t mask) {
    static const uint32_t em[6] = {0x10, 0x80000, 8, 4, 2, 1};
    if (mask & ~0x0308031fu) return *_errno() = 22;
    uint32_t mx;
    __asm__ volatile("stmxcsr %0" : "=m"(mx));
    uint32_t flags = (mx >> 5) & 0x300;
    for (unsigned i = 0; i < 6; ++i)
        if (mx & (128u << i)) flags |= em[i];
    if (mx & 0x8000) flags |= (mx & 64) ? 0x1000000 : 0x2000000;
    else if (mx & 64) flags |= 0x3000000;
    mask &= ~0x80000u;
    if (mask) {
        flags = (flags & ~mask) | (value & mask);
        mx = (mx & ~0xffc0u) | ((flags & 0x300) << 5);
        for (unsigned i = 0; i < 6; ++i)
            if (flags & em[i]) mx |= 128u << i;
        uint32_t dn = flags >> 24;
        if (dn == 1 || dn == 2) mx |= 0x8000;
        if (dn == 1 || dn == 3) mx |= 0x40;
        __asm__ volatile("ldmxcsr %0" : : "m"(mx));
    }
    if (out) *out = flags;
    return 0;
}
#endif

static uint32_t fp_status(int clear) {
    static const uint32_t em[6] = {0x10, 0x80000, 8, 4, 2, 1};
    uint16_t sw;
    uint32_t mx;
    __asm__ volatile("fnstsw %0" : "=am"(sw));
    __asm__ volatile("stmxcsr %0" : "=m"(mx));
    uint32_t status = 0;
    for (unsigned i = 0; i < 6; i++)
        if ((sw | mx) & (1u << i))
            status |= em[i];
    if (sw & 64)
        status |= (sw & 512) ? 0x20000 : 0x40000;
    if (clear) {
        mx &= ~63u;
        __asm__ volatile("fnclex; ldmxcsr %0" ::"m"(mx));
    }
    return status;
}
EXPORT uint32_t _clearfp(void) { return fp_status(1); }
EXPORT uint32_t _statusfp(void) { return fp_status(0); }

// C-locale error text. Lookup returns a stable, read-only message. The
// secure variant copies at most capacity-1 bytes, including on truncation.
// Legacy MSVCRT exposes the table itself as data. UCRT uses accessors
// returning the same stable addresses.
// The PE32 loader expects exported data slots in writable sections.
// The message strings themselves stay read-only on both architectures.
#ifdef _M_IX86
#define ERROR_SLOT
#else
#define ERROR_SLOT const
#endif
EXPORT const char *ERROR_SLOT _sys_errlist[] = {
    [0] = "No error", [1] = "Operation not permitted", [2] = "No such file or directory",
    [3] = "No such process", [4] = "Interrupted function call", [5] = "Input/output error",
    [6] = "No such device or address", [7] = "Arg list too long", [8] = "Exec format error",
    [9] = "Bad file descriptor", [10] = "No child processes", [11] = "Resource temporarily unavailable",
    [12] = "Not enough space", [13] = "Permission denied", [14] = "Bad address",
    [16] = "Device or resource busy", [17] = "File exists", [18] = "Improper link",
    [19] = "No such device", [20] = "Not a directory", [21] = "Is a directory",
    [22] = "Invalid argument", [23] = "Too many open files in system", [24] = "Too many open files",
    [25] = "Inappropriate I/O control operation", [27] = "File too large", [28] = "No space left on device",
    [29] = "Invalid seek", [30] = "Read-only file system", [31] = "Too many links",
    [32] = "Broken pipe", [33] = "Domain error", [34] = "Result too large",
    [36] = "Resource deadlock avoided", [38] = "Filename too long", [39] = "No locks available",
    [40] = "Function not implemented", [41] = "Directory not empty", [42] = "Illegal byte sequence",
    [80] = "Result too large",
    [15] = "Unknown error",
    [26] = "Unknown error",
    [35] = "Unknown error",
    [37] = "Unknown error",
    [43] = "Unknown error",
    [44] = "Unknown error",
    [45] = "Unknown error",
    [46] = "Unknown error",
    [47] = "Unknown error",
    [48] = "Unknown error",
    [49] = "Unknown error",
    [50] = "Unknown error",
    [51] = "Unknown error",
    [52] = "Unknown error",
    [53] = "Unknown error",
    [54] = "Unknown error",
    [55] = "Unknown error",
    [56] = "Unknown error",
    [57] = "Unknown error",
    [58] = "Unknown error",
    [59] = "Unknown error",
    [60] = "Unknown error",
    [61] = "Unknown error",
    [62] = "Unknown error",
    [63] = "Unknown error",
    [64] = "Unknown error",
    [65] = "Unknown error",
    [66] = "Unknown error",
    [67] = "Unknown error",
    [68] = "Unknown error",
    [69] = "Unknown error",
    [70] = "Unknown error",
    [71] = "Unknown error",
    [72] = "Unknown error",
    [73] = "Unknown error",
    [74] = "Unknown error",
    [75] = "Unknown error",
    [76] = "Unknown error",
    [77] = "Unknown error",
    [78] = "Unknown error",
    [79] = "Unknown error",
};
enum { ERROR_COUNT = sizeof _sys_errlist / sizeof *_sys_errlist };
EXPORT ERROR_SLOT int _sys_nerr = ERROR_COUNT;
#undef ERROR_SLOT
EXPORT const int *__sys_nerr(void) { return &_sys_nerr; }
EXPORT const char *const *__sys_errlist(void) { return _sys_errlist; }
static const char *error_message(int err) {
    return (unsigned)err < ERROR_COUNT ? _sys_errlist[err] : "Unknown error";
}
typedef char *ErrorText;
EXPORT ErrorText strerror(int err) { return (char *)error_message(err); }
EXPORT int strerror_s(char *out, size_t capacity, int err) {
    if (!out || !capacity)
        return *_errno() = 22;
    const char *s = error_message(err);
    size_t i = 0;
    while (i + 1 < capacity && s[i]) {
        out[i] = s[i];
        ++i;
    }
    out[i] = 0;
    return 0;
}

typedef int (__cdecl *Compare)(const void *, const void *);
static void swap_items(unsigned char *a, unsigned char *b, size_t width) {
    for (size_t i = 0; i < width; ++i) {
        unsigned char tmp = a[i];
        a[i] = b[i];
        b[i] = tmp;
    }
}
typedef int (__cdecl *CompareCtx)(void *, const void *, const void *);
typedef struct { Compare plain; CompareCtx contextual; void *ctx; } SortOrder;

static int compare_items(SortOrder order, const void *a, const void *b) {
    return order.plain ? order.plain(a, b) : order.contextual(order.ctx, a, b);
}

static void sift(unsigned char *p, size_t root, size_t n, size_t width, SortOrder order) {
    while (root < n / 2) {
        size_t child = 2 * root + 1;
        if (child + 1 < n && compare_items(order, p + child * width, p + (child + 1) * width) < 0)
            ++child;
        if (compare_items(order, p + root * width, p + child * width) >= 0)
            break;
        swap_items(p + root * width, p + child * width, width);
        root = child;
    }
}

// Bounded stack, including already ordered input or many duplicate keys.
// All comparisons run in the calling PE using that architecture's C ABI.
static void sort_items(void *base, size_t count, size_t width, SortOrder order) {
    if ((!order.plain && !order.contextual) || !width || (!base && count) || count > SIZE_MAX / width ||
        (count && (uintptr_t)base > UINTPTR_MAX - (count * width - 1))) {
        *_errno() = 22;
        return;
    }
    unsigned char *p = base;
    for (size_t i = count / 2; i > 0; --i)
        sift(p, i - 1, count, width, order);
    while (count > 1) {
        --count;
        swap_items(p, p + count * width, width);
        sift(p, 0, count, width, order);
    }
}

EXPORT void qsort(void *base, size_t count, size_t width, Compare cmp) {
    sort_items(base, count, width, (SortOrder){cmp, NULL, NULL});
}

EXPORT void *bsearch(const void *key, const void *base, size_t count, size_t width, Compare cmp) {
    if (!cmp || !width || (!base && count) || count > SIZE_MAX / width ||
        (count && (uintptr_t)base > UINTPTR_MAX - (count * width - 1))) {
        *_errno() = 22;
        return NULL;
    }
    const unsigned char *p = base;
    while (count) {
        size_t mid = count / 2;
        const unsigned char *item = p + mid * width;
        int order = cmp(key, item);
        if (!order) return (void *)item;
        if (order < 0) {
            count = mid;
        } else {
            p = item + width;
            count -= mid + 1;
        }
    }
    return NULL;
}

#ifndef _M_IX86
EXPORT void qsort_s(void *base, size_t count, size_t width, CompareCtx cmp, void *ctx) {
    sort_items(base, count, width, (SortOrder){NULL, cmp, ctx});
}

IMPORT int GetFileAttributesExW(const Unit *, unsigned, void *);

// Win64 CRT _stat64. WIN32_FILE_ATTRIBUTE_DATA uses DWORD alignment for
// FILETIME values and stores the length high word before the low word.
typedef struct {
    uint32_t drive;
    uint16_t ino, mode, links, uid, gid, reserved;
    uint32_t rdev, pad;
    int64_t size, accessed, modified, created;
} Stat64;
_Static_assert(sizeof(Stat64) == 56 && offsetof(Stat64, size) == 24, "_stat64 ABI");

static int64_t unix_seconds(const unsigned *words) {
    uint64_t ticks = ((uint64_t)words[1] << 32) | words[0];
    return ticks ? (int64_t)(ticks / 10000000) - INT64_C(11644473600) : 0;
}

EXPORT int _wstat64(const Unit *path, Stat64 *out) {
    if (!path || !out) {
        *_errno() = 22;
        return -1;
    }
    unsigned data[9];
    if (!GetFileAttributesExW(path, 0, data)) {
        *_errno() = GetLastError() == 5 ? 13 : 2;
        return -1;
    }
    int directory = (data[0] & 16) != 0;
    uint64_t size = ((uint64_t)data[7] << 32) | data[8];
    if (!directory && size > INT64_MAX) {
        *_errno() = 132; // EOVERFLOW
        return -1;
    }
    unsigned mode = directory ? 0x4000 | 0111 : 0x8000;
    if (!directory) {
        const Unit *extension = NULL;
        for (const Unit *p = path; *p; ++p)
            if (*p == '.') extension = p + 1;
        if (extension && (!_wcsnicmp(extension, L"exe", 4) || !_wcsnicmp(extension, L"com", 4) ||
                          !_wcsnicmp(extension, L"bat", 4) || !_wcsnicmp(extension, L"cmd", 4)))
            mode |= 0111;
    }
    mode |= 0444;
    if (directory || !(data[0] & 1)) mode |= 0222;
    int64_t modified = unix_seconds(data + 5);
    int64_t accessed = unix_seconds(data + 3);
    int64_t created = unix_seconds(data + 1);
    // WXE exposes a single DOS drive C (zero-based index 2).
    *out = (Stat64){2, 0, (uint16_t)mode, 1, 0, 0, 0, 2, 0,
                    directory ? 0 : (int64_t)size, accessed ? accessed : modified,
                    modified, created ? created : modified};
    return 0;
}
#endif

// Use the calling thread's LC_CTYPE, independent of the process ANSI page.
// Win64 wchar_t holds one UTF-16 unit, so mbtowc cannot return a surrogate pair.
#ifdef _M_IX86
int ___mb_cur_max_func(void);
#else
IMPORT int ___mb_cur_max_func(void);
#endif
// A byte converts only if it encodes one complete LC_CTYPE character.
// The C locale uses a single byte. UTF-8 only has ASCII single-byte units.
EXPORT Unit btowc(int byte) {
    if (byte == -1) return 0xffff;
    unsigned char c = (unsigned char)byte;
    return c < 128 || ___mb_cur_max_func() == 1 ? c : 0xffff;
}
EXPORT int wctob(Unit ch) {
    return ch < 128 || (ch <= 255 && ___mb_cur_max_func() == 1) ? (int)ch : -1;
}

EXPORT Unit wctype(const char *name) {
    static const struct { const char *name; Unit mask; } classes[] = {
        {"alnum", 0x107}, {"alpha", 0x103}, {"blank", 0x40}, {"cntrl", 0x20},
        {"digit", 4}, {"graph", 0x117}, {"lower", 2}, {"print", 0x157},
        {"punct", 0x10}, {"space", 8}, {"upper", 1}, {"xdigit", 0x80},
    };
    if (!name) return 0;
    for (unsigned i = 0; i < sizeof classes / sizeof classes[0]; i++) {
        const char *s = name, *t = classes[i].name;
        while (*s && *s == *t) { ++s; ++t; }
        if (*s == *t) return classes[i].mask;
    }
    return 0;
}

static int invalid_sequence(void) {
    *_errno() = 42; // EILSEQ
    return -1;
}

EXPORT int mbtowc(Unit *out, const char *text, size_t limit) {
    if (!text || !limit) return 0;
    const unsigned char *p = (const unsigned char *)text;
    unsigned value = p[0], width = 1;
    if (value >= 128 && ___mb_cur_max_func() > 1) {
        if (value < 0xc2 || value >= 0xf0) return invalid_sequence();
        width = value < 0xe0 ? 2 : 3;
        if (width > limit) return invalid_sequence();
        value &= width == 2 ? 31 : 15;
        for (unsigned i = 1; i < width; ++i) {
            if ((p[i] & 0xc0) != 0x80) return invalid_sequence();
            value = (value << 6) | (p[i] & 63);
        }
        if ((width == 3 && value < 0x800) || (value >= 0xd800 && value <= 0xdfff))
            return invalid_sequence();
    }
    if (out) *out = (Unit)value;
    return value ? (int)width : 0;
}

EXPORT size_t wcstombs(char *out, const Unit *text, size_t limit) {
    if (out && !limit) return 0;
    if (!text) {
        *_errno() = 22;
        return SIZE_MAX;
    }
    int utf8 = ___mb_cur_max_func() > 1;
    size_t n = 0;
    while (!out || n < limit) {
        unsigned value = *text++;
        if (!value) {
            if (out) out[n] = 0;
            break;
        }
        if (value >= 0xd800 && value <= 0xdfff) {
            if (value >= 0xdc00 || *text < 0xdc00 || *text > 0xdfff)
                return (size_t)invalid_sequence();
            value = 0x10000 + ((value - 0xd800) << 10) + (*text++ - 0xdc00);
        }
        if (!utf8 && value > 255) return (size_t)invalid_sequence();
        unsigned width = !utf8 || value < 128 ? 1 : value < 0x800 ? 2 : value < 0x10000 ? 3 : 4;
        if (out) {
            if (width > limit - n) break;
            for (unsigned i = width - 1; i; --i) {
                out[n + i] = (char)(0x80 | (value & 63));
                value >>= 6;
            }
            out[n] = (char)(value | (width == 1 ? 0 : width == 2 ? 0xc0 : width == 3 ? 0xe0 : 0xf0));
        }
        n += width;
    }
    return n;
}

#ifndef _M_IX86
IMPORT unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
IMPORT int WideCharToMultiByte(unsigned, unsigned, const Unit *, int, char *, int, const char *, int *);

EXPORT char *_fullpath(char *out, const char *path, size_t capacity) {
    // Use the same DOS drive and current-directory rules as CreateFileW.
    if (!path || !*path) path = ".";
    if (out && !capacity) {
        *_errno() = 22;
        return NULL;
    }
    int units = MultiByteToWideChar(0, 0, path, -1, NULL, 0);
    if (!units || units > 4096) {
        *_errno() = units ? 34 : 22;
        return NULL;
    }
    Unit *input = malloc((units + 4096) * sizeof(Unit));
    if (!input) {
        *_errno() = 12;
        return NULL;
    }
    Unit *full = input + units;
    unsigned n = MultiByteToWideChar(0, 0, path, -1, input, units)
        ? GetFullPathNameW(input, 4096, full, NULL) : 0;
    int bytes = n && n < 4096 ? WideCharToMultiByte(0, 0, full, -1, NULL, 0, NULL, NULL) : 0;
    int error = 0;
    char *result = out;
    if (n >= 4096 || (out && (size_t)bytes > capacity))
        error = 34;
    else if (!bytes)
        error = 22;
    else if (!out && !(result = malloc(bytes)))
        error = 12;
    else if (!WideCharToMultiByte(0, 0, full, -1, result, bytes, NULL, NULL)) {
        if (!out) free(result);
        error = 42;
    }
    free(input);
    if (error) {
        *_errno() = error;
        return NULL;
    }
    return result;
}
#endif

#ifndef _M_IX86
IMPORT int CreateDirectoryW(const Unit *, const void *);
IMPORT unsigned GetCurrentDirectoryW(unsigned, Unit *);

EXPORT int _wmkdir(const Unit *path) {
    if (!path || !*path) {
        *_errno() = 22;
        return -1;
    }
    if (CreateDirectoryW(path, NULL)) return 0;
    unsigned e = GetLastError();
    *_errno() = e == 183 || e == 80 ? 17 : e == 3 || e == 2 ? 2 : e == 87 ? 22 : 13;
    return -1;
}

static Unit *wide_path(Unit *out, const Unit *path, size_t capacity) {
    if (out && !capacity) {
        *_errno() = 22;
        return NULL;
    }
    // Avoid a race between querying the length and reading the path. Ask the
    // Win32 API to normalize directly into a private, bounded snapshot.
    Unit *value = malloc(4096 * sizeof(Unit));
    if (!value) {
        *_errno() = 12;
        return NULL;
    }
    unsigned n = path && *path ? GetFullPathNameW(path, 4096, value, NULL)
                               : GetCurrentDirectoryW(4096, value);
    if (!n || n >= 4096 || (out && n >= capacity)) {
        free(value);
        *_errno() = n ? 34 : 22;
        return NULL;
    }
    if (!out) return value;
    for (unsigned i = 0; i <= n; ++i) out[i] = value[i];
    free(value);
    return out;
}

EXPORT Unit *_wfullpath(Unit *out, const Unit *path, size_t capacity) {
    return wide_path(out, path, capacity);
}

EXPORT Unit *_wgetcwd(Unit *out, int capacity) {
    if (capacity < 0) {
        *_errno() = 22;
        return NULL;
    }
    return wide_path(out, NULL, (size_t)capacity);
}
#endif
