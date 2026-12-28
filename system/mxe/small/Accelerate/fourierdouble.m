// Fourier transforms in double precision.
#include "accelerate.h"
typedef double Number; typedef struct { double real, imag; } DoublePair; typedef struct { double *real, *imag; } DoubleSplit;
#define Pair DoublePair
#include "transform.h"

Plan *vDSP_create_fftsetupD(Count power, int radix) { return power < 32 ? plan((Count)1 << power) : NULL; }
void vDSP_destroy_fftsetupD(Plan *p) { forget(p); }
void vDSP_fft_zopD(const Plan *p, const DoubleSplit *a, Stride sa, const DoubleSplit *c, Stride sc, Count power, int way) { complex(p, (Count)1 << power, a->real, a->imag, sa, c->real, c->imag, sc, way); }
void vDSP_fft_zipD(const Plan *p, const DoubleSplit *c, Stride sc, Count power, int way) { vDSP_fft_zopD(p, c, sc, c, sc, power, way); }
void vDSP_fft_zropD(const Plan *p, const DoubleSplit *a, Stride sa, const DoubleSplit *c, Stride sc, Count power, int way) { if (power) real(p, (Count)1 << power, a->real, a->imag, sa, c->real, c->imag, sc, way); }
void vDSP_fft_zripD(const Plan *p, const DoubleSplit *c, Stride sc, Count power, int way) { vDSP_fft_zropD(p, c, sc, c, sc, power, way); }
// With room for the work of the caller, which is not needed.
void vDSP_fft_zriptD(const Plan *p, const DoubleSplit *c, Stride sc, const DoubleSplit *room, Count power, int way) { vDSP_fft_zripD(p, c, sc, power, way); }

// Pairs to two arrays and back. The stride of pairs counts numbers.
void vDSP_ctozD(const Pair *c, Stride sc, const DoubleSplit *z, Stride sz, Count n) { const double *p = &c->real; EACH { AT(z->real, sz) = AT(p, sc); AT(z->imag, sz) = p[(Stride)i * sc + 1]; } }
void vDSP_ztocD(const DoubleSplit *z, Stride sz, Pair *c, Stride sc, Count n) { double *p = &c->real; EACH { AT(p, sc) = AT(z->real, sz); p[(Stride)i * sc + 1] = AT(z->imag, sz); } }
void vDSP_zvmagsD(const DoubleSplit *a, Stride sa, double *c, Stride sc, Count n) { EACH { const double x = AT(a->real, sa), y = AT(a->imag, sa); AT(c, sc) = x * x + y * y; } }
