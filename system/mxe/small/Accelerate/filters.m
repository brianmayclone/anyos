// Filters for sound.
#include "accelerate.h"
void vDSP_conv(const float *a, Stride sa, const float *f, Stride sf, float *c, Stride sc, Count n, Count p) { EACH { float t = 0; for (Count k = 0; k < p; k++) t += a[(Stride)(i + k) * sa] * f[(Stride)k * sf]; AT(c, sc) = t; } }
void vDSP_desamp(const float *a, Stride less, const float *f, float *c, Count n, Count p) { EACH { float t = 0; for (Count k = 0; k < p; k++) t += a[(Stride)i * less + (Stride)k] * f[k]; c[i] = t; } }

// Stages of second order one after the other, each with b0, b1, b2, a1, a2. `state` holds the last two numbers before
// the first stage and after each one, the older one first.
typedef struct { Count stages, channels; float (*k)[5]; float *state; } Filter;
static Filter *make(const double *k, Count stages, Count channels) { if (!stages || !channels) return NULL; Filter *f = malloc(sizeof *f); *f = (Filter){stages, channels, malloc(stages * channels * sizeof *f->k), calloc(channels * (2 * stages + 2), sizeof(float))}; for (Count i = 0; i < stages * channels * 5; i++) f->k[i / 5][i % 5] = (float)k[i]; return f; }
static void run(const float (*k)[5], Count apart, Count stages, float *state, const float *x, Stride sx, float *y, Stride sy, Count n) {
  EACH { float v = AT(x, sx); for (Count s = 0; s < stages; s++) { const float *q = k[s * apart]; float *in = state + 2 * s, *out = in + 2, r = q[0] * v + q[1] * in[1] + q[2] * in[0] - q[3] * out[1] - q[4] * out[0]; in[0] = in[1]; in[1] = v; v = r; } float *last = state + 2 * stages; last[0] = last[1]; last[1] = v; AT(y, sy) = v; }
}
static void forget(Filter *f) { if (f) { free(f->k); free(f->state); free(f); } }
Filter *vDSP_biquad_CreateSetup(const double *k, Count stages) { return make(k, stages, 1); } void vDSP_biquad_DestroySetup(Filter *f) { forget(f); }
void vDSP_biquad(const Filter *f, float *state, const float *x, Stride sx, float *y, Stride sy, Count n) { run((const float (*)[5])f->k, 1, f->stages, state, x, sx, y, sy, n); }
// Many channels at once. The numbers for all channels of one stage are together.
Filter *vDSP_biquadm_CreateSetup(const double *k, Count stages, Count channels) { return make(k, stages, channels); } void vDSP_biquadm_DestroySetup(Filter *f) { forget(f); } void vDSP_biquadm_ResetState(Filter *f) { memset(f->state, 0, f->channels * (2 * f->stages + 2) * sizeof(float)); } void vDSP_biquadm_CopyState(Filter *to, const Filter *from) { memcpy(to->state, from->state, from->channels * (2 * from->stages + 2) * sizeof(float)); }
void vDSP_biquadm(Filter *f, const float **x, Stride sx, float **y, Stride sy, Count n) { for (Count c = 0; c < f->channels; c++) run((const float (*)[5])f->k + c, f->channels, f->stages, f->state + c * (2 * f->stages + 2), x[c], sx, y[c], sy, n); }
#define COEFFICIENTS(name, T) void vDSP_biquadm_SetCoefficients##name(Filter *f, const T *k, Count stage, Count channel, Count stages, Count channels) { for (Count s = 0; s < stages; s++) for (Count c = 0; c < channels; c++) for (Count i = 0; i < 5; i++) f->k[(stage + s) * f->channels + channel + c][i] = (float)k[(s * channels + c) * 5 + i]; }
COEFFICIENTS(Double, double) COEFFICIENTS(Single, float)
