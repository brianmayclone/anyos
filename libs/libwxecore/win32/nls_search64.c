// SPDX-License-Identifier: MIT
// PE32+ text search and format enumeration on top of the shared comparison
// and locale data, together with a few times and flags of the system.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
int CompareStringEx(const u16 *, u32, const u16 *, int, const u16 *, int, const void *, const void *, intptr_t);
int CompareStringOrdinal(const u16 *, int, const u16 *, int, int);
int GetLocaleInfoEx(const u16 *, u32, u16 *, int);
int GetLocaleInfoW(u32, u32, u16 *, int);
int GetCalendarInfoEx(const u16 *, u32, const u16 *, u32, u16 *, int, u32 *);
u32 LocaleNameToLCID(const u16 *, u32);
int GetStringTypeW(u32, const u16 *, int, u16 *);
u32 GetThreadId(uintptr_t);
int SetThreadIdealProcessorEx(uintptr_t, const void *, void *);
int GetThreadIdealProcessorEx(uintptr_t, void *);
DISPATCH_IMPORT int WxeSystemTimes(uint64_t out[2]);

static int fail(u32 error, int result) {
    SetLastError(error);
    return result;
}
static int units(const u16 *s, int n) {
    if (n >= 0) return n;
    for (n = 0; s[n]; ++n) {}
    return n;
}

enum { STARTS = 0x100000, ENDS = 0x200000, FROM_START = 0x400000, FROM_END = 0x800000, MODES = 0xf00000 };
// The shared order compares code units one by one, so a match is as long as
// the text searched for.
static int search(const u16 *locale, u32 mode, u32 flags, const u16 *s, int n, const u16 *v, int m, int ordinal) {
    int last = n - m;
    if (last < 0) return -1;
    int from = mode & (ENDS | FROM_END) ? last : 0, to = mode & (STARTS | FROM_END) ? 0 : last;
    for (int i = from;; i += from <= to ? 1 : -1) {
        int equal = !m || (ordinal ? CompareStringOrdinal(s + i, m, v, m, (int)flags)
                                   : CompareStringEx(locale, flags, s + i, m, v, m, 0, 0, 0)) == 2;
        if (equal) return i;
        if (i == to) return -1;
    }
}
EXPORT int FindNLSStringEx(const u16 *locale, u32 flags, const u16 *s, int n, const u16 *v, int m, int *found,
                           const void *version, const void *reserved, intptr_t param) {
    u32 mode = flags & MODES;
    if (!s || !v || n < -1 || m < -1 || version || reserved || param) return fail(87, -1);
    if (mode & (mode - 1)) return fail(1004, -1);
    // Validates the locale and the remaining flags.
    if (!CompareStringEx(locale, flags & ~(u32)MODES, L"", 0, L"", 0, 0, 0, 0)) return -1;
    n = units(s, n);
    m = units(v, m);
    int at = search(locale, mode, flags & ~(u32)MODES, s, n, v, m, 0);
    if (at >= 0 && found) *found = m;
    if (at < 0) SetLastError(0);
    return at;
}
EXPORT int FindStringOrdinal(u32 mode, const u16 *s, int n, const u16 *v, int m, int ignore) {
    if (!s || !v || n < -1 || m < -1) return fail(87, -1);
    if ((mode & ~(u32)MODES) || (mode & (mode - 1))) return fail(1004, -1);
    SetLastError(0);
    return search(0, mode, ignore != 0, s, units(s, n), v, units(v, m), 1);
}

typedef struct NlsVersion NlsVersion;
// Every assigned character has at least one type.
EXPORT int IsNLSDefinedString(u32 function, u32 flags, NlsVersion *version, const u16 *s, int n) {
    if (function != 1 || flags || !version || !s || n < -1) return fail(87, 0);
    n = units(s, n);
    for (int i = 0; i < n; ++i) {
        if (s[i] >= 0xd800 && s[i] < 0xdc00 && i + 1 < n && s[i + 1] >= 0xdc00 && s[i + 1] < 0xe000) {
            ++i;
            continue;
        }
        u16 type;
        if ((s[i] >= 0xd800 && s[i] < 0xe000) || !GetStringTypeW(1, s + i, 1, &type) || !type) return fail(0, 0);
    }
    return 1;
}

// Kernel time includes idle time. Time in the kernel is not accounted
// separately and counts as user time.
EXPORT int GetSystemTimes(uint64_t *idle, uint64_t *kernel, uint64_t *user) {
    uint64_t times[2];
    if (!WxeSystemTimes(times)) return fail(31, 0);
    if (idle) *idle = times[0];
    if (kernel) *kernel = times[0];
    if (user) *user = times[1] - times[0];
    return 1;
}
// Requests belong to their file. The end of the issuing thread cancels none.
EXPORT int GetThreadIOPendingFlag(uintptr_t thread, int *pending) {
    if (!pending) return fail(87, 0);
    if (!GetThreadId(thread)) return 0;
    *pending = 0;
    return 1;
}
EXPORT int CancelSynchronousIo(uintptr_t thread) {
    return GetThreadId(thread) ? fail(1168, 0) : 0; // ERROR_NOT_FOUND
}
EXPORT u32 VerLanguageNameW(u32 language, u16 *out, u32 room) {
    u16 text[80] = L"Language Neutral";
    language &= 0xffff;
    if (language && language != 0x7f && !GetLocaleInfoW(language, 0x72, text, 80)) { // LOCALE_SENGLISHDISPLAYNAME
        static const u16 unknown[] = L"Unknown language (0x";
        u32 n = 0;
        for (; unknown[n]; ++n) text[n] = unknown[n];
        for (int shift = 12; shift >= 0; shift -= 4) text[n++] = (u16) "0123456789abcdef"[language >> shift & 15];
        text[n++] = ')';
        text[n] = 0;
    }
    u32 n = 0;
    while (text[n]) ++n;
    if (!out || !room) return n + 1;
    u32 i = 0;
    for (; i < n && i + 1 < room; ++i) out[i] = text[i];
    out[i] = 0;
    return n < room ? n : n + 1;
}
