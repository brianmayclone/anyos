// SPDX-License-Identifier: MIT
// The Unicode normalization forms C, D, KC and KD (UAX #15), and the folding
// of text that builds on them: NormalizeString, IsNormalizedString, FoldStringW.
#include "dispatcher.h"
#include "../unicode_normal_tables.inc"
#ifdef _M_IX86
#define CDECL __cdecl
#else
#define CDECL
#endif
extern void *CDECL realloc(void *, size_t);
extern void CDECL free(void *);

enum { NO_MEMORY = 8, BAD_ARG = 87, TOO_SMALL = 122, BAD_FLAGS = 1004, NO_TRANSLATION = 1113 };
#define COUNT(a) (sizeof(a) / sizeof *(a))
typedef struct { u32 cp, class; } Character;
typedef struct { Character *at; size_t n, room; int failed; } Characters;

static u32 class_of(u32 cp) {
    size_t lo = 0, hi = COUNT(normal_classes);
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        if (normal_classes[mid] >> 8 <= cp) lo = mid + 1;
        else hi = mid;
    }
    return lo ? normal_classes[lo - 1] & 0xff : 0;
}
// The entry of the table for `cp`, 0 if it stays as it is.
static u32 decomposition(u32 cp, int wide) {
    size_t lo = 0, hi = COUNT(normal_map);
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        if ((normal_map[mid][0] & 0x1fffff) < cp) lo = mid + 1;
        else hi = mid;
    }
    u32 found = 0;
    for (; lo < COUNT(normal_map) && (normal_map[lo][0] & 0x1fffff) == cp; ++lo)
        if (wide || !(normal_map[lo][0] >> 31)) found = normal_map[lo][1];
    return found;
}
static u32 together(u32 first, u32 second) {
    if (first - 0x1100 < 19 && second - 0x1161 < 21) return 0xac00 + ((first - 0x1100) * 21 + second - 0x1161) * 28;
    if (first - 0xac00 < 11172 && !((first - 0xac00) % 28) && second - 0x11a8 < 27) return first + second - 0x11a7;
    size_t lo = 0, hi = COUNT(normal_pairs);
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        const u32 *p = normal_pairs[mid];
        if (p[0] == first && p[1] == second) return p[2];
        if (p[0] < first || (p[0] == first && p[1] < second)) lo = mid + 1;
        else hi = mid;
    }
    return 0;
}
// Marks are kept in the order of their classes.
static void add(Characters *c, u32 cp) {
    if (c->failed) return;
    if (c->n == c->room) {
        size_t room = c->room ? c->room * 2 : 128;
        Character *more = room > SIZE_MAX / 2 / sizeof *more ? NULL : realloc(c->at, room * sizeof *more);
        if (!more) {
            c->failed = 1;
            return;
        }
        c->at = more, c->room = room;
    }
    u32 class = class_of(cp);
    size_t i = c->n++;
    for (; class && i && c->at[i - 1].class > class; --i) c->at[i] = c->at[i - 1];
    c->at[i] = (Character){cp, class};
}
static u32 next(const u16 *text, size_t n, size_t *at) {
    u32 a = text[(*at)++];
    if (a - 0xd800 >= 0x800) return a;
    if (a >= 0xdc00 || *at == n || (u32)text[*at] - 0xdc00 >= 0x400) return ~0u;
    return 0x10000 + ((a - 0xd800) << 10) + text[(*at)++] - 0xdc00;
}
static void take_apart(Characters *c, u32 cp, int wide) {
    if (cp - 0xac00 < 11172) {
        u32 s = cp - 0xac00;
        add(c, 0x1100 + s / 588);
        add(c, 0x1161 + s % 588 / 28);
        if (s % 28) add(c, 0x11a7 + s % 28);
        return;
    }
    u32 entry = cp < 0xa0 ? 0 : decomposition(cp, wide);
    if (!entry) return add(c, cp);
    const u16 *part = normal_pool + (entry & 0xffff);
    for (size_t i = 0, n = entry >> 16; i < n;) add(c, next(part, n, &i));
}
static void put_together(Characters *c) {
    size_t start = SIZE_MAX, kept = 0;
    u32 before = 0; // class of the last mark that stayed behind the start
    for (size_t i = 0; i < c->n; ++i) {
        Character now = c->at[i];
        int open = start != SIZE_MAX && (kept == start + 1 || (before && before < now.class));
        u32 both = open ? together(c->at[start].cp, now.cp) : 0;
        if (both) {
            c->at[start].cp = both;
            continue;
        }
        if (!now.class) start = kept;
        before = now.class;
        c->at[kept++] = now;
    }
    c->n = kept;
}
static size_t write(const Characters *c, u16 *out, size_t cap) {
    size_t n = 0;
    for (size_t i = 0; i < c->n; ++i) {
        u32 cp = c->at[i].cp;
        if (cp > 0xffff && n < cap) out[n] = (u16)(0xd7c0 + (cp >> 10));
        n += cp > 0xffff;
        if (n < cap) out[n] = (u16)(cp > 0xffff ? 0xdc00 | (cp & 0x3ff) : cp);
        ++n;
    }
    return n;
}
// 0 or an error; `bad` is then the place of the damaged character.
static u32 convert(Characters *c, u32 form, const u16 *text, size_t n, size_t *bad) {
    for (size_t i = 0; i < n && !c->failed;) {
        size_t at = i;
        u32 cp = next(text, n, &i);
        if (cp == ~0u) return *bad = at, NO_TRANSLATION;
        take_apart(c, cp, form & 4);
    }
    if (c->failed) return NO_MEMORY;
    if (form & 1) put_together(c);
    return 0;
}
static size_t length(const u16 *s) {
    size_t n = 0;
    while (s[n]) ++n;
    return n;
}
static int fail(u32 error, int value) { return SetLastError(error), value; }
static int is_form(u32 form) { return form == 1 || form == 2 || form == 5 || form == 6; }

