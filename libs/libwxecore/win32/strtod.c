// SPDX-License-Identifier: MIT
// C-locale UCRT conversion. Build a bounded integer ratio, then round it
// directly to binary32 or binary64 so the caller's x87 precision cannot round it twice.
#include "dispatcher.h"
#ifndef _M_IX86
#define CRT __declspec(dllexport)
#endif
DISPATCH_IMPORT int *_errno(void);

// Every binary64 rounding midpoint is an integer times a power of two,
// with at most 54 significant binary digits and an exponent >= -1075.
// 54 bits times 5^1075 need fewer than 800 decimal digits. A sticky bit
// therefore suffices for the tail. Even 800 hex digits fit in 3200 bits,
// leaving two extra words for scaling the smaller operand and remainder.
enum { DIGITS = 800, WORDS = DIGITS / 8 + 2 };
typedef struct {
    u32 count, limb[WORDS];
} Integer;

static void multiply_add(Integer *a, u32 factor, u32 carry) {
    for (u32 i = 0; i < a->count; ++i) {
        uint64_t v = (uint64_t)a->limb[i] * factor + carry;
        a->limb[i] = (u32)v;
        carry = v >> 32;
    }
    if (carry)
        a->limb[a->count++] = carry;
}

static int compare(const Integer *a, const Integer *b) {
    if (a->count != b->count)
        return a->count > b->count ? 1 : -1;
    for (u32 i = a->count; i-- > 0;)
        if (a->limb[i] != b->limb[i])
            return a->limb[i] > b->limb[i] ? 1 : -1;
    return 0;
}

static void subtract(Integer *a, const Integer *b) {
    u32 borrow = 0;
    for (u32 i = 0; i < a->count; ++i) {
        uint64_t v = (uint64_t)a->limb[i] - (i < b->count ? b->limb[i] : 0) - borrow;
        a->limb[i] = (u32)v;
        borrow = v >> 63;
    }
    while (a->count && !a->limb[a->count - 1])
        --a->count;
}

#define INFINITY_BITS UINT64_C(0x7ff0000000000000)
static uint64_t range_error(uint64_t value) {
    *_errno() = 34;
    return value;
}

static uint64_t convert(Integer *n, int digits, int hex, int64_t power, int sticky, int single) {
    // Round directly to the target precision. Converting a rounded double
    // to float would lose the sticky bit just above a halfway point.
    int bias = single ? 127 : 1023;
    int fraction = single ? 23 : 52;
    uint64_t infinity = single ? 0x7f800000 : INFINITY_BITS;
    if (!digits)
        return 0;
    Integer d = {1, {1}};
    if (!hex) {
        // Split each factor ten into 5 and 2. Bound all subsequent work
        // even on input containing an arbitrarily large written exponent.
        if (power + digits > 309)
            return range_error(infinity);
        if (power + digits < -323)
            return range_error(0);
        for (int i = 0; i < power; ++i)
            multiply_add(n, 5, 0);
        for (int i = 0; i < -power; ++i)
            multiply_add(&d, 5, 0);
    }
    // Normalize to 1 <= n/d < 2, then extract the available precision.
    while (compare(n, &d) >= 0) {
        multiply_add(&d, 2, 0);
        ++power;
    }
    while (compare(n, &d) < 0) {
        multiply_add(n, 2, 0);
        --power;
    }
    if (power > bias)
        return range_error(infinity);
    if (power < -bias - fraction)
        return range_error(0);
    int bits = power < 1 - bias ? (int)power + bias + fraction : fraction + 1;
    uint64_t mantissa = 0;
    for (int i = 0; i < bits; ++i) {
        mantissa <<= 1;
        if (compare(n, &d) >= 0) {
            subtract(n, &d);
            ++mantissa;
        }
        multiply_add(n, 2, 0);
    }
    int half = compare(n, &d);
    if (half > 0 || (half == 0 && (sticky || (mantissa & 1))))
        ++mantissa;
    if (power < 1 - bias)
        return range_error(mantissa);
    // The leading one adds one to the biased exponent. A carry from
    // rounding also propagates through the exponent by this addition.
    uint64_t value = ((uint64_t)(power + bias - 1) << fraction) + mantissa;
    return value == infinity ? range_error(value) : value;
}

static int digit(unsigned c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    c |= 32;
    return c >= 'a' && c <= 'f' ? c - 'a' + 10 : 16;
}

// Keep positions in source units. A UTF-16 code unit must never be
// truncated to its low byte when testing for an ASCII exponent or digit.
typedef struct {
    const unsigned char *narrow;
    const u16 *wide;
    size_t limit;
    unsigned point; // 0 for the dot of the C locale
} NumberText;
#ifdef _M_IX86
#define WxeDecimalPoint(locale) '.'
#else
__declspec(dllimport) int WxeDecimalPoint(const void *locale);
#endif

static unsigned at(NumberText text, size_t index) {
    if (text.limit && index >= text.limit)
        return 0;
    return text.wide ? text.wide[index] : text.narrow[index];
}

static int prefix(NumberText text, size_t pos, const char *lower) {
    while (*lower)
        if ((at(text, pos++) | 32) != (unsigned char)*lower++)
            return 0;
    return 1;
}

