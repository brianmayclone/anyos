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

// FLT_ROUNDS follows the active arithmetic unit for each Windows ABI.
// The control registers encode nearest, down, up, truncate in that order.
CRT int __fpe_flt_rounds(void) {
    static const int modes[] = {1, 3, 2, 0};
#ifdef _M_IX86
    u16 word;
    __asm__ volatile("fnstcw %0" : "=m"(word));
    return modes[(word >> 10) & 3];
#else
    uint32_t mxcsr;
    __asm__ volatile("stmxcsr %0" : "=m"(mxcsr));
    return modes[(mxcsr >> 13) & 3];
#endif
}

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

static float narrow_result(double value) {
    float narrow = (float)value;
    if (((Real){.x = value}.bits & ~SIGN) < INF && value != 0 &&
        (narrow == 0 || __builtin_isinf(narrow)))
        *_errno() = 34;
    return narrow;
}

CRT double exp2(double x) { return pow(2.0, x); }
CRT float exp2f(float x) { return narrow_result(exp2(x)); }
CRT float powf(float x, float y) { return narrow_result(pow(x, y)); }
CRT float expf(float x) { return narrow_result(exp(x)); }

// Decompose by bits so even the smallest subnormal is normalized without
// a floating-point operation that could flush it to zero.
CRT double frexp(double x, int *exponent) {
    Real v = {.x = x};
    uint64_t magnitude = v.bits & ~SIGN;
    *exponent = 0;
    if (!magnitude || magnitude >= INF)
        return x;
    int encoded = (int)(magnitude >> 52);
    if (!encoded) {
        encoded = 1;
        while (magnitude < (UINT64_C(1) << 52)) {
            magnitude <<= 1;
            --encoded;
        }
    }
    *exponent = encoded - 1022;
    v.bits = (v.bits & SIGN) | (UINT64_C(1022) << 52) | (magnitude & ~(SIGN | INF));
    return v.x;
}

CRT float frexpf(float x, int *exponent) {
    return (float)frexp((double)x, exponent);
}

CRT double copysign(double x, double sign) {
    Real v = {.x = x}, s = {.x = sign};
    v.bits = (v.bits & ~SIGN) | (s.bits & SIGN);
    return v.x;
}

CRT float copysignf(float x, float sign) {
    union { float x; uint32_t bits; } v = {.x = x}, s = {.x = sign};
    v.bits = (v.bits & 0x7fffffffu) | (s.bits & 0x80000000u);
    return v.x;
}

// Clear the fractional bits directly to avoid changing the rounding mode.
CRT double modf(double x, double *whole) {
    Real v = {.x = x};
    uint64_t magnitude = v.bits & ~SIGN;
    int exponent = (int)(magnitude >> 52) - 1023;
    if (exponent < 0) {
        *whole = copysign(0., x);
        return x;
    }
    if (exponent >= 52) {
        *whole = x;
        return magnitude > INF ? x : copysign(0., x);
    }
    v.bits &= ~((UINT64_C(1) << (52 - exponent)) - 1);
    *whole = v.x;
    return v.x == x ? copysign(0., x) : x - v.x;
}

CRT float modff(float x, float *whole) {
    double integer;
    double fraction = modf(x, &integer);
    *whole = (float)integer;
    return (float)fraction;
}

CRT double ldexp(double x, int n) {
    if (x == 0 || !__builtin_isfinite(x))
        return x;
    // FSCALE applies the exact integral power of two, including for
    // subnormal inputs. Store once at double precision for rounding.
    double out;
    __asm__ volatile("fildl %2; fldl %1; fscale; fstp %%st(1); fstpl %0"
                     : "=m"(out) : "m"(x), "m"(n) : "st", "st(1)");
    return out == 0 || __builtin_isinf(out) ? range(out) : out;
}
CRT double scalbn(double x, int n) { return ldexp(x, n); }

