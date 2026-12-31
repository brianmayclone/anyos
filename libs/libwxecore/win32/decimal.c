// SPDX-License-Identifier: MIT
// DECIMAL arithmetic of OLE Automation: 96 bits, a sign and up to 28
// decimal places. Results that do not fit are rounded half to even.
#include <stddef.h>
#include <stdint.h>
#ifdef WXE_HOST_TEST
#define DEC(name, bytes)
#elif defined(_M_IX86)
#define DEC(name, bytes) __pragma(comment(linker, "/export:" #name "=_" #name "@" #bytes)) __stdcall
#else
#define DEC(name, bytes) __declspec(dllexport)
#endif
typedef uint32_t u32;
typedef uint64_t u64;
typedef struct {
    uint16_t reserved;
    uint8_t scale, sign;
    u32 high;
    u64 low;
} Decimal;
_Static_assert(sizeof(Decimal) == 16, "DECIMAL");
enum { LIMBS = 10, MOST_PLACES = 28, NEGATIVE = 0x80 };
#define OVERFLOW 0x8002000au
#define BY_ZERO 0x80020012u
#define BAD_ARGUMENT 0x80070057u

// Little-endian, wide enough for 96 bits times 10^56
typedef struct { u32 n[LIMBS]; } Wide;

static Wide widen(const Decimal *d) {
    Wide w = {{(u32)d->low, (u32)(d->low >> 32), d->high}};
    return w;
}
static int size(const Wide *w) {
    int n = LIMBS;
    while (n && !w->n[n - 1]) --n;
    return n;
}
static void multiply(Wide *w, u32 by) {
    u64 carry = 0;
    for (int i = 0; i < LIMBS; ++i) {
        carry += (u64)w->n[i] * by;
        w->n[i] = (u32)carry;
        carry >>= 32;
    }
}
static u32 divide(Wide *w, u32 by) {
    u64 rest = 0;
    for (int i = size(w); i--;) {
        rest = rest << 32 | w->n[i];
        w->n[i] = (u32)(rest / by);
        rest %= by;
    }
    return (u32)rest;
}
static void shift_places(Wide *w, int places) {
    for (; places >= 9; places -= 9) multiply(w, 1000000000);
    for (; places > 0; --places) multiply(w, 10);
}
static int compare(const Wide *a, const Wide *b) {
    for (int i = LIMBS; i--;)
        if (a->n[i] != b->n[i]) return a->n[i] < b->n[i] ? -1 : 1;
    return 0;
}
static void add(Wide *a, const Wide *b) {
    u64 carry = 0;
    for (int i = 0; i < LIMBS; ++i) {
        carry += (u64)a->n[i] + b->n[i];
        a->n[i] = (u32)carry;
        carry >>= 32;
    }
}
static void subtract(Wide *a, const Wide *b) {
    u64 borrow = 0;
    for (int i = 0; i < LIMBS; ++i) {
        u64 x = (u64)a->n[i] - b->n[i] - borrow;
        a->n[i] = (u32)x;
        borrow = x >> 63;
    }
}
static void increment(Wide *w) {
    for (int i = 0; i < LIMBS && !++w->n[i]; ++i) {}
}

// Remove the given number of places at least, and more until 96 bits are
// enough. `sticky` tells that something was cut off before.
static u32 settle(Wide *w, int scale, int least, int sticky, int sign, Decimal *out) {
    u32 digit = 0;
    int gone = 0;
    while (scale > least || size(w) > 3) {
        if (!scale) return OVERFLOW;
        sticky |= !!digit;
        digit = divide(w, 10);
        --scale;
        gone = 1;
    }
    if (gone && (digit > 5 || (digit == 5 && (sticky || w->n[0] & 1)))) {
        increment(w);
        if (size(w) > 3) return settle(w, scale, least, 0, sign, out);
    }
    out->scale = (uint8_t)scale;
    out->sign = (uint8_t)sign;
    out->high = w->n[2];
    out->low = (u64)w->n[1] << 32 | w->n[0];
    return 0;
}
static int valid(const Decimal *d) { return d->scale <= MOST_PLACES && !(d->sign & ~NEGATIVE); }

