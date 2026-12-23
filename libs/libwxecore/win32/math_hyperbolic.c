// SPDX-License-Identifier: MIT
// PE32+ CRT: hyperbolic functions, their inverses, fused multiply-add and
// the float variants that have no inline form in the Microsoft headers.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
DISPATCH_IMPORT int *_errno(void);
double exp(double);
double log(double);
double log10(double);
double pow(double, double);
#define INFINITE __builtin_inf()

static double magnitude(double x) { return __builtin_fabs(x); }
static double sign(double value, double from) { return __builtin_copysign(value, from); }
static double root(double x) {
    __asm__("sqrtsd %0, %0" : "+x"(x));
    return x;
}
static double domain(double x) {
    if (x != x) return x;
    *_errno() = 33;
    return __builtin_nan("");
}
// Both corrections cancel the rounding error of 1 + x and exp(x) - 1.
static double log_one_plus(double x) {
    volatile double u = 1 + x;
    return u == 1 ? x : u > 1e300 ? log(u) : log(u) * x / (u - 1);
}
static double exp_minus_one(double x) {
    if (magnitude(x) > 0.5) return exp(x) - 1;
    double term = x, sum = x;
    for (int i = 2; i < 18; ++i) sum += term *= x / i;
    return sum;
}

CRT double sinh(double x) {
    double a = magnitude(x);
    if (!(a <= 1e300) || !a) return x;
    double r;
    if (a < 22) {
        double e = exp_minus_one(a);
        r = (e + e / (e + 1)) / 2;
    } else {
        double half = exp(a / 2);
        r = half / 2 * half;
        if (r == INFINITE) *_errno() = 34;
    }
    return sign(r, x);
}
CRT double cosh(double x) {
    double a = magnitude(x);
    if (a < 22) {
        double e = exp(a);
        return (e + 1 / e) / 2;
    }
    if (!(a <= 1e300)) return a;
    double half = exp(a / 2), r = half / 2 * half;
    if (r == INFINITE) *_errno() = 34;
    return r;
}
CRT double tanh(double x) {
    double a = magnitude(x);
    if (x != x || !a) return x;
    if (a > 22) return sign(1, x);
    double e = exp_minus_one(2 * a);
    return sign(e / (e + 2), x);
}
CRT double asinh(double x) {
    double a = magnitude(x);
    if (!(a <= 1e300) || !a) return x;
    if (a > 1e8) return sign(log(a) + 0.693147180559945309417, x);
    return sign(log_one_plus(a + a * a / (1 + root(a * a + 1))), x);
}
CRT double acosh(double x) {
    if (!(x >= 1)) return domain(x);
    if (x > 1e8) return log(x) + 0.693147180559945309417;
    double t = x - 1;
    return log_one_plus(t + root(2 * t + t * t));
}
CRT double atanh(double x) {
    double a = magnitude(x);
    if (!(a <= 1)) return domain(x);
    if (a == 1) {
        *_errno() = 34;
        return sign(INFINITE, x);
    }
    return a ? sign(log_one_plus(2 * a / (1 - a)) / 2, x) : x;
}
CRT float sinhf(float x) { return (float)sinh(x); }
CRT float coshf(float x) { return (float)cosh(x); }
CRT float tanhf(float x) { return (float)tanh(x); }
CRT float asinhf(float x) { return (float)asinh(x); }
CRT float acoshf(float x) { return (float)acosh(x); }
CRT float atanhf(float x) { return (float)atanh(x); }
CRT float log10f(float x) { return (float)log10(x); }
CRT float cbrtf(float x) {
    double a = magnitude(x);
    if (!(a <= 3.5e38) || !a) return x;
    double r = pow(a, 1.0 / 3);
    return (float)sign(r - (r * r * r - a) / (3 * r * r), x);
}

static int fused(void) {
    static int known;
    if (!known) {
        u32 a = 1, b, c = 0, d;
        __asm__ volatile("cpuid" : "+a"(a), "=b"(b), "+c"(c), "=d"(d));
        known = (c >> 12 & 1) && (c >> 27 & 1) ? 1 : 2;
    }
    return known == 1;
}
CRT double fma(double x, double y, double z) {
    if (fused()) {
        __asm__("vfmadd213sd %2, %1, %0" : "+x"(x) : "x"(y), "x"(z));
        return x;
    }
    // Without the instruction: exact product and sum as pairs (Dekker).
    double p = x * y;
    if (!(magnitude(p) < 1e290) || !(magnitude(z) < 1e290) || magnitude(x) > 1e145 || magnitude(y) > 1e145)
        return p + z;
    double cx = x * 134217729, hx = cx - (cx - x), lx = x - hx;
    double cy = y * 134217729, hy = cy - (cy - y), ly = y - hy;
    double low = ((hx * hy - p) + hx * ly + lx * hy) + lx * ly;
    double s = p + z, t = s - p;
    return s + (((p - (s - t)) + (z - t)) + low);
}
CRT float fmaf(float x, float y, float z) {
    if (fused()) {
        __asm__("vfmadd213ss %2, %1, %0" : "+x"(x) : "x"(y), "x"(z));
        return x;
    }
    return (float)((double)x * y + z); // the product is exact
}