static double logarithm(double x, int base) {
    if (x < 0)
        return domain();
    if (x == 0)
        return range(-__builtin_inf());
    double out;
    if (base == 2)
        __asm__ volatile("fld1; fldl %1; fyl2x; fstpl %0" : "=m"(out) : "m"(x) : "st", "st(1)");
    else if (base == 10)
        __asm__ volatile("fldlg2; fldl %1; fyl2x; fstpl %0" : "=m"(out) : "m"(x) : "st", "st(1)");
    else
        __asm__ volatile("fldln2; fldl %1; fyl2x; fstpl %0" : "=m"(out) : "m"(x) : "st", "st(1)");
    return out;
}
CRT double log2(double x) { return logarithm(x, 2); }
CRT float log2f(float x) { return (float)logarithm(x, 2); }
CRT double log(double x) { return logarithm(x, 0); }
#ifndef _M_IX86
CRT float logf(float x) { return (float)logarithm(x, 0); }
#endif
CRT double log10(double x) { return logarithm(x, 10); }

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

// Round with the active mode of the SSE unit. Adding 2^52 leaves no room for
// a fraction; copysign keeps the sign of a zero result.
CRT double nearbyint(double x) {
    volatile double big = 0x1p52;
    double size = __builtin_fabs(x);
    if (!(size < big)) return x;
    volatile double sum = x < 0 ? x - big : x + big;
    return __builtin_copysign(x < 0 ? sum + big : sum - big, x);
}
CRT float nearbyintf(float x) { return (float)nearbyint(x); }
CRT double fabs(double x) { return __builtin_fabs(x); }

// Neighbouring values differ by one in their magnitude bits.
CRT double nextafter(double x, double y) {
    if (x != x || y != y) return x + y;
    if (x == y) return y;
    Real r = {.x = x};
    if (x == 0) {
        r.bits = 1 | ((Real){.x = y}.bits & SIGN);
        return r.x;
    }
    r.bits += (x < y) == (x > 0) ? 1 : -1;
    return (r.bits & ~SIGN) == INF ? range(r.x) : r.x;
}
CRT float nextafterf(float x, float y) {
    union { float x; uint32_t bits; } r = {x}, to = {y};
    if (x != x || y != y) return x + y;
    if (x == y) return y;
    if (x == 0) {
        r.bits = 1 | (to.bits & 0x80000000u);
        return r.x;
    }
    r.bits += (x < y) == (x > 0) ? 1 : -1;
    if ((r.bits & 0x7fffffff) == 0x7f800000) *_errno() = 34;
    return r.x;
}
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
CRT short _dtest(const double *x) { return _dclass(*x); }
#ifdef _M_IX86
// Microsoft long double uses the same binary64 representation as double.
CRT short _ldtest(const double *x) { return _dtest(x); }
#endif
CRT short _fdclass(float x) {
    u32 magnitude = (Single){.x = x}.bits & 0x7fffffffu;
    if (magnitude < 0x00800000u)
        return magnitude ? -2 : 0; // subnormal or zero
    if (magnitude < 0x7f800000u)
        return -1; // normal
    return magnitude == 0x7f800000u ? 1 : 2; // infinity or NaN
}
CRT int _dsign(double x) { return ((Real){.x = x}.bits >> 48) & 0x8000; }
CRT double trunc(double x) { return integral(x, 0xc00); }
CRT float truncf(float x) {
    Single value = {.x = x};
    int exp = (int)((value.bits >> 23) & 255) - 127;
    if (exp < 0)
        value.bits &= 0x80000000u;
    else if (exp < 23)
        value.bits &= ~((1u << (23 - exp)) - 1);
    return value.x;
}

