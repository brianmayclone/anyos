// SPDX-License-Identifier: MIT
// Text helpers of shlwapi, for PE32 and PE32+: searching and comparing parts of
// a text, the order of file names with numbers, sizes for people, short paths.
#include "dispatcher.h"
extern u16 wxe_uppercase(u16);
DISPATCH_IMPORT uintptr_t __stdcall GetDC(uintptr_t);
DISPATCH_IMPORT int __stdcall ReleaseDC(uintptr_t, uintptr_t);
int __stdcall GetTextExtentPoint32W(uintptr_t, const u16 *, int, int *);
int __stdcall GetLocaleInfoW(u32, u32, u16 *, int);
u32 __stdcall StrRetToBufW(void *, const u16 *, u16 *, u32);
u32 __stdcall SHStrDupW(const u16 *, u16 **);

enum { INVALID = (int)0x80070057, TOO_SMALL = (int)0x8007007a, LONGEST_PATH = 260, LONGEST_LONG_PATH = 32768 };

static u16 fold_w(u16 c) { return wxe_uppercase(c); }
static u16 fold_a(char c) { return wxe_uppercase((uint8_t)c); }
static u16 same_a(char c) { return (uint8_t)c; }

#define FIND_LETTER(name, T, C, key) \
    WIN(name, 8) T *name(const T *s, u16 c) { \
        for (; s && *s; ++s) \
            if (key(*s) == key((T)c)) return (T *)s; \
        return NULL; \
    }
FIND_LETTER(StrChrA, char, u16, same_a)
FIND_LETTER(StrChrIA, char, u16, fold_a)
FIND_LETTER(StrChrIW, u16, u16, fold_w)
#undef FIND_LETTER
WIN(StrRChrA, 12) char *StrRChrA(const char *s, const char *end, u16 c) {
    char *found = NULL;
    for (; s && (end ? s < end : *s); ++s)
        if (*s == (char)c) found = (char *)s;
    return found;
}
WIN(StrStrA, 8) char *StrStrA(const char *s, const char *part) {
    if (!part || !*part) return NULL;
    for (; s && *s; ++s) {
        u32 n = 0;
        while (part[n] && s[n] == part[n]) ++n;
        if (!part[n]) return (char *)s;
    }
    return NULL;
}
// How many letters at the start are in the set, or are not.
#define SPAN(name, T, inside) \
    int WIN(name, 8) name(const T *s, const T *set) { \
        int n = 0; \
        for (; s && set && s[n]; ++n) { \
            const T *c = set; \
            while (*c && *c != s[n]) ++c; \
            if ((*c == 0) == inside) break; \
        } \
        return n; \
    }
SPAN(StrSpnA, char, 1) SPAN(StrSpnW, u16, 1) SPAN(StrCSpnA, char, 0) SPAN(StrCSpnW, u16, 0)
#undef SPAN
#define COMPARE(name, T, key) \
    int WIN(name, 12) name(const T *a, const T *b, int count) { \
        if (!a || !b) return a ? 1 : b ? -1 : 0; \
        for (int i = 0; i < count; ++i) { \
            const u16 x = key(a[i]), y = key(b[i]); \
            if (x != y) return x < y ? -1 : 1; \
            if (!x) break; \
        } \
        return 0; \
    }
COMPARE(StrCmpNA, char, same_a) COMPARE(StrCmpNIA, char, fold_a)
#ifdef _M_X64 // PE32 has it elsewhere
COMPARE(StrCmpNIW, u16, fold_w)
#endif
#undef COMPARE
int WIN(StrTrimA, 8) StrTrimA(char *text, const char *set) {
    if (!text || !set) return 0;
    const int from = StrSpnA(text, set);
    int to = from;
    for (int i = from; text[i]; ++i) {
        const char *c = set;
        while (*c && *c != text[i]) ++c;
        if (!*c) to = i + 1;
    }
    if (!from && !text[to]) return 0;
    for (int i = from; i < to; ++i) text[i - from] = text[i];
    text[to - from] = 0;
    return 1;
}

// "file2" comes before "file10". Signs come before digits, those before letters.
static int is_digit(u16 c) { return c >= '0' && c <= '9'; }
static u32 rank(u16 c) {
    const u16 up = fold_w(c);
    const int sign = up < 128 && !is_digit(up) && !(up >= 'A' && up <= 'Z');
    return c ? up + (sign ? 1 : 0x100) : 0;
}
int WIN(StrCmpLogicalW, 8) StrCmpLogicalW(const u16 *a, const u16 *b) {
    if (!a || !b) return a ? 1 : b ? -1 : 0;
    while (*a || *b) {
        if (is_digit(*a) && is_digit(*b)) {
            while (*a == '0') ++a;
            while (*b == '0') ++b;
            int order = 0;
            for (; is_digit(*a) && is_digit(*b); ++a, ++b)
                if (!order && *a != *b) order = *a < *b ? -1 : 1;
            if (is_digit(*a)) return 1;
            if (is_digit(*b)) return -1;
            if (order) return order;
            continue;
        }
        const u32 x = rank(*a), y = rank(*b);
        if (x != y) return x < y ? -1 : 1;
        ++a, ++b;
    }
    return 0;
}