static u32 sum(const Decimal *a, const Decimal *b, int flip, Decimal *out) {
    if (!valid(a) || !valid(b)) return BAD_ARGUMENT;
    Wide x = widen(a), y = widen(b);
    int scale = a->scale > b->scale ? a->scale : b->scale, sign = a->sign;
    shift_places(&x, scale - a->scale);
    shift_places(&y, scale - b->scale);
    if (a->sign == (b->sign ^ flip)) add(&x, &y);
    else if (compare(&x, &y) >= 0) subtract(&x, &y);
    else {
        subtract(&y, &x);
        x = y;
        sign ^= NEGATIVE;
    }
    return settle(&x, scale, scale, 0, size(&x) ? sign : 0, out);
}
u32 DEC(VarDecAdd, 12) VarDecAdd(const Decimal *a, const Decimal *b, Decimal *out) { return sum(a, b, 0, out); }
u32 DEC(VarDecSub, 12) VarDecSub(const Decimal *a, const Decimal *b, Decimal *out) { return sum(a, b, NEGATIVE, out); }

u32 DEC(VarDecMul, 12) VarDecMul(const Decimal *a, const Decimal *b, Decimal *out) {
    if (!valid(a) || !valid(b)) return BAD_ARGUMENT;
    Wide x = widen(a), y = widen(b), product = {{0}};
    for (int i = 0; i < 3; ++i) {
        u64 carry = 0;
        for (int j = 0; j < 4; ++j) {
            carry += (u64)x.n[i] * y.n[j] + product.n[i + j];
            product.n[i + j] = (u32)carry;
            carry >>= 32;
        }
    }
    int scale = a->scale + b->scale;
    if (!size(&product)) scale = 0;
    return settle(&product, scale, scale < MOST_PLACES ? scale : MOST_PLACES, 0,
                  size(&product) ? a->sign ^ b->sign : 0, out);
}

// Quotient in `a`, true if something is left over
static int quotient(Wide *a, const Wide *b) {
    Wide rest = {{0}}, result = {{0}};
    for (int bit = size(a) * 32; bit--;) {
        for (int i = LIMBS; --i;) rest.n[i] = rest.n[i] << 1 | rest.n[i - 1] >> 31;
        rest.n[0] = rest.n[0] << 1 | (a->n[bit / 32] >> bit % 32 & 1);
        if (compare(&rest, b) >= 0) {
            subtract(&rest, b);
            result.n[bit / 32] |= 1u << bit % 32;
        }
    }
    *a = result;
    return !!size(&rest);
}
u32 DEC(VarDecDiv, 12) VarDecDiv(const Decimal *a, const Decimal *b, Decimal *out) {
    if (!valid(a) || !valid(b)) return BAD_ARGUMENT;
    Wide divisor = widen(b), x = widen(a);
    if (!size(&divisor)) return BY_ZERO;
    int scale = a->scale - b->scale, sign = a->sign ^ b->sign;
    if (scale < 0) {
        shift_places(&x, -scale);
        scale = 0;
    }
    Wide exact = x;
    if (!quotient(&exact, &divisor)) return settle(&exact, scale, scale, 0, size(&exact) ? sign : 0, out);
    // One place more than a result can have, so that rounding happens once.
    shift_places(&x, MOST_PLACES + 1 - scale);
    int sticky = quotient(&x, &divisor);
    Decimal d;
    u32 status = settle(&x, MOST_PLACES + 1, MOST_PLACES, sticky, sign, &d);
    if (status) return status;
    x = widen(&d);
    if (!size(&x)) d.sign = 0;
    // The shortest form of the digits
    while (d.scale) {
        Wide shorter = x;
        if (divide(&shorter, 10)) break;
        x = shorter;
        --d.scale;
    }
    return settle(&x, d.scale, d.scale, 0, d.sign, out);
}

static int order(const Decimal *a, const Decimal *b) {
    Wide x = widen(a), y = widen(b);
    int sx = size(&x) ? a->sign ? -1 : 1 : 0, sy = size(&y) ? b->sign ? -1 : 1 : 0;
    if (sx != sy) return sx < sy ? -1 : 1;
    if (a->scale < b->scale) shift_places(&x, b->scale - a->scale);
    else shift_places(&y, a->scale - b->scale);
    return compare(&x, &y) * sx;
}
// VARCMP_LT, VARCMP_EQ and VARCMP_GT
u32 DEC(VarDecCmp, 8) VarDecCmp(const Decimal *a, const Decimal *b) { return (u32)(order(a, b) + 1); }

