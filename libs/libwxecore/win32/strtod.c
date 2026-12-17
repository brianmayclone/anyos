// SPDX-License-Identifier: MIT
// C-locale UCRT conversion. Build a bounded integer ratio, then round it
// directly to binary64 so the caller's x87 precision cannot round it twice.
#include "runtime.h"
extern int *_errno(void);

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

static uint64_t convert(Integer *n, int digits, int hex, int64_t power, int sticky) {
    if (!digits)
        return 0;
    Integer d = {1, {1}};
    if (!hex) {
        // Split each factor ten into 5 and 2. Bound all subsequent work
        // even on input containing an arbitrarily large written exponent.
        if (power + digits > 309)
            return range_error(INFINITY_BITS);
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
    if (power > 1023)
        return range_error(INFINITY_BITS);
    if (power < -1075)
        return range_error(0);
    int bits = power < -1022 ? (int)power + 1075 : 53;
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
    if (power < -1022)
        return range_error(mantissa);
    // The leading one adds one to the biased exponent. A carry from
    // rounding also propagates through the exponent by this addition.
    uint64_t value = ((uint64_t)(power + 1022) << 52) + mantissa;
    return value == INFINITY_BITS ? range_error(value) : value;
}

static int digit(unsigned char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    c |= 32;
    return c >= 'a' && c <= 'f' ? c - 'a' + 10 : 16;
}

static int prefix(const char *text, const char *lower) {
    while (*lower)
        if ((*text++ | 32) != *lower++)
            return 0;
    return 1;
}

CRT double strtod(const char *text, char **end) {
    if (end)
        *end = (char *)text;
    if (!text) {
        *_errno() = 22;
        return 0;
    }
    const char *p = text;
    while (*p == ' ' || (*p >= '\t' && *p <= '\r'))
        ++p;
    int minus = *p == '-';
    if (minus || *p == '+')
        ++p;
    union { uint64_t bits; double number; } out;
    if (prefix(p, "inf")) {
        p += prefix(p + 3, "inity") ? 8 : 3;
        out.bits = INFINITY_BITS;
    } else if (prefix(p, "nan")) {
        p += 3;
        if (*p == '(') {
            const char *q = p + 1;
            while ((*q >= '0' && *q <= '9') || ((*q | 32) >= 'a' && (*q | 32) <= 'z') || *q == '_')
                ++q;
            if (*q == ')')
                p = q + 1;
        }
        out.bits = UINT64_C(0x7ff8000000000000);
    } else {
        int hex = *p == '0' && (p[1] | 32) == 'x' &&
                  (digit(p[2]) < 16 || (p[2] == '.' && digit(p[3]) < 16));
        int radix = hex ? 16 : 10, step = hex ? 4 : 1;
        if (hex)
            p += 2;
        Integer n = {0};
        int point = 0, any = 0, digits = 0, sticky = 0;
        int64_t power = 0;
        for (;; ++p) {
            if (*p == '.' && !point) {
                point = 1;
                continue;
            }
            int v = digit(*p);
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
        if ((*p | 32) == (hex ? 'p' : 'e')) {
            const char *q = p + 1;
            int negative = *q == '-';
            if (negative || *q == '+')
                ++q;
            if (digit(*q) < 10) {
                int64_t e = 0;
                do {
                    if (e < (INT64_C(1) << 35))
                        e = e * 10 + (*q - '0');
                    ++q;
                } while (digit(*q) < 10);
                power += negative ? -e : e;
                p = q;
            }
        }
        out.bits = convert(&n, digits, hex, power, sticky);
    }
    if (end)
        *end = (char *)p;
    if (minus)
        out.bits |= UINT64_C(1) << 63;
    return out.number;
}