// MSVCRT distinguishes the sign of zero, subnormals and infinity as
// well as quiet/signalling NaNs. Never compare the operand as a float.
CRT int _fpclass(double x) {
    uint64_t bits = (Real){.x = x}.bits;
    uint64_t mag = bits & ~SIGN;
    if (mag > INF) return mag & (UINT64_C(1) << 51) ? 2 : 1;
    if (mag == INF) return bits & SIGN ? 4 : 512;
    if (mag >= (UINT64_C(1) << 52)) return bits & SIGN ? 8 : 256;
    if (mag) return bits & SIGN ? 16 : 128;
    return bits & SIGN ? 32 : 64;
}

// Reduce to [0.5, 4) so the cubic terms in Halley's iteration never
// overflow or underflow, even at the ends of the binary64 range.
CRT double cbrt(double x) {
    uint64_t bits = (Real){.x = x}.bits;
    if (!(bits & ~SIGN) || (bits & ~SIGN) >= INF) return x;
    int e;
    double m = frexp((Real){.bits = bits & ~SIGN}.x, &e);
    while (e % 3) { m *= 2; --e; }
    double y = 1;
    for (int i = 0; i < 5; ++i) {
        double cube = y * y * y;
        y += y * (m - cube) / (cube + cube + m);
    }
    return ldexp(bits & SIGN ? -y : y, e / 3);
}
CRT short _fdtest(const float *x) { return _fdclass(*x); }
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

#ifndef _M_IX86
CRT float roundf(float x) { return (float)round(x); }
CRT long lround(double x) {
    double value = round(x);
    // Windows long remains 32 bits on Win64. Check before narrowing,
    // including NaN and infinity, to avoid undefined C conversions.
    if (!(value >= -2147483648.0 && value <= 2147483647.0)) {
        *_errno() = 33;
        return INT32_MIN;
    }
    return (long)value;
}
CRT long lroundf(float x) { return lround(x); }
CRT float sqrtf(float x) { return (float)sqrt(x); }
#endif

// Reduce a positive argument to the nearest multiple of pi/2. FSIN's
// internal constant only has 66 bits, and FSIN leaves |x| >= 2^63 alone.
// Multiply the binary64 significand by floor((2/pi)*2^1216), least
// significant word first. Even at DBL_MAX this leaves 192 guard bits.
static unsigned reduce_angle(double *value) {
    static const u32 reciprocal[38] = {
        0xfc7b6bab, 0x56033046, 0x1f8d5d08, 0x6bfb5fb1, 0x8a5292ea, 0x3d0739f7,
        0xebe5f17b, 0x7527bac7, 0x9e5fea2d, 0x4f463f66, 0x27cb09b7, 0x6d367ecf,
        0x5a0a6d1f, 0xef2f118b, 0xde05980f, 0x1ff897ff, 0xbdf9283b, 0x9c845f8b,
        0x835339f4, 0x3991d639, 0xb45f7e41, 0xe99c7026, 0x2ebb4484, 0xe88235f5,
        0xb129a73e, 0xfe1deb1c, 0x09d1921c, 0x06492eea, 0x424dd2e0, 0xb7246e3a,
        0xdebbc561, 0xfe5163ab, 0x3c439041, 0xdb629599, 0xf534ddc0, 0xfc2757d1,
        0x4e441529, 0xa2f9836e,
    };
    Real input = {.x = *value};
    unsigned point = 1216 + 52 + 1023 - (input.bits >> 52);
    u32 product[40] = {0};
    u32 mantissa[] = {(u32)input.bits, ((input.bits >> 32) & 0xfffff) | 0x100000};
    for (unsigned i = 0; i < 2; ++i) {
        uint64_t carry = 0;
        for (unsigned j = 0; j < 38; ++j) {
            carry += (uint64_t)mantissa[i] * reciprocal[j] + product[i+j];
            product[i+j] = (u32)carry;
            carry >>= 32;
        }
        product[i+38] = (u32)carry;
    }
    unsigned quadrant = (product[point/32] >> (point%32)) & 1;
    quadrant |= ((product[(point+1)/32] >> ((point+1)%32)) & 1) << 1;
    unsigned up = (product[(point-1)/32] >> ((point-1)%32)) & 1;
    // Complement before conversion to avoid cancellation near a multiple.
    uint64_t fraction = 0;
    int skipped = 0;
    for (unsigned bit = point; bit && !(fraction >> 62);) {
        --bit;
        fraction = fraction * 2 + (((product[bit/32] >> (bit%32)) & 1) ^ up);
        ++skipped;
    }
    Real scale = {.bits = (uint64_t)(1023 - skipped) << 52};
    *value = (double)(int64_t)fraction * scale.x * (up ? -0x1.921fb54442d18p0 : 0x1.921fb54442d18p0);
    return (quadrant + up) & 3;
}