u32 DEC(VarDecAbs, 8) VarDecAbs(const Decimal *in, Decimal *out) {
    *out = *in;
    out->sign = 0;
    return 0;
}
u32 DEC(VarDecNeg, 8) VarDecNeg(const Decimal *in, Decimal *out) {
    *out = *in;
    out->sign ^= NEGATIVE;
    return 0;
}
u32 DEC(VarDecRound, 12) VarDecRound(const Decimal *in, int places, Decimal *out) {
    if (places < 0 || !valid(in)) return BAD_ARGUMENT;
    Wide w = widen(in);
    return settle(&w, in->scale, in->scale < places ? in->scale : places, 0, in->sign, out);
}
static u32 whole(const Decimal *in, int down, Decimal *out) {
    if (!valid(in)) return BAD_ARGUMENT;
    Wide w = widen(in);
    int rest = 0;
    for (int i = 0; i < in->scale; ++i) rest |= !!divide(&w, 10);
    if (rest && down && in->sign) increment(&w);
    return settle(&w, 0, 0, 0, size(&w) ? in->sign : 0, out);
}
u32 DEC(VarDecFix, 8) VarDecFix(const Decimal *in, Decimal *out) { return whole(in, 0, out); }
u32 DEC(VarDecInt, 8) VarDecInt(const Decimal *in, Decimal *out) { return whole(in, 1, out); }

// ---- From other types
static u32 from_integer(u64 magnitude, int negative, int scale, Decimal *out) {
    out->scale = (uint8_t)scale;
    out->sign = negative ? NEGATIVE : 0;
    out->high = 0;
    out->low = magnitude;
    return 0;
}
static u32 from_signed(int64_t v, int scale, Decimal *out) {
    return from_integer(v < 0 ? 0 - (u64)v : (u64)v, v < 0, scale, out);
}
u32 DEC(VarDecFromI1, 8) VarDecFromI1(int8_t v, Decimal *out) { return from_signed(v, 0, out); }
u32 DEC(VarDecFromI2, 8) VarDecFromI2(int16_t v, Decimal *out) { return from_signed(v, 0, out); }
u32 DEC(VarDecFromI4, 8) VarDecFromI4(int32_t v, Decimal *out) { return from_signed(v, 0, out); }
u32 DEC(VarDecFromI8, 12) VarDecFromI8(int64_t v, Decimal *out) { return from_signed(v, 0, out); }
u32 DEC(VarDecFromUI1, 8) VarDecFromUI1(uint8_t v, Decimal *out) { return from_integer(v, 0, 0, out); }
u32 DEC(VarDecFromUI2, 8) VarDecFromUI2(uint16_t v, Decimal *out) { return from_integer(v, 0, 0, out); }
u32 DEC(VarDecFromUI4, 8) VarDecFromUI4(u32 v, Decimal *out) { return from_integer(v, 0, 0, out); }
u32 DEC(VarDecFromUI8, 12) VarDecFromUI8(u64 v, Decimal *out) { return from_integer(v, 0, 0, out); }
u32 DEC(VarDecFromCy, 12) VarDecFromCy(int64_t v, Decimal *out) { return from_signed(v, 4, out); }
u32 DEC(VarDecFromBool, 8) VarDecFromBool(int16_t v, Decimal *out) { return from_signed(v ? -1 : 0, 0, out); }

