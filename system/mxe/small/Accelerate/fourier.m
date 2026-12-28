// Fourier transforms in single precision, and windows.
#include "accelerate.h"
typedef float Number;
#include "transform.h"

// ---- vDSP_DFT: any of these lengths
typedef struct { Plan *plan; Count length; int way; bool real; } Transform;
static Transform *make(Count n, int way, bool real) { Count r = n; while (r && r % 2 == 0) r /= 2; if (n < (real ? 16 : 8) || (r != 1 && r != 3 && r != 5 && r != 15)) return NULL; Transform *t = malloc(sizeof *t); *t = (Transform){plan(n), n, way < 0 ? INVERSE : FORWARD, real}; return t; }
Transform *vDSP_DFT_zop_CreateSetup(Transform *before, Count n, int way) { return make(n, way, false); } Transform *vDSP_DFT_zrop_CreateSetup(Transform *before, Count n, int way) { return make(n, way, true); } void vDSP_DFT_DestroySetup(Transform *t) { if (t) { forget(t->plan); free(t); } }
void vDSP_DFT_Execute(const Transform *t, const float *re, const float *im, float *to_re, float *to_im) { (t->real ? real : complex)(t->plan, t->length, re, im, 1, to_re, to_im, 1, t->way); }

// ---- The older calls: powers of two up to that of the plan
Plan *vDSP_create_fftsetup(Count power, int radix) { return power < 32 ? plan((Count)1 << power) : NULL; } void vDSP_destroy_fftsetup(Plan *p) { forget(p); }
void vDSP_fft_zop(const Plan *p, const Split *a, Stride sa, const Split *c, Stride sc, Count power, int way) { complex(p, (Count)1 << power, a->real, a->imag, sa, c->real, c->imag, sc, way); } void vDSP_fft_zip(const Plan *p, const Split *c, Stride sc, Count power, int way) { vDSP_fft_zop(p, c, sc, c, sc, power, way); }
void vDSP_fft_zrop(const Plan *p, const Split *a, Stride sa, const Split *c, Stride sc, Count power, int way) { if (power) real(p, (Count)1 << power, a->real, a->imag, sa, c->real, c->imag, sc, way); } void vDSP_fft_zrip(const Plan *p, const Split *c, Stride sc, Count power, int way) { vDSP_fft_zrop(p, c, sc, c, sc, power, way); }

// With room for the work of the caller, which is not needed.
void vDSP_fft_zript(const Plan *p, const Split *c, Stride sc, const Split *room, Count power, int way) { vDSP_fft_zrip(p, c, sc, power, way); }

// ---- Windows
void vDSP_hann_window(float *c, Count n, int flags) { float k = flags & 2 ? 0.8165f : 0.5f; Count m = flags & 1 ? (n + 1) / 2 : n; for (Count i = 0; i < m; i++) c[i] = k * (1 - cosf((float)(2 * M_PI * (double)i / (double)n))); }
void vDSP_hamm_window(float *c, Count n, int flags) { Count m = flags & 1 ? (n + 1) / 2 : n; for (Count i = 0; i < m; i++) c[i] = 0.54f - 0.46f * cosf((float)(2 * M_PI * (double)i / (double)n)); } void vDSP_blkman_window(float *c, Count n, int flags) { Count m = flags & 1 ? (n + 1) / 2 : n; for (Count i = 0; i < m; i++) { double w = 2 * M_PI * (double)i / (double)n; c[i] = (float)(0.42 - 0.5 * cos(w) + 0.08 * cos(2 * w)); } }