static double trig(double x, int op) {
    if (!_finite(x))
        return _isnan(x) ? x : domain();
    Real magnitude = {.bits = (Real){.x = x}.bits & ~SIGN};
    unsigned q = magnitude.x > 0x1.921fb54442d18p-1 ? reduce_angle(&magnitude.x) : 0;
    double s, c;
    __asm__ volatile("fldl %2; fsincos; fstpl %1; fstpl %0"
                     : "=m"(s), "=m"(c) : "m"(magnitude.x) : "st", "st(1)");
    if (q & 1) {
        double old = s;
        s = c;
        c = -old;
    }
    if (q & 2) { s = -s; c = -c; }
    if ((Real){.x = x}.bits & SIGN) s = -s;
    return op == 0 ? s : op == 1 ? c : s / c;
}

CRT double sin(double x) { return trig(x, 0); }
CRT double cos(double x) { return trig(x, 1); }
CRT double tan(double x) { return trig(x, 2); }
CRT double atan2(double y, double x) {
    double out;
    __asm__ volatile("fldl %1; fldl %2; fpatan; fstpl %0"
                     : "=m"(out) : "m"(y), "m"(x) : "st", "st(1)");
    return out;
}
CRT double atan(double x) { return atan2(x, 1); }
CRT double asin(double x) {
    if (x < -1 || x > 1) return domain();
    return atan2(x, sqrt((1 - x) * (1 + x)));
}
CRT double acos(double x) {
    if (x < -1 || x > 1) return domain();
    return atan2(sqrt((1 - x) * (1 + x)), x);
}

CRT double fmod(double x, double y) {
    if (_isnan(x) || _isnan(y)) return x + y;
    if (!_finite(x) || y == 0) return domain();
    if (!_finite(y)) return x;
    double out;
    __asm__ volatile("fldl %2; fldl %1; 1: fprem; fnstsw %%ax; testw $0x400, %%ax;"
                     "jnz 1b; fstpl %0; fstp %%st(0)"
                     : "=m"(out) : "m"(x), "m"(y) : "ax", "cc", "st", "st(1)");
    return out;
}

CRT float sinf(float x) { return (float)sin(x); }
CRT float cosf(float x) { return (float)cos(x); }
CRT float tanf(float x) { return (float)tan(x); }
CRT float atanf(float x) { return (float)atan(x); }
CRT float asinf(float x) { return (float)asin(x); }
CRT float acosf(float x) { return (float)acos(x); }
CRT float atan2f(float y, float x) { return (float)atan2(y, x); }
// A single NaN is ignored. Prefer the corresponding signed zero on ties.
CRT float fminf(float x, float y) {
    if (x != x) return y;
    if (y != y) return x;
    return x < y || (x == y && __builtin_signbit(x)) ? x : y;
}
CRT float fmaxf(float x, float y) {
    if (x != x) return y;
    if (y != y) return x;
    return x > y || (x == y && !__builtin_signbit(x)) ? x : y;
}
// The same for double.
CRT double fmin(double x, double y) {
    if (x != x) return y;
    if (y != y) return x;
    return x < y || (x == y && __builtin_signbit(x)) ? x : y;
}
CRT double fmax(double x, double y) {
    if (x != x) return y;
    if (y != y) return x;
    return x > y || (x == y && !__builtin_signbit(x)) ? x : y;
}
CRT float fmodf(float x, float y) { return (float)fmod(x, y); }