static double power(int n) {
    static const double tens[] = {1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14,
                                  1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22, 1e23, 1e24, 1e25, 1e26, 1e27, 1e28};
    return tens[n];
}
// Keeps the digits the type can hold: 7 of a float, 15 of a double.
static u32 from_real(double v, int digits, Decimal *out) {
    u64 bits;
    __builtin_memcpy(&bits, &v, 8);
    int exponent = (int)(bits >> 52 & 0x7ff) - 1022, negative = (int)(bits >> 63);
    if (exponent < -94) return from_integer(0, 0, 0, out);
    if (exponent > 96) return OVERFLOW;
    double x = negative ? -v : v;
    int places = digits - 1 - (exponent * 19728 >> 16);
    if (places >= 0) {
        if (places > MOST_PLACES) places = MOST_PLACES;
        x *= power(places);
    } else if (places != -1 || x >= power(digits)) x /= power(-places);
    else places = 0;
    if (x < power(digits - 1) && places < MOST_PLACES) {
        x *= 10;
        ++places;
    }
    u64 mantissa = (u64)(int64_t)x;
    x -= (double)(int64_t)mantissa;
    if (x > .5 || (x == .5 && mantissa & 1)) ++mantissa;
    if (!mantissa) return from_integer(0, 0, 0, out);
    if (places < 0) {
        Wide w = {{(u32)mantissa, (u32)(mantissa >> 32)}};
        shift_places(&w, -places);
        return settle(&w, 0, 0, 0, negative ? NEGATIVE : 0, out);
    }
    while (places && !(mantissa % 10)) mantissa /= 10, --places;
    return from_integer(mantissa, negative, places, out);
}
u32 DEC(VarDecFromR4, 8) VarDecFromR4(float v, Decimal *out) { return from_real(v, 7, out); }
u32 DEC(VarDecFromR8, 12) VarDecFromR8(double v, Decimal *out) { return from_real(v, 15, out); }
u32 DEC(VarDecFromDate, 12) VarDecFromDate(double v, Decimal *out) { return from_real(v, 15, out); }
u32 DEC(VarDecCmpR8, 12) VarDecCmpR8(const Decimal *a, double v) {
    Decimal b = {0};
    if (from_real(v, 15, &b)) return v < 0 ? 2 : 0;
    return VarDecCmp(a, &b);
}

// ---- To other types
static double real(const Decimal *d) {
    double v = (double)d->low + (double)d->high * 18446744073709551616.0;
    v /= power(d->scale <= MOST_PLACES ? d->scale : 0);
    return d->sign ? -v : v;
}
u32 DEC(VarR8FromDec, 8) VarR8FromDec(const Decimal *in, double *out) {
    *out = real(in);
    return 0;
}
u32 DEC(VarDateFromDec, 8) VarDateFromDec(const Decimal *in, double *out) { return VarR8FromDec(in, out); }
u32 DEC(VarR4FromDec, 8) VarR4FromDec(const Decimal *in, float *out) {
    *out = (float)real(in);
    return 0;
}
static u32 integer(const Decimal *in, u64 most_negative, u64 most, u64 *out) {
    Decimal d;
    u32 status = VarDecRound(in, 0, &d);
    if (status) return status;
    if (d.high || d.low > (d.sign ? most_negative : most)) return OVERFLOW;
    *out = d.sign ? 0 - d.low : d.low;
    return 0;
}
#define TO(name, type, least, most) \
u32 DEC(Var##name##FromDec, 8) Var##name##FromDec(const Decimal *in, type *out) { \
    u64 v; \
    u32 status = integer(in, least, most, &v); \
    if (!status) *out = (type)v; \
    return status; \
}
TO(I1, int8_t, 0x80, 0x7f)
TO(I2, int16_t, 0x8000, 0x7fff)
TO(I4, int32_t, 0x80000000u, 0x7fffffff)
TO(I8, int64_t, 0x8000000000000000u, 0x7fffffffffffffff)
TO(UI1, uint8_t, 0, 0xff)
TO(UI2, uint16_t, 0, 0xffff)
TO(UI4, u32, 0, 0xffffffffu)
TO(UI8, u64, 0, UINT64_MAX)
u32 DEC(VarCyFromDec, 8) VarCyFromDec(const Decimal *in, int64_t *out) {
    static const Decimal unit = {0, 0, 0, 0, 10000};
    Decimal d;
    u32 status = VarDecRound(in, 4, &d);
    if (!status) status = VarDecMul(&d, &unit, &d);
    return status ? status : VarI8FromDec(&d, out);
}
u32 DEC(VarBoolFromDec, 8) VarBoolFromDec(const Decimal *in, int16_t *out) {
    *out = in->high || in->low ? -1 : 0;
    return 0;
}
