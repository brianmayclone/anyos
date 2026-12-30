// SPDX-License-Identifier: MIT
// Text search of PE32 and PE32+ on top of the shared comparison.
#include "dispatcher.h"
int __stdcall CompareStringEx(const u16 *, u32, const u16 *, int, const u16 *, int, const void *, const void *, intptr_t);
int __stdcall CompareStringOrdinal(const u16 *, int, const u16 *, int, int);
int __stdcall GetStringTypeW(u32, const u16 *, int, u16 *);
int __stdcall LCIDToLocaleName(u32, u16 *, int, u32);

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
int WIN(FindNLSStringEx, 40)
FindNLSStringEx(const u16 *locale, u32 flags, const u16 *s, int n, const u16 *v, int m, int *found,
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
int WIN(FindStringOrdinal, 24)
FindStringOrdinal(u32 mode, const u16 *s, int n, const u16 *v, int m, int ignore) {
    if (!s || !v || n < -1 || m < -1) return fail(87, -1);
    if ((mode & ~(u32)MODES) || (mode & (mode - 1))) return fail(1004, -1);
    SetLastError(0);
    return search(0, mode, ignore != 0, s, units(s, n), v, units(v, m), 1);
}

int WIN(FindNLSString, 28)
FindNLSString(u32 lcid, u32 flags, const u16 *s, int n, const u16 *v, int m, int *found) {
    u16 name[85];
    if (!LCIDToLocaleName(lcid, name, 85, 0)) return fail(87, -1);
    return FindNLSStringEx(name, flags, s, n, v, m, found, 0, 0, 0);
}

typedef struct NlsVersion NlsVersion;
// Every assigned character has at least one type.
int WIN(IsNLSDefinedString, 20)
IsNLSDefinedString(u32 function, u32 flags, NlsVersion *version, const u16 *s, int n) {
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
