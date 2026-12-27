// The functions of <complex.h>. Those for float use double inside.
#include <math.h>
#define creal(z) __real__(z)
#define cimag(z) __imag__(z)
typedef double _Complex D;
typedef float _Complex F;
static D made(double a, double b) { D z; __real__ z = a; __imag__ z = b; return z; }

double cabs(D z) { return hypot(creal(z), cimag(z)); }
long double cabsl(long double _Complex z) { return hypotl(creal(z), cimag(z)); }
double carg(D z) { return atan2(cimag(z), creal(z)); }
D cexp(D z) {
  const double x = creal(z), y = cimag(z);
  if (y == 0) return made(exp(x), y);
  if (isinf(x) && !isfinite(y)) return x < 0 ? made(0, 0) : made(x, NAN);
  if (x > 700) { const double half = exp(x / 2); return made(half * cos(y) * half, half * sin(y) * half); }
  return made(exp(x) * cos(y), exp(x) * sin(y));
}
D clog(D z) { return made(log(cabs(z)), carg(z)); }
D csqrt(D z) {
  double a = creal(z), b = cimag(z), scale = 1;
  if (a == 0 && b == 0) return made(0, b);
  if (isinf(b)) return made(INFINITY, b);
  if (isinf(a)) return a > 0 ? made(a, isnan(b) ? b : copysign(0, b)) : made(isnan(b) ? b : 0, copysign(INFINITY, b));
  if (fabs(a) > 1e307 || fabs(b) > 1e307) { a /= 4; b /= 4; scale = 2; }
  const double t = sqrt((fabs(a) + hypot(a, b)) / 2);
  return a >= 0 ? made(scale * t, scale * b / (2 * t)) : made(scale * fabs(b) / (2 * t), copysign(scale * t, b));
}
D cpow(D z, D w) {
  if (creal(z) == 0 && cimag(z) == 0) return creal(w) == 0 && cimag(w) == 0 ? made(1, 0) : made(0, 0);
  const D l = clog(z);
  return cexp(made(creal(w) * creal(l) - cimag(w) * cimag(l), creal(w) * cimag(l) + cimag(w) * creal(l)));
}
D ccosh(D z) { const double x = creal(z), y = cimag(z); return made(cosh(x) * cos(y), y == 0 ? x * y : sinh(x) * sin(y)); }
D csinh(D z) { const double x = creal(z), y = cimag(z); return made(sinh(x) * cos(y), y == 0 ? y : cosh(x) * sin(y)); }
D ctanh(D z) {
  const double x = creal(z), y = cimag(z);
  if (fabs(x) > 22) return made(copysign(1, x), 4 * sin(y) * cos(y) * exp(-2 * fabs(x)));
  const double t = tan(y), b = 1 + t * t, s = sinh(x), under = 1 + b * s * s;
  return made(b * sqrt(1 + s * s) * s / under, t / under);
}
// cos z = cosh iz, sin z = -i sinh iz, tan z = -i tanh iz
static D turned(D z) { return made(-cimag(z), creal(z)); }
static D back(D z) { return made(cimag(z), -creal(z)); }
D ccos(D z) { return ccosh(turned(z)); }
D csin(D z) { return back(csinh(turned(z))); }
D ctan(D z) { return back(ctanh(turned(z))); }
// The inverse functions: asin z = -i log(iz + sqrt(1 - z z)), the others by it. Both parts of
// atanh by real functions, as the quotient in its definition loses digits near 1.
D casin(D z) {
  const double x = creal(z), y = cimag(z);
  const D w = csqrt(made(1 - (x - y) * (x + y), -2 * x * y));
  return back(clog(made(creal(w) - y, cimag(w) + x)));
}
D cacos(D z) { const D w = casin(z); return made(M_PI_2 - creal(w), -cimag(w)); }
D catanh(D z) {
  const double x = creal(z), y = cimag(z), d = 1 - x;
  return made(log1p(4 * x / (d * d + y * y)) / 4, atan2(2 * y, d * (1 + x) - y * y) / 2);
}
D casinh(D z) { return back(casin(turned(z))); }
D catan(D z) { return back(catanh(turned(z))); }
D cacosh(D z) { const D w = cacos(z); return signbit(cimag(z)) ? back(w) : turned(w); }

float cabsf(F z) { return hypotf(creal(z), cimag(z)); }
float cargf(F z) { return atan2f(cimag(z), creal(z)); }
#define SMALL(name) F name##f(F z) { return (F)name((D)z); }
SMALL(cexp) SMALL(clog) SMALL(csqrt) SMALL(ccosh) SMALL(csinh) SMALL(ctanh) SMALL(ccos) SMALL(csin) SMALL(ctan)
SMALL(casin) SMALL(cacos) SMALL(catan) SMALL(casinh) SMALL(cacosh) SMALL(catanh)
#if __LDBL_MANT_DIG__ == 53
// Apple Silicon has no larger numbers than double.
typedef long double _Complex L;
#define LONG(name) L name##l(L z) { return (L)name((D)z); }
LONG(cexp) LONG(clog) LONG(csqrt) LONG(ccosh) LONG(csinh) LONG(ctanh) LONG(ccos) LONG(csin) LONG(ctan) LONG(casin) LONG(cacos) LONG(catan) LONG(casinh) LONG(cacosh) LONG(catanh)
long double cargl(L z) { return carg((D)z); }
L cpowl(L z, L w) { return (L)cpow((D)z, (D)w); }
#endif
F cpowf(F z, F w) { return (F)cpow((D)z, (D)w); }

// What compilers call for a quotient of `complex`. Infinite and undefined parts follow annex G of C.
#define QUOTIENT(T, DIVIDE, f) \
  T _Complex DIVIDE(T a, T b, T c, T d) { \
    T _Complex r; int e = 0; const T big = fmax##f(fabs##f(c), fabs##f(d)); \
    if (isfinite(big) && big != 0) { e = ilogb##f(big); c = scalbn##f(c, -e); d = scalbn##f(d, -e); } \
    const T n = c * c + d * d; T x = scalbn##f((a * c + b * d) / n, -e), y = scalbn##f((b * c - a * d) / n, -e); \
    if (isnan(x) && isnan(y)) { \
      if (n == 0 && (!isnan(a) || !isnan(b))) { x = copysign##f((T)INFINITY, c) * a; y = copysign##f((T)INFINITY, c) * b; } \
      else if ((isinf(a) || isinf(b)) && isfinite(c) && isfinite(d)) { a = copysign##f(isinf(a) ? 1 : 0, a); b = copysign##f(isinf(b) ? 1 : 0, b); x = (T)INFINITY * (a * c + b * d); y = (T)INFINITY * (b * c - a * d); } \
      else if (isinf(big) && isfinite(a) && isfinite(b)) { c = copysign##f(isinf(c) ? 1 : 0, c); d = copysign##f(isinf(d) ? 1 : 0, d); x = 0 * (a * c + b * d); y = 0 * (b * c - a * d); } \
    } \
    __real__ r = x; __imag__ r = y; return r; \
  }
QUOTIENT(float, __divsc3, f)
QUOTIENT(double, __divdc3, )
#if defined(__x86_64__)
QUOTIENT(long double, __divxc3, l)
long double _Complex __mulxc3(long double a, long double b, long double c, long double d) { long double _Complex r; __real__ r = a * c - b * d; __imag__ r = a * d + b * c; return r; }
#endif
