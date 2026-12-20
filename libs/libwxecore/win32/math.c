// SPDX-License-Identifier: MIT
// PE32/PE32+ CRT elementary functions. Keep the product y*log2(x) in extended
// precision through range reduction. This avoids overflow in the product
// and keeps results near powers of two accurate for large exponents.
#include "dispatcher.h"
#ifndef _M_IX86
#define CRT __declspec(dllexport)
#endif
DISPATCH_IMPORT int *_errno(void);

typedef union { double x; uint64_t bits; } Real;
#define SIGN (UINT64_C(1) << 63)
#define INF UINT64_C(0x7ff0000000000000)

static double range(double value) {
    *_errno() = 34;
    return value;
}
static double domain(void) {
    *_errno() = 33;
    return __builtin_nan("");
}

// Split the binary exponent into an integer scale and a fractional
// argument to F2XM1 in [-1,1]. Preserve the caller's x87 control word.
static double exponential(double x, double y, int natural) {
    u16 saved;
    double out;
    __asm__ volatile("fnstcw %0" : "=m"(saved));
    u16 extended = saved | 0x300;
    __asm__ volatile("fldcw %1; fldl %2; testl %4,%4; jz 1f;"
                     "fldl2e; fmulp; jmp 2f;"
                     "1: fldl %3; fyl2x;"
                     "2: fld %%st(0); frndint; fxch %%st(1); fsub %%st(1),%%st(0);"
                     "f2xm1; fld1; faddp; fscale; fstp %%st(1); fstpl %0; fldcw %5"
                     : "=m"(out)
                     : "m"(extended), "m"(y), "m"(x), "r"(natural), "m"(saved)
                     : "cc", "st", "st(1)", "st(2)");
    if (out == 0 || out == __builtin_inf())
        return range(out);
    return out;
}

CRT double exp(double x) {
    if (x != x || x == __builtin_inf())
        return x;
    if (x == -__builtin_inf())
        return 0;
    return exponential(0, x, 1);
}

CRT double pow(double x, double y) {
    if (y == 0 || x == 1)
        return 1;
    if (x != x || y != y)
        return x + y;
    Real base = {.x = x}, exponent = {.x = y};
    int negative = (base.bits & SIGN) != 0;
    base.bits &= ~SIGN;
    exponent.bits &= ~SIGN;
    if (exponent.bits == INF) {
        if (base.x == 1)
            return 1;
        return (base.x > 1) == (y > 0) ? __builtin_inf() : 0;
    }
    // A negative base needs an integral exponent. Its lowest integer bit
    // also determines the sign of results for signed zeros and infinities.
    int odd = 0;
    if (negative) {
        int e = (int)(exponent.bits >> 52) - 1023;
        if (e <= 52) {
            uint64_t bit = UINT64_C(1) << (52 - (e < 0 ? 0 : e));
            if (e < 0 || (exponent.bits & (bit - 1))) {
                if (base.bits && base.bits != INF)
                    return domain();
            } else {
                odd = e == 0 || (exponent.bits & bit) != 0;
            }
        }
    }
    double v;
    if (!base.bits)
        v = y > 0 ? 0 : range(__builtin_inf());
    else if (base.bits == INF)
        v = y > 0 ? __builtin_inf() : 0;
    else if (y == 1)
        v = base.x;
    else
        v = exponential(base.x, y, 0);
    return odd ? -v : v;
}

CRT float powf(float x, float y) {
    double value = pow(x, y);
    float narrow = (float)value;
    if (((Real){.x = value}.bits & ~SIGN) < INF && value != 0 &&
        (narrow == 0 || __builtin_isinf(narrow)))
        *_errno() = 34;
    return narrow;
}

static double logarithm(double x, int decimal) {
    if (x < 0)
        return domain();
    if (x == 0)
        return range(-__builtin_inf());
    double out;
    if (decimal)
        __asm__ volatile("fldlg2; fldl %1; fyl2x; fstpl %0" : "=m"(out) : "m"(x) : "st", "st(1)");
    else
        __asm__ volatile("fldln2; fldl %1; fyl2x; fstpl %0" : "=m"(out) : "m"(x) : "st", "st(1)");
    return out;
}
CRT double log(double x) { return logarithm(x, 0); }
CRT double log10(double x) { return logarithm(x, 1); }

// Keep the x87 control-word change local to the
// rounding instruction so a caller's rounding mode survives the call.
int _fltused = 0;
static double integral(double x, u16 mode) {
    u16 saved;
    double out;
    __asm__ volatile("fnstcw %0" : "=m"(saved));
    u16 control = (saved & ~0xc00) | mode;
    __asm__ volatile("fldcw %1; fldl %2; frndint; fstpl %0; fldcw %3"
                     : "=m"(out)
                     : "m"(control), "m"(x), "m"(saved)
                     : "st");
    return out;
}
CRT double ceil(double x) { return integral(x, 0x800); }
CRT double floor(double x) { return integral(x, 0x400); }
CRT int _isnan(double x) { return ((Real){.x = x}.bits & ~SIGN) > INF; }
CRT int _finite(double x) { return ((Real){.x = x}.bits & ~SIGN) < INF; }
CRT double sqrt(double x) {
    if (x < 0) return domain();
    double out;
    __asm__ volatile("fldl %1; fsqrt; fstpl %0" : "=m"(out) : "m"(x) : "st");
    return out;
}
CRT float floorf(float x) { return (float)integral(x, 0x400); }

// The UCRT returns the sign in bit 15, including for signed zero and NaN.
// Classify in integer registers so a subnormal is not flushed to zero.
typedef union { float x; u32 bits; } Single;
CRT int _fdsign(float x) {
    return ((Single){.x = x}.bits >> 16) & 0x8000;
}
CRT short _dclass(double x) {
    uint64_t magnitude = (Real){.x = x}.bits & ~SIGN;
    if (magnitude < (UINT64_C(1) << 52))
        return magnitude ? -2 : 0;
    if (magnitude < INF)
        return -1;
    return magnitude == INF ? 1 : 2;
}
CRT short _fdclass(float x) {
    u32 magnitude = (Single){.x = x}.bits & 0x7fffffffu;
    if (magnitude < 0x00800000u)
        return magnitude ? -2 : 0; // subnormal or zero
    if (magnitude < 0x7f800000u)
        return -1; // normal
    return magnitude == 0x7f800000u ? 1 : 2; // infinity or NaN
}
CRT double round(double x) {
    double whole = integral(x, 0xc00);
    if (whole == x)
        return whole;
    double fraction = x - whole;
    if (fraction >= 0.5)
        return whole + 1;
    if (fraction <= -0.5)
        return whole - 1;
    return whole;
}