int WIN(NormalizeString, 20) NormalizeString(u32 form, const u16 *text, int count, u16 *out, int cap) {
    if (!is_form(form) || !text || count < -1 || cap < 0 || (cap && !out)) return fail(BAD_ARG, 0);
    size_t n = count < 0 ? length(text) + 1 : (size_t)count, bad = 0;
    Characters c = {0};
    u32 error = convert(&c, form, text, n, &bad);
    size_t need = error ? 0 : write(&c, out, (size_t)cap);
    free(c.at);
    if (error) return fail(error, error == NO_TRANSLATION ? -(int)bad : 0);
    if (need > INT32_MAX) return fail(BAD_ARG, 0);
    if (cap && need > (size_t)cap) return fail(TOO_SMALL, -(int)need);
    return SetLastError(0), (int)need;
}
int WIN(IsNormalizedString, 12) IsNormalizedString(u32 form, const u16 *text, int count) {
    if (!is_form(form) || !text || count < -1) return fail(BAD_ARG, 0);
    size_t n = count < 0 ? length(text) : (size_t)count, bad = 0, i = 0, at = 0;
    Characters c = {0};
    u32 error = convert(&c, form, text, n, &bad);
    int same = !error;
    while (same && at < n) same = i < c.n && c.at[i++].cp == next(text, n, &at);
    same = same && i == c.n;
    free(c.at);
    return fail(error, same);
}

// ---- FoldStringW ----
static u32 digit(u32 cp) {
    static const u16 raised[] = {0x2070, 0x2080, 0xff10};
    if (cp == 0xb2 || cp == 0xb3) return cp - 0xb0 + '0';
    if (cp == 0xb9) return '1';
    for (int i = 0; i < 3; ++i)
        if (cp - raised[i] < 10) return cp - raised[i] + '0';
    for (size_t i = 0; cp < 0x10000 && i < COUNT(digit_zeros); ++i)
        if (cp - digit_zeros[i] < 10) return cp - digit_zeros[i] + '0';
    return cp;
}
static const char *ligature(u32 cp) {
    switch (cp) {
    case 0xc6: return "AE";
    case 0xe6: return "ae";
    case 0x152: return "OE";
    case 0x153: return "oe";
    case 0xdf: return "ss";
    case 0x132: return "IJ";
    case 0x133: return "ij";
    case 0xfb00: return "ff";
    case 0xfb01: return "fi";
    case 0xfb02: return "fl";
    case 0xfb03: return "ffi";
    case 0xfb04: return "ffl";
    }
    return NULL;
}
int WIN(FoldStringW, 20) FoldStringW(u32 flags, const u16 *text, int count, u16 *out, int cap) {
    enum { WIDE = 0x10, TOGETHER = 0x20, APART = 0x40, DIGITS = 0x80, LIGATURES = 0x2000 };
    if (!text || !count || cap < 0 || (cap && !out) || text == out) return fail(BAD_ARG, 0);
    if (!flags || flags & ~(u32)(WIDE | TOGETHER | APART | DIGITS | LIGATURES) || (flags & TOGETHER && flags & (APART | LIGATURES)) ||
        (flags & APART && flags & LIGATURES)) return fail(BAD_FLAGS, 0);
    size_t n = count < 0 ? length(text) + 1 : (size_t)count;
    Characters c = {0};
    for (size_t i = 0; i < n && !c.failed;) {
        size_t at = i;
        u32 cp = next(text, n, &i);
        if (cp == ~0u) { // half a character passes through
            add(&c, text[at]);
            continue;
        }
        const char *parts = flags & LIGATURES ? ligature(cp) : NULL;
        if (flags & DIGITS) cp = digit(cp);
        if (parts) while (*parts) add(&c, (uint8_t)*parts++);
        else if (flags & (WIDE | TOGETHER | APART)) take_apart(&c, cp, flags & WIDE);
        else add(&c, cp);
    }
    if (!c.failed && flags & (WIDE | TOGETHER) && !(flags & APART)) put_together(&c);
    size_t need = c.failed ? 0 : write(&c, out, (size_t)cap);
    int failed = c.failed;
    free(c.at);
    if (failed) return fail(NO_MEMORY, 0);
    if (need > INT32_MAX) return fail(BAD_ARG, 0);
    return cap && need > (size_t)cap ? fail(TOO_SMALL, 0) : (int)need;
}
