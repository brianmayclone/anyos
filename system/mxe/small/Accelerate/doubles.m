// Work on arrays of double precision, and the rarer functions of single.
#include "accelerate.h"
#define TWO(name, value) void vDSP_##name(const double *a, Stride sa, const double *b, Stride sb, double *c, Stride sc, Count n) { EACH { double x = AT(a, sa), y = AT(b, sb); AT(c, sc) = value; } }
TWO(vaddD, x + y) TWO(vsubD, y - x) TWO(vmulD, x * y) TWO(vdivD, y / x) TWO(vdistD, hypot(x, y)) TWO(vmaxD, fmax(x, y)) TWO(vminD, fmin(x, y))
#define SCALE(name, value) void vDSP_##name(const double *a, Stride sa, const double *b, double *c, Stride sc, Count n) { double k = *b; EACH { double x = AT(a, sa); AT(c, sc) = value; } }
SCALE(vsaddD, x + k) SCALE(vsmulD, x * k) SCALE(vsdivD, x / k)
#define ONE(name, value) void vDSP_##name(const double *a, Stride sa, double *c, Stride sc, Count n) { EACH { double x = AT(a, sa); AT(c, sc) = value; } }
ONE(vabsD, fabs(x)) ONE(vnegD, -x) ONE(vsqD, x * x)
void vDSP_vclrD(double *c, Stride sc, Count n) { EACH AT(c, sc) = 0; }
void vDSP_vfillD(const double *a, double *c, Stride sc, Count n) { double k = *a; EACH AT(c, sc) = k; }
void vDSP_dotprD(const double *a, Stride sa, const double *b, Stride sb, double *c, Count n) { double t = 0; EACH t += AT(a, sa) * AT(b, sb); *c = t; }
void vDSP_sveD(const double *a, Stride sa, double *c, Count n) { double t = 0; EACH t += AT(a, sa); *c = t; }
void vDSP_svesqD(const double *a, Stride sa, double *c, Count n) { double t = 0; EACH t += AT(a, sa) * AT(a, sa); *c = t; }
void vDSP_meanvD(const double *a, Stride sa, double *c, Count n) { vDSP_sveD(a, sa, c, n); *c = n ? *c / (double)n : NAN; }
#define PLACE(name, from, value, better) void vDSP_##name(const double *a, Stride sa, double *c, Count *at, Count n) { double t = from; Count w = 0; EACH { double v = value(AT(a, sa)); if (v better t) { t = v; w = i * (Count)sa; } } *c = t; *at = w; }
PLACE(maxviD, -INFINITY, , >) PLACE(minviD, INFINITY, , <) PLACE(maxmgviD, -1, fabs, >) PLACE(minmgviD, INFINITY, fabs, <)
// A filter of second order; the first two elements of both arrays are given.
void vDSP_deq22D(const double *a, Stride sa, const double *b, double *c, Stride sc, Count n) { for (Stride i = 2; i < (Stride)n + 2; i++) c[i * sc] = a[i * sa] * b[0] + a[(i - 1) * sa] * b[1] + a[(i - 2) * sa] * b[2] - c[(i - 1) * sc] * b[3] - c[(i - 2) * sc] * b[4]; }

void vDSP_vmsa(const float *a, Stride sa, const float *b, Stride sb, const float *c, float *d, Stride sd, Count n) { float k = *c; EACH AT(d, sd) = AT(a, sa) * AT(b, sb) + k; }
void vDSP_vmmsb(const float *a, Stride sa, const float *b, Stride sb, const float *c, Stride sc, const float *d, Stride sd, float *e, Stride se, Count n) { EACH AT(e, se) = AT(a, sa) * AT(b, sb) - AT(c, sc) * AT(d, sd); }
void vDSP_vgathr(const float *a, const Count *b, Stride sb, float *c, Stride sc, Count n) { EACH AT(c, sc) = a[AT(b, sb) - 1]; } // counts from 1
void vvfmodf(float *z, const float *y, const float *x, const int *n) { for (int i = 0; i < *n; i++) z[i] = fmodf(y[i], x[i]); }
void vvfmod(double *z, const double *y, const double *x, const int *n) { for (int i = 0; i < *n; i++) z[i] = fmod(y[i], x[i]); }