static uint64_t parse_number(NumberText text, size_t *used, int single) {
    *used = 0;
    if (!text.narrow && !text.wide) {
        *_errno() = 22;
        return 0;
    }
    unsigned mark = text.point ? text.point : '.';
    size_t p = 0;
    while (at(text, p) == ' ' || (at(text, p) >= '\t' && at(text, p) <= '\r'))
        ++p;
    int minus = at(text, p) == '-';
    if (minus || at(text, p) == '+')
        ++p;
    uint64_t bits;
    if (prefix(text, p, "inf")) {
        p += prefix(text, p + 3, "inity") ? 8 : 3;
        bits = single ? 0x7f800000 : INFINITY_BITS;
    } else if (prefix(text, p, "nan")) {
        p += 3;
        if (at(text, p) == '(') {
            size_t q = p + 1;
            for (;; ++q) {
                unsigned c = at(text, q);
                if (digit(c) >= 10 && ((c | 32) < 'a' || (c | 32) > 'z') && c != '_')
                    break;
            }
            if (at(text, q) == ')')
                p = q + 1;
        }
        bits = single ? 0x7fc00000 : UINT64_C(0x7ff8000000000000);
    } else {
        int hex = at(text, p) == '0' && (at(text, p + 1) | 32) == 'x' &&
                  (digit(at(text, p + 2)) < 16 || (at(text, p + 2) == mark && digit(at(text, p + 3)) < 16));
        int radix = hex ? 16 : 10, step = hex ? 4 : 1;
        if (hex)
            p += 2;
        Integer n = {0};
        int point = 0, any = 0, digits = 0, sticky = 0;
        int64_t power = 0;
        for (;; ++p) {
            if (at(text, p) == mark && !point) {
                point = 1;
                continue;
            }
            int v = digit(at(text, p));
            if (v >= radix)
                break;
            any = 1;
            if (point)
                power -= step;
            if (digits == DIGITS) {
                power += step;
                sticky |= v != 0;
            } else if (digits || v) {
                multiply_add(&n, radix, v);
                ++digits;
            }
        }
        if (!any)
            return 0;
        if ((at(text, p) | 32) == (unsigned)(hex ? 'p' : 'e')) {
            size_t q = p + 1;
            int negative = at(text, q) == '-';
            if (negative || at(text, q) == '+')
                ++q;
            if (digit(at(text, q)) < 10) {
                int64_t e = 0;
                do {
                    if (e < (INT64_C(1) << 35))
                        e = e * 10 + (at(text, q) - '0');
                    ++q;
                } while (digit(at(text, q)) < 10);
                power += negative ? -e : e;
                p = q;
            }
        }
        bits = convert(&n, digits, hex, power, sticky, single);
    }
    *used = p;
    if (minus)
        bits |= UINT64_C(1) << (single ? 31 : 63);
    return bits;
}

// scanf may supply a counted buffer with no terminator or a narrower
// field width. Bound all lookahead, including inf/nan and exponent probes.
uint64_t wxe_scan_number(const void *src, u32 count, int wide, int single, u32 *length) {
    NumberText input = {wide ? NULL : src, wide ? src : NULL, count, WxeDecimalPoint(NULL)};
    size_t used = 0;
    uint64_t bits = count ? parse_number(input, &used, single) : 0;
    *length = (u32)used;
    return bits;
}

static double narrow_number(const char *text, char **end, unsigned point) {
    size_t used;
    NumberText input = {.narrow = (const unsigned char *)text, .point = point};
    union { uint64_t bits; double number; } result = {parse_number(input, &used, 0)};
    if (end)
        *end = text ? (char *)text + used : NULL;
    return result.number;
}
CRT double strtod(const char *text, char **end) { return narrow_number(text, end, WxeDecimalPoint(NULL)); }
// For the system's own formats, which do not depend on the locale.
double wxe_strtod_c(const char *text, char **end) { return narrow_number(text, end, '.'); }

CRT double wcstod(const u16 *text, u16 **end) {
    size_t used;
    union { uint64_t bits; double number; } result = {parse_number((NumberText){.wide = text, .point = WxeDecimalPoint(NULL)}, &used, 0)};
    if (end)
        *end = text ? (u16 *)text + used : NULL;
    return result.number;
}
#ifdef _M_IX86
CRT double _wtof(const u16 *text) { return wcstod(text, NULL); }
#endif

CRT float wcstof(const u16 *text, u16 **end) {
    size_t used;
    union { uint32_t bits; float number; } result = {(uint32_t)parse_number((NumberText){.wide = text, .point = WxeDecimalPoint(NULL)}, &used, 1)};
    if (end)
        *end = text ? (u16 *)text + used : NULL;
    return result.number;
}

CRT double atof(const char *text) { return strtod(text, NULL); }
CRT double _strtod_l(const char *text, char **end, const void *locale) {
    (void)locale; // PE32 has the C locale alone
    return narrow_number(text, end, WxeDecimalPoint(locale));
}
#ifdef _M_IX86
// PE32 programs have the C locale alone, as setlocale says. There is nothing to
// store, but a caller takes NULL for a failure.
CRT void *_create_locale(int category, const char *name) {
    static const char c_locale;
    if (category < 0 || category > 5 || !name || (*name && (name[0] != 'C' || name[1])))
        return NULL;
    return (void *)&c_locale;
}
CRT void _free_locale(void *locale) { (void)locale; }
CRT double _wcstod_l(const u16 *text, u16 **end, const void *locale) {
    (void)locale; // PE32 supports only the C locale.
    return wcstod(text, end);
}
#endif
CRT double strtold(const char *text, char **end) { return strtod(text, end); } // long double is double
CRT float strtof(const char *text, char **end) {
    size_t used;
    NumberText input = {.narrow = (const unsigned char *)text, .point = WxeDecimalPoint(NULL)};
    union { uint32_t bits; float number; } result = {(uint32_t)parse_number(input, &used, 1)};
    if (end)
        *end = text ? (char *)text + used : NULL;
    return result.number;
}