typedef struct { u16 text[64]; int length; } Line;
static void put(Line *l, u16 c) {
    if (l->length < 63) l->text[l->length++] = c;
    l->text[l->length] = 0;
}
static void put_text(Line *l, const u16 *s) { while (*s) put(l, *s++); }
static void put_sign(Line *l, u32 type, const u16 *otherwise) {
    u16 sign[8] = {0};
    put_text(l, GetLocaleInfoW(0x400, type, sign, 8) > 1 ? sign : otherwise);
}
static int give(const Line *l, u16 *out, u32 capacity) {
    u32 n = 0;
    if (!out || !capacity) return 0;
    for (; l->text[n] && n + 1 < capacity; ++n) out[n] = l->text[n];
    out[n] = 0;
    return !l->text[n];
}
static void put_number(Line *l, u32 number) {
    u16 digits[10];
    int n = 0;
    do digits[n++] = (u16)('0' + number % 10); while (number /= 10);
    while (n) put(l, digits[--n]);
}
// Three digits and the largest unit that leaves something before the point.
static void put_size(Line *l, uint64_t size, int nearest) {
    static const u16 units[][4] = {L" KB", L" MB", L" GB", L" TB", L" PB", L" EB"};
    if (size < 1024) {
        put_number(l, (u32)size);
        put_text(l, L" bytes");
        return;
    }
    int unit = 0;
    while (size >= 1000 * 1024) size >>= 10, ++unit;
    // What is left counts in parts of 1024.
    const u32 parts = (u32)size, scale = parts >= 100 * 1024 ? 1 : parts >= 10 * 1024 ? 10 : 100;
    const u32 shown = (parts * scale + (nearest ? 512 : 0)) / 1024;
    put_number(l, shown / scale);
    if (scale > 1) {
        put_sign(l, 0xe, L"."); // LOCALE_SDECIMAL
        if (scale == 100) put(l, (u16)('0' + shown / 10 % 10));
        put(l, (u16)('0' + shown % 10));
    }
    put_text(l, units[unit]);
}
WIN(StrFormatByteSizeW, 16) u16 *StrFormatByteSizeW(int64_t size, u16 *out, u32 capacity) {
    Line l = {.length = 0};
    put_size(&l, (uint64_t)size, 0);
    give(&l, out, capacity);
    return out;
}
static char *narrow_size(uint64_t size, char *out, u32 capacity) {
    Line l = {.length = 0};
    u32 n = 0;
    if (!out || !capacity) return out;
    put_size(&l, size, 0);
    for (; l.text[n] && n + 1 < capacity; ++n) out[n] = (char)l.text[n];
    out[n] = 0;
    return out;
}
WIN(StrFormatByteSize64A, 16) char *StrFormatByteSize64A(int64_t size, char *out, u32 capacity) {
    return narrow_size((uint64_t)size, out, capacity);
}
WIN(StrFormatByteSizeA, 12) char *StrFormatByteSizeA(u32 size, char *out, u32 capacity) {
    return narrow_size(size, out, capacity);
}
int WIN(StrFormatByteSizeEx, 20) StrFormatByteSizeEx(uint64_t size, u32 flags, u16 *out, u32 capacity) {
    Line l = {.length = 0};
    if ((flags != 1 && flags != 2) || !out || !capacity) return INVALID; // to the nearest digit, or cut off
    put_size(&l, size, flags == 1);
    return give(&l, out, capacity) ? 0 : TOO_SMALL;
}
WIN(StrFormatKBSizeW, 16) u16 *StrFormatKBSizeW(int64_t size, u16 *out, u32 capacity) {
    Line l = {.length = 0};
    uint64_t kilobytes = ((uint64_t)size + 1023) >> 10;
    // Whole kilobytes in groups of three digits, without a 64-bit division.
    uint8_t digits[20] = {0};
    int count = 1;
    for (int bit = 63; bit >= 0; --bit) {
        u32 carry = (u32)(kilobytes >> 63);
        kilobytes <<= 1;
        for (int i = 0; i < 20; ++i) {
            carry += digits[i] * 2u;
            digits[i] = (uint8_t)(carry % 10), carry /= 10;
            if (digits[i] && i >= count) count = i + 1;
        }
    }
    while (count) {
        put(&l, (u16)('0' + digits[--count]));
        if (count && count % 3 == 0) put_sign(&l, 0xf, L","); // LOCALE_STHOUSAND
    }
    put_text(&l, L" KB");
    give(&l, out, capacity);
    return out;
}
int WIN(StrRetToStrW, 12) StrRetToStrW(void *value, const u16 *item, u16 **out) {
    u16 text[LONGEST_PATH];
    if (!out) return INVALID;
    *out = NULL;
    if (!value) return INVALID;
    struct { u32 kind; u16 *wide; } *given = value;
    if (!given->kind) { // already memory of the caller
        *out = given->wide, given->wide = NULL;
        return *out ? 0 : INVALID;
    }
    const int hr = (int)StrRetToBufW(value, item, text, LONGEST_PATH);
    return hr < 0 ? hr : (int)SHStrDupW(text, out);
}

