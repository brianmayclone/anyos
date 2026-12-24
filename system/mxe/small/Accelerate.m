// Sums and products over whole arrays. The strides are in elements.
#include <CoreFoundation/CoreFoundation.h>
#include <math.h>
typedef long Stride; typedef unsigned long Count;
#define EACH for (Count i = 0; i < n; i++)
#define AT(p, s) p[(Stride)i * (s)]
void vDSP_vadd(const float *a, Stride sa, const float *b, Stride sb, float *c, Stride sc, Count n) { EACH AT(c, sc) = AT(a, sa) + AT(b, sb); }
void vDSP_vsub(const float *b, Stride sb, const float *a, Stride sa, float *c, Stride sc, Count n) { EACH AT(c, sc) = AT(a, sa) - AT(b, sb); } // the second one less the first
void vDSP_vmul(const float *a, Stride sa, const float *b, Stride sb, float *c, Stride sc, Count n) { EACH AT(c, sc) = AT(a, sa) * AT(b, sb); }
void vDSP_vdiv(const float *b, Stride sb, const float *a, Stride sa, float *c, Stride sc, Count n) { EACH AT(c, sc) = AT(a, sa) / AT(b, sb); } // likewise
void vDSP_vsadd(const float *a, Stride sa, const float *b, float *c, Stride sc, Count n) { float k = *b; EACH AT(c, sc) = AT(a, sa) + k; }
void vDSP_vsmul(const float *a, Stride sa, const float *b, float *c, Stride sc, Count n) { float k = *b; EACH AT(c, sc) = AT(a, sa) * k; }
void vDSP_vsdiv(const float *a, Stride sa, const float *b, float *c, Stride sc, Count n) { float k = *b; EACH AT(c, sc) = AT(a, sa) / k; }
void vDSP_vsmsa(const float *a, Stride sa, const float *b, const float *c, float *d, Stride sd, Count n) { float k = *b, m = *c; EACH AT(d, sd) = AT(a, sa) * k + m; }
void vDSP_sve(const float *a, Stride sa, float *c, Count n) { float t = 0; EACH t += AT(a, sa); *c = t; }
void vDSP_svesq(const float *a, Stride sa, float *c, Count n) { float t = 0; EACH t += AT(a, sa) * AT(a, sa); *c = t; }
void vDSP_measqv(const float *a, Stride sa, float *c, Count n) { vDSP_svesq(a, sa, c, n); *c = n ? *c / (float)n : NAN; }
void vDSP_meanv(const float *a, Stride sa, float *c, Count n) { vDSP_sve(a, sa, c, n); *c = n ? *c / (float)n : NAN; }
void vDSP_maxv(const float *a, Stride sa, float *c, Count n) { float t = -INFINITY; EACH t = fmaxf(t, AT(a, sa)); *c = t; }
void vDSP_minv(const float *a, Stride sa, float *c, Count n) { float t = INFINITY; EACH t = fminf(t, AT(a, sa)); *c = t; }
void vDSP_dotpr(const float *a, Stride sa, const float *b, Stride sb, float *c, Count n) { float t = 0; EACH t += AT(a, sa) * AT(b, sb); *c = t; }