// long has 32 bits; out of range and NaN give the indefinite integer.
CRT long lrint(double x) {
    x = nearbyint(x);
    return x >= -2147483648.0 && x <= 2147483647.0 ? (long)x : (long)0x80000000;
}
CRT int64_t llrint(double x) {
    x = nearbyint(x);
    return x >= -0x1p63 && x < 0x1p63 ? (int64_t)x : INT64_MIN;
}
CRT int64_t llrintf(float x) { return llrint(x); }
#ifndef _M_IX86
CRT float rintf(float x) { return (float)nearbyint(x); }
// The exponent of the leading digit, also of numbers with less than all digits.
CRT double logb(double x) {
    uint64_t bits = (Real){.x = x}.bits & ~SIGN;
    if (bits >= INF) return x * x; // infinity, NaN
    if (!bits) {
        *_errno() = 34;
        return -__builtin_inf();
    }
    return bits >> 52 ? (int)(bits >> 52) - 1023 : -1011 - __builtin_clzll(bits);
}
CRT float logbf(float x) { return (float)logb(x); }
CRT int64_t llround(double x) {
    x = round(x);
    if (x >= -0x1p63 && x < 0x1p63) return (int64_t)x;
    *_errno() = 33;
    return INT64_MIN;
}
// The rest with the smallest amount, for the nearest whole quotient. Between
// two of them the even one counts.
CRT double remainder(double x, double y) {
    if (x != x || y != y) return x + y;
    double most = __builtin_fabs(y), rest = __builtin_fabs(x);
    if (!most || rest > 0x1.fffffffffffffp1023) {
        *_errno() = 33;
        return __builtin_nan("");
    }
    if (most <= 0x1.fffffffffffffp1022) rest = fmod(rest, most + most);
    if (most < 0x1p-1021) { // half of it could not be written
        if (rest + rest > most) {
            rest -= most;
            if (rest + rest >= most) rest -= most;
        }
    } else if (rest > most / 2) {
        rest -= most;
        if (rest >= most / 2) rest -= most;
    }
    return __builtin_signbit(x) ? -rest : rest;
}
#endif
// FP_INFINITE 1, FP_NAN 2, FP_NORMAL -1, FP_SUBNORMAL -2, FP_ZERO 0.
CRT short _ldclass(double x) {
    uint64_t bits = (Real){.x = x}.bits & ~SIGN;
    return bits > INF ? 2 : bits == INF ? 1 : !bits ? 0 : bits >> 52 ? -1 : -2;
}
CRT int _ldsign(double x) { return (Real){.x = x}.bits >> 63 ? 0x8000 : 0; }

// Stirling's series above 10, reached with the recurrence. The reflection
// formula covers what is below 1/2.
CRT double lgamma(double x) {
    static const double pi = 3.14159265358979323846, half_log_tau = 0.91893853320467274178;
    if (_isnan(x)) return x;
    if (!_finite(x)) return __builtin_inf();
    if (x <= 0 && floor(x) == x) return range(__builtin_inf());
    if (x < 0.5) return log(pi / fabs(sin(pi * (x - floor(x))))) - lgamma(1 - x);
    if (x > 2.5e305) return range(__builtin_inf());
    double product = 1;
    for (; x < 10; x += 1) product *= x;
    double r = 1 / x, s = r * r;
    double tail = r * (1. / 12 - s * (1. / 360 - s * (1. / 1260 - s * (1. / 1680 - s * (1. / 1188 -
                  s * (691. / 360360 - s / 156))))));
    return (x - 0.5) * log(x) - x + half_log_tau + tail - (product == 1 ? 0 : log(product));
}
CRT float lgammaf(float x) { return (float)lgamma(x); }
#ifndef _M_IX86
CRT double lgammal(double x) { return lgamma(x); } // long double is double
#endif
