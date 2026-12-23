/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

typedef float float_t; typedef double double_t;
#define HUGE_VAL __builtin_huge_val()
#define HUGE_VALF __builtin_huge_valf()
#define HUGE_VALL __builtin_huge_vall()
#define INFINITY HUGE_VALF
#define NAN __builtin_nanf("")
#define FP_NAN 1
#define FP_INFINITE 2
#define FP_ZERO 3
#define FP_NORMAL 4
#define FP_SUBNORMAL 5
#define FP_ILOGB0 (-2147483647 - 1)
#define FP_ILOGBNAN (-2147483647 - 1)
#define MATH_ERRNO 1
#define MATH_ERREXCEPT 2
#define math_errhandling 2
#define fpclassify(x) __builtin_fpclassify(FP_NAN, FP_INFINITE, FP_NORMAL, FP_SUBNORMAL, FP_ZERO, x)
#define isfinite(x) __builtin_isfinite(x)
#define isinf(x) __builtin_isinf(x)
#define isnan(x) __builtin_isnan(x)
#define isnormal(x) __builtin_isnormal(x)
#define signbit(x) __builtin_signbit(x)
#define isgreater(x, y) __builtin_isgreater(x, y)
#define isgreaterequal(x, y) __builtin_isgreaterequal(x, y)
#define isless(x, y) __builtin_isless(x, y)
#define islessequal(x, y) __builtin_islessequal(x, y)
#define islessgreater(x, y) __builtin_islessgreater(x, y)
#define isunordered(x, y) __builtin_isunordered(x, y)
#define M_E 2.71828182845904523536028747135266250
#define M_LOG2E 1.44269504088896340735992468100189214
#define M_LOG10E 0.434294481903251827651128918916605082
#define M_LN2 0.693147180559945309417232121458176568
#define M_LN10 2.30258509299404568401799145468436421
#define M_PI 3.14159265358979323846264338327950288
#define M_PI_2 1.57079632679489661923132169163975144
#define M_PI_4 0.785398163397448309615660845819875721
#define M_SQRT2 1.41421356237309504880168872420969808
#define M_SQRT1_2 0.707106781186547524400844362104849039
__BEGIN_DECLS

float acosf(float); float asinf(float); float atanf(float); float ceilf(float); float cosf(float); float coshf(float); float expf(float); float fabsf(float); float floorf(float); float logf(float); float log10f(float); float sinf(float); float sinhf(float); float sqrtf(float); float tanf(float); float tanhf(float); float acoshf(float); float asinhf(float); float atanhf(float); float cbrtf(float); float erff(float); float erfcf(float); float exp2f(float); float expm1f(float); float lgammaf(float); float log1pf(float); float log2f(float); float logbf(float); float nearbyintf(float); float rintf(float); float roundf(float); float tgammaf(float); float truncf(float); 
float atan2f(float, float); float fmodf(float, float); float powf(float, float); float copysignf(float, float); float fdimf(float, float); float fmaxf(float, float); float fminf(float, float); float hypotf(float, float); float nextafterf(float, float); float remainderf(float, float); 
float frexpf(float, int *); float ldexpf(float, int); float modff(float, float *); float scalbnf(float, int); float scalblnf(float, long);
float fmaf(float, float, float); float nanf(const char *); float remquof(float, float, int *); float nexttowardf(float, long double);
int ilogbf(float); long lrintf(float); long long llrintf(float); long lroundf(float); long long llroundf(float);
double acos(double); double asin(double); double atan(double); double ceil(double); double cos(double); double cosh(double); double exp(double); double fabs(double); double floor(double); double log(double); double log10(double); double sin(double); double sinh(double); double sqrt(double); double tan(double); double tanh(double); double acosh(double); double asinh(double); double atanh(double); double cbrt(double); double erf(double); double erfc(double); double exp2(double); double expm1(double); double lgamma(double); double log1p(double); double log2(double); double logb(double); double nearbyint(double); double rint(double); double round(double); double tgamma(double); double trunc(double); 
double atan2(double, double); double fmod(double, double); double pow(double, double); double copysign(double, double); double fdim(double, double); double fmax(double, double); double fmin(double, double); double hypot(double, double); double nextafter(double, double); double remainder(double, double); 
double frexp(double, int *); double ldexp(double, int); double modf(double, double *); double scalbn(double, int); double scalbln(double, long);
double fma(double, double, double); double nan(const char *); double remquo(double, double, int *); double nexttoward(double, long double);
int ilogb(double); long lrint(double); long long llrint(double); long lround(double); long long llround(double);
long double acosl(long double); long double asinl(long double); long double atanl(long double); long double ceill(long double); long double cosl(long double); long double coshl(long double); long double expl(long double); long double fabsl(long double); long double floorl(long double); long double logl(long double); long double log10l(long double); long double sinl(long double); long double sinhl(long double); long double sqrtl(long double); long double tanl(long double); long double tanhl(long double); long double acoshl(long double); long double asinhl(long double); long double atanhl(long double); long double cbrtl(long double); long double erfl(long double); long double erfcl(long double); long double exp2l(long double); long double expm1l(long double); long double lgammal(long double); long double log1pl(long double); long double log2l(long double); long double logbl(long double); long double nearbyintl(long double); long double rintl(long double); long double roundl(long double); long double tgammal(long double); long double truncl(long double); 
long double atan2l(long double, long double); long double fmodl(long double, long double); long double powl(long double, long double); long double copysignl(long double, long double); long double fdiml(long double, long double); long double fmaxl(long double, long double); long double fminl(long double, long double); long double hypotl(long double, long double); long double nextafterl(long double, long double); long double remainderl(long double, long double); 
long double frexpl(long double, int *); long double ldexpl(long double, int); long double modfl(long double, long double *); long double scalbnl(long double, int); long double scalblnl(long double, long);
long double fmal(long double, long double, long double); long double nanl(const char *); long double remquol(long double, long double, int *); long double nexttowardl(long double, long double);
int ilogbl(long double); long lrintl(long double); long long llrintl(long double); long lroundl(long double); long long llroundl(long double);
double j0(double); double j1(double); double jn(int, double); double y0(double); double y1(double); double yn(int, double);
extern int signgam;
__END_DECLS
