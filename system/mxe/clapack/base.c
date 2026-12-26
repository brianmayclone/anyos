// The few functions of the Fortran runtime that CLAPACK calls, and what it has
// to know about numbers. The original finds that out while it runs, which two
// threads may not do at once.
#include <float.h>
#include <stdio.h>
#include <stdlib.h>
#include "f2c.h" // last, as it has an abs of its own

double c_abs(complex *z) { return hypotf(z->r, z->i); }
double z_abs(doublecomplex *z) { return hypot(z->r, z->i); }
double r_imag(complex *z) { return z->i; }
double d_imag(doublecomplex *z) { return z->i; }
void r_cnjg(complex *r, complex *z) { r->i = -z->i; r->r = z->r; }
void d_cnjg(doublecomplex *r, doublecomplex *z) { r->i = -z->i; r->r = z->r; }
double r_lg10(real *x) { return log10(*x); }
double d_lg10(doublereal *x) { return log10(*x); }
double r_sign(real *a, real *b) { double x = fabs(*a); return *b >= 0 ? x : -x; }
double d_sign(doublereal *a, doublereal *b) { double x = fabs(*a); return *b >= 0 ? x : -x; }
integer i_nint(real *x) { return (integer)(*x >= 0 ? floor(*x + .5) : -floor(.5 - *x)); }
integer i_dnnt(doublereal *x) { return (integer)(*x >= 0 ? floor(*x + .5) : -floor(.5 - *x)); }

#define DIVIDE(name, type, real) void name(type *q, type *a, type *b) { \
  real r, d, x, y; if (fabs(b->r) >= fabs(b->i)) { r = b->i / b->r; d = b->r + r * b->i; x = (a->r + a->i * r) / d; y = (a->i - a->r * r) / d; } \
  else { r = b->r / b->i; d = b->i + r * b->r; x = (a->r * r + a->i) / d; y = (a->i * r - a->r) / d; } q->r = x; q->i = y; }
DIVIDE(c_div, complex, double) DIVIDE(z_div, doublecomplex, double)
#define ROOT(name, type) void name(type *r, type *z) { \
  double m = hypot(z->r, z->i), a = z->r, b = z->i, t; if (m == 0) { r->r = r->i = 0; return; } \
  if (a > 0) { t = sqrt(.5 * (m + a)); r->r = t; r->i = .5 * (b / t); } else { t = sqrt(.5 * (m - a)); if (b < 0) t = -t; r->i = t; r->r = .5 * (b / t); } }
ROOT(c_sqrt, complex) ROOT(z_sqrt, doublecomplex)

static double power(double x, integer n) { double p = 1; if (n < 0) x = 1 / x; for (unsigned u = n < 0 ? 0u - (unsigned)n : (unsigned)n; u; u >>= 1) { if (u & 1) p *= x; x *= x; } return p; }
double pow_ri(real *a, integer *b) { return power(*a, *b); }
double pow_di(doublereal *a, integer *b) { return power(*a, *b); }
double pow_dd(doublereal *a, doublereal *b) { return pow(*a, *b); }
integer pow_ii(integer *a, integer *b) { integer x = *a, n = *b; if (n <= 0) { if (n == 0 || x == 1) return 1; if (x != -1) return 0; return n & 1 ? -1 : 1; } unsigned p = 1, y = (unsigned)x; for (unsigned u = (unsigned)n; u; u >>= 1) { if (u & 1) p *= y; y *= y; } return (integer)p; }
void pow_zi(doublecomplex *p, doublecomplex *a, integer *b) { doublecomplex q = {1, 0}, x = *a, one = {1, 0}; integer n = *b; if (n < 0) z_div(&x, &one, a); for (unsigned u = n < 0 ? 0u - (unsigned)n : (unsigned)n; u; u >>= 1) { doublecomplex t; if (u & 1) { t.r = q.r * x.r - q.i * x.i; t.i = q.r * x.i + q.i * x.r; q = t; } t.r = x.r * x.r - x.i * x.i; t.i = 2 * x.r * x.i; x = t; } *p = q; }
void pow_ci(complex *p, complex *a, integer *b) { doublecomplex q, x = {a->r, a->i}; pow_zi(&q, &x, b); p->r = (real)q.r; p->i = (real)q.i; }

// Texts of Fortran have a fixed length and end in spaces.
int s_copy(char *a, char *b, ftnlen la, ftnlen lb) { if (la <= lb) memmove(a, b, (size_t)la); else { memmove(a, b, (size_t)lb); memset(a + lb, ' ', (size_t)(la - lb)); } return 0; }
integer s_cmp(char *a, char *b, ftnlen la, ftnlen lb) { for (ftnlen i = 0; i < la || i < lb; i++) { int x = i < la ? (unsigned char)a[i] : ' ', y = i < lb ? (unsigned char)b[i] : ' '; if (x != y) return x - y; } return 0; }
int s_cat(char *to, char **parts, ftnint *sizes, ftnint *count, ftnlen room) { ftnlen at = 0; for (ftnint i = 0; i < *count && at < room; i++) { ftnlen n = min(sizes[i], room - at); memmove(to + at, parts[i], (size_t)n); at += n; } if (at < room) memset(to + at, ' ', (size_t)(room - at)); return 0; }

double slamc3_(real *a, real *b) { volatile float s = *a + *b; return s; }
double dlamc3_(doublereal *a, doublereal *b) { volatile double s = *a + *b; return s; }
#define NUMBERS(name, eps, least, digits, low, high, most) double name(char *what) { switch (*what | 32) { \
  case 'e': return eps / 2; case 's': return least; case 'b': return 2; case 'p': return eps; case 'n': return digits; case 'r': return 1; case 'm': return low; case 'u': return least; case 'l': return high; case 'o': return most; } return 0; }
NUMBERS(slamch_, FLT_EPSILON, FLT_MIN, FLT_MANT_DIG, FLT_MIN_EXP, FLT_MAX_EXP, FLT_MAX) NUMBERS(dlamch_, DBL_EPSILON, DBL_MIN, DBL_MANT_DIG, DBL_MIN_EXP, DBL_MAX_EXP, DBL_MAX)

// A wrong argument. The caller returns after that.
int xerbla_(char *name, integer *at) { int n = 0; while (n < 12 && name[n] && name[n] != ' ') n++; fprintf(stderr, "** On entry to %.*s, parameter number %d had an illegal value\n", n, name, *at); return 0; }