// ---- Paths
static int length_of(const u16 *s) {
    int n = 0;
    while (s[n]) ++n;
    return n;
}
static int text_fits(uintptr_t dc, const u16 *s, int n, u32 width) {
    int size[2] = {0, 0};
    return GetTextExtentPoint32W(dc, s, n, size) && (u32)size[0] <= width;
}
// Leaves out what stands before the file name first, then the end of the name.
static int compact(uintptr_t dc, u16 *path, u32 width) {
    u16 text[LONGEST_PATH + 4];
    const int length = length_of(path);
    int name = length;
    if (length >= LONGEST_PATH) return 0;
    if (text_fits(dc, path, length, width)) return 1;
    while (name && path[name - 1] != '\\' && path[name - 1] != '/') --name;
    if (name) --name; // with its separator
    int fits = 0, n = 0;
    for (int kept = name - 1; kept >= 0 && !fits; --kept) {
        n = 0;
        while (n < kept) text[n] = path[n], ++n;
        for (int i = 0; i < 3; ++i) text[n++] = '.';
        for (int i = name; i < length && n < LONGEST_PATH; ++i) text[n++] = path[i];
        fits = n < LONGEST_PATH && text_fits(dc, text, n, width);
    }
    for (int kept = length - name - 1; kept >= 0 && !fits; --kept) {
        const int start = name ? 3 : 0;
        for (n = 0; n < start; ++n) text[n] = '.';
        for (int i = 0; i < kept; ++i) text[n++] = path[name + i];
        for (int i = 0; i < 3; ++i) text[n++] = '.';
        fits = n < LONGEST_PATH && text_fits(dc, text, n, width);
    }
    if (!fits) return 0;
    for (int i = 0; i < n; ++i) path[i] = text[i];
    path[n] = 0;
    return 1;
}
int WIN(PathCompactPathW, 12) PathCompactPathW(uintptr_t dc, u16 *path, u32 width) {
    if (!path) return 0;
    const uintptr_t screen = dc ? 0 : GetDC(0);
    const int ok = compact(dc ? dc : screen, path, width);
    if (screen) ReleaseDC(0, screen);
    return ok;
}
// "\\server\share\", "C:\", "\" and the first two behind "\\?\".
WIN(PathSkipRootW, 4) u16 *PathSkipRootW(const u16 *path) {
    if (!path || !*path) return NULL;
    int share = path[0] == '\\' && path[1] == '\\';
    if (path[0] == '\\' && !share) return (u16 *)path + 1;
    if (share) {
        path += 2;
        if (path[0] == '?' && path[1] == '\\') {
            path += 2;
            share = fold_w(path[0]) == 'U' && fold_w(path[1]) == 'N' && fold_w(path[2]) == 'C' && path[3] == '\\';
            if (share) path += 4;
        }
    }
    if (!share) return *path && path[1] == ':' && path[2] == '\\' ? (u16 *)path + 3 : NULL;
    for (int part = 0; part < 2; ++part) {
        while (*path && *path != '\\') ++path;
        if (!*path) return part ? (u16 *)path : NULL;
        ++path;
    }
    return (u16 *)path;
}
int WIN(PathCchRemoveExtension, 8) PathCchRemoveExtension(u16 *path, size_t capacity) {
    size_t n = 0, point = 0;
    int found = 0;
    if (!path || !capacity || capacity > LONGEST_LONG_PATH) return INVALID;
    for (; n < capacity && path[n]; ++n) {
        if (path[n] == '.') point = n, found = 1;
        else if (path[n] == '\\' || path[n] == ' ') found = 0;
    }
    if (n == capacity) return INVALID;
    if (!found) return 1; // S_FALSE
    path[point] = 0;
    return 0;
}
