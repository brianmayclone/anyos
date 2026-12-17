// SPDX-License-Identifier: MIT
// One-to-one UTF-16 mappings. Unsupported sort keys and linguistic
// transformations must not silently produce a different collation.
#include "runtime.h"

typedef struct {
    u16 first, flags, lower, upper;
} Properties;
static const Properties ranges[] = {
#include "nls.inc"
};
static const Properties *properties(u16 code) {
    unsigned lo = 0, hi = sizeof ranges / sizeof ranges[0];
    while (lo + 1 < hi) {
        unsigned mid = lo + (hi - lo) / 2;
        if (ranges[mid].first <= code)
            lo = mid;
        else
            hi = mid;
    }
    return ranges + lo;
}

CRT int ___lc_collate_cp_func(void) { return 0; } // MSVCRT C locale
int WIN(AreFileApisANSI, 0) AreFileApisANSI(void) { return 1; }

static int length(const u16 *s, int n) {
    if (!s || !n || n < -1)
        return 0;
    if (n >= 0)
        return n;
    n = 0;
    while (s[n])
        n++;
    return n + 1;
}

int WIN(GetStringTypeW, 16) GetStringTypeW(u32 type, const u16 *s, int n, u16 *out) {
    if (type != 1) {
        SetLastError(1004);
        return 0;
    }
    n = length(s, n);
    if (!n || !out || out == s) {
        SetLastError(87);
        return 0;
    }
    for (int i = 0; i < n; i++)
        out[i] = properties(s[i])->flags;
    return 1;
}
int WIN(GetStringTypeExW, 20) GetStringTypeExW(u32 locale, u32 type, const u16 *s, int n, u16 *out) {
    (void)locale; // Unicode character categories are not locale-dependent.
    return GetStringTypeW(type, s, n, out);
}
extern u32 __stdcall LocaleNameToLCID(const u16 *, u32);
extern int __stdcall LCIDToLocaleName(u32, u16 *, int, u32);
int WIN(LCMapStringEx, 36) LCMapStringEx(const u16 *locale, u32 flags, const u16 *src, int n, u16 *out,
                                         int cap, const void *version, void *reserved, intptr_t sort) {
    n = length(src, n);
    if (!n || cap < 0 || (cap && !out) || version || reserved || sort) {
        SetLastError(87);
        return 0;
    }
    u32 id = LocaleNameToLCID(locale, 0);
    if (!id)
        return 0;
    u32 mode = flags & ~0x01000000u;
    if (mode != 0x100 && mode != 0x200) {
        SetLastError(1004);
        return 0;
    }
    if (!cap)
        return n;
    if (cap < n) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; i++) {
        u16 c = src[i];
        const Properties *p = properties(c);
        u16 mapped = c + (mode == 0x100 ? p->lower : p->upper);
        if ((flags & 0x01000000) && id == 0x41f) {
            if (mode == 0x200 && c == 'i')
                mapped = 0x130;
            if (mode == 0x100 && c == 'I')
                mapped = 0x131;
        }
        out[i] = mapped;
    }
    return n;
}
int WIN(LCMapStringW, 24) LCMapStringW(u32 locale, u32 flags, const u16 *src, int n, u16 *out, int cap) {
    u16 name[6];
    if (!LCIDToLocaleName(locale, name, 6, 0))
        return 0;
    return LCMapStringEx(name, flags, src, n, out, cap, NULL, NULL, 0);
}
