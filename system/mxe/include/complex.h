/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#define complex _Complex
#define _Complex_I ((float _Complex){0, 1})
#define I _Complex_I
#define CMPLX(a, b) ((double _Complex){(double)(a), (double)(b)})
#define CMPLXF(a, b) ((float _Complex){(float)(a), (float)(b)})
#define creal(z) ((double)__real__(double _Complex)(z))
#define cimag(z) ((double)__imag__(double _Complex)(z))
#define crealf(z) ((float)__real__(float _Complex)(z))
#define cimagf(z) ((float)__imag__(float _Complex)(z))
#define conj(z) (~(double _Complex)(z))
#define conjf(z) (~(float _Complex)(z))
__BEGIN_DECLS
double cabs(double _Complex z); float cabsf(float _Complex z); long double cabsl(long double _Complex z); double carg(double _Complex z); float cargf(float _Complex z);
double _Complex cexp(double _Complex z); float _Complex cexpf(float _Complex z);
double _Complex clog(double _Complex z); float _Complex clogf(float _Complex z);
double _Complex csqrt(double _Complex z); float _Complex csqrtf(float _Complex z);
double _Complex ccosh(double _Complex z); float _Complex ccoshf(float _Complex z);
double _Complex csinh(double _Complex z); float _Complex csinhf(float _Complex z);
double _Complex ctanh(double _Complex z); float _Complex ctanhf(float _Complex z);
double _Complex ccos(double _Complex z); float _Complex ccosf(float _Complex z);
double _Complex csin(double _Complex z); float _Complex csinf(float _Complex z);
double _Complex ctan(double _Complex z); float _Complex ctanf(float _Complex z);
double _Complex cpow(double _Complex z, double _Complex w); float _Complex cpowf(float _Complex z, float _Complex w);
__END_DECLS
