// Calculations with whole arrays, for sound: Accelerate.
#include <CoreFoundation/CoreFoundation.h>
#include <math.h>
#include <stdio.h>
typedef long S; typedef unsigned long N; typedef struct { float re, im; } Pair; typedef struct { float *re, *im; } Split;
void *vDSP_DFT_zop_CreateSetup(void *, N, int); void *vDSP_DFT_zrop_CreateSetup(void *, N, int); void vDSP_DFT_DestroySetup(void *); void vDSP_DFT_Execute(const void *, const float *, const float *, float *, float *);
void *vDSP_create_fftsetup(N, int); void vDSP_destroy_fftsetup(void *); void vDSP_fft_zrip(void *, const Split *, S, N, int); void vDSP_fft_zip(void *, const Split *, S, N, int); void vDSP_ctoz(const Pair *, S, const Split *, S, N); void vDSP_ztoc(const Split *, S, Pair *, S, N);
void *vDSP_biquad_CreateSetup(const double *, N); void vDSP_biquad_DestroySetup(void *); void vDSP_biquad(void *, float *, const float *, S, float *, S, N);
void *vDSP_biquadm_CreateSetup(const double *, N, N); void vDSP_biquadm_DestroySetup(void *); void vDSP_biquadm(void *, const float **, S, float **, S, N);
void vDSP_conv(const float *, S, const float *, S, float *, S, N, N); void vDSP_vsort(float *, N, int); void vDSP_vsorti(const float *, N *, N *, N, int); void vDSP_mmul(const float *, S, const float *, S, float *, S, N, N, N); void vDSP_mtrans(const float *, S, float *, S, N, N);
void vDSP_maxvi(const float *, S, float *, N *, N); void vDSP_polar(const float *, S, float *, S, N); void vDSP_rect(const float *, S, float *, S, N); void vDSP_zvmul(const Split *, S, const Split *, S, const Split *, S, N, int); void vvsqrtf(float *, const float *, const int *);
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("arrays: line %d: %s\n", __LINE__, #x); } } while (0)
static float noise(void) { static unsigned s = 7; s = s * 1103515245 + 12345; return (float)(s >> 16 & 0x7fff) / 16384 - 1; }
// The largest difference between two arrays.
static float apart(const float *a, const float *b, N n) { float d = 0; for (N i = 0; i < n; i++) d = fmaxf(d, fabsf(a[i] - b[i])); return d; }
// The sum that a transform is defined by.
static void slow(const float *re, const float *im, float *x, float *y, N n, int way) { for (N k = 0; k < n; k++) { double p = 0, q = 0; for (N i = 0; i < n; i++) { double w = -2 * M_PI * way * (double)(i * k % n) / (double)n; p += re[i] * cos(w) - im[i] * sin(w); q += re[i] * sin(w) + im[i] * cos(w); } x[k] = (float)p; y[k] = (float)q; } }

static void transforms(void) {
  static float re[960], im[960], x[960], y[960], p[960], q[960], a[960], b[960];
  for (N n = 0, i = 0; i < 8; i++) {
    n = (N[]){8, 16, 24, 40, 64, 120, 480, 960}[i]; for (N j = 0; j < n; j++) { re[j] = noise(); im[j] = noise(); }
    for (int way = 1; way >= -1; way -= 2) { void *t = vDSP_DFT_zop_CreateSetup(NULL, n, way); CHECK(t); vDSP_DFT_Execute(t, re, im, x, y); slow(re, im, p, q, n, way); CHECK(apart(x, p, n) < 1e-3f && apart(y, q, n) < 1e-3f); vDSP_DFT_DestroySetup(t); }
    if (n < 16) continue;
    // Real numbers: even places in one array, odd ones in the other, the result is twice as large.
    N h = n / 2; for (N j = 0; j < n; j++) { p[j] = noise(); q[j] = 0; } for (N j = 0; j < h; j++) { re[j] = p[2 * j]; im[j] = p[2 * j + 1]; } slow(p, q, x, y, n, 1); void *t = vDSP_DFT_zrop_CreateSetup(NULL, n, 1), *back = vDSP_DFT_zrop_CreateSetup(NULL, n, -1); vDSP_DFT_Execute(t, re, im, a, b);
    float d = fmaxf(fabsf(a[0] - 2 * x[0]), fabsf(b[0] - 2 * x[h])); for (N j = 1; j < h; j++) d = fmaxf(d, fmaxf(fabsf(a[j] - 2 * x[j]), fabsf(b[j] - 2 * y[j]))); CHECK(d < 2e-3f);
    vDSP_DFT_Execute(back, a, b, p, q); for (N j = 0; j < h; j++) { p[j] /= 2 * (float)n; q[j] /= 2 * (float)n; } CHECK(apart(p, re, h) < 1e-5f && apart(q, im, h) < 1e-5f); vDSP_DFT_DestroySetup(t); vDSP_DFT_DestroySetup(back);
  }
  CHECK(!vDSP_DFT_zop_CreateSetup(NULL, 14, 1) && !vDSP_DFT_zrop_CreateSetup(NULL, 8, 1));
  // In place, with a plan for longer ones.
  Pair in[32], out[32]; for (int i = 0; i < 32; i++) in[i] = (Pair){noise(), noise()}; Split s = {re, im}; void *plan = vDSP_create_fftsetup(8, 0); vDSP_ctoz(in, 2, &s, 1, 32); vDSP_fft_zrip(plan, &s, 1, 6, 1); vDSP_fft_zrip(plan, &s, 1, 6, -1); vDSP_ztoc(&s, 1, out, 2, 32);
  float d = 0; for (int i = 0; i < 32; i++) d = fmaxf(d, fmaxf(fabsf(out[i].re / 128 - in[i].re), fabsf(out[i].im / 128 - in[i].im))); CHECK(d < 1e-5f); vDSP_destroy_fftsetup(plan);
  { // In double precision, against the sum of the definition, and back.
    typedef struct { double *re, *im; } Parts; extern void *vDSP_create_fftsetupD(N, int); extern void vDSP_destroy_fftsetupD(void *), vDSP_fft_zriptD(void *, const Parts *, S, const Parts *, N, int), vDSP_ctozD(const void *, S, const Parts *, S, N), vDSP_ztocD(const Parts *, S, void *, S, N), vDSP_zvmagsD(const Parts *, S, double *, S, N);
    double x[64], back[64], r[32], m[32], power[32], off = 0; for (int i = 0; i < 64; i++) x[i] = noise(); Parts z = {r, m}; void *setup = vDSP_create_fftsetupD(6, 0); vDSP_ctozD(x, 2, &z, 1, 32); vDSP_fft_zriptD(setup, &z, 1, &z, 6, 1);
    for (int k = 1; k < 32; k++) { double a = 0, b = 0; for (int i = 0; i < 64; i++) { a += x[i] * cos(2 * M_PI * k * i / 64); b -= x[i] * sin(2 * M_PI * k * i / 64); } off = fmax(off, fmax(fabs(r[k] - 2 * a), fabs(m[k] - 2 * b))); }
    CHECK(off < 1e-12); vDSP_zvmagsD(&z, 1, power, 1, 32); CHECK(power[5] == r[5] * r[5] + m[5] * m[5]);
    vDSP_fft_zriptD(setup, &z, 1, &z, 6, -1); vDSP_ztocD(&z, 1, back, 2, 32); off = 0; for (int i = 0; i < 64; i++) off = fmax(off, fabs(back[i] / 128 - x[i])); CHECK(off < 1e-14); vDSP_destroy_fftsetupD(setup);
  }
}

static void filters(void) {
  double k[10] = {0.2, 0.3, 0.1, -0.5, 0.25, 0.9, -0.4, 0.05, 0.1, -0.2}; float x[64], y[64], z[64], state[6] = {0}; for (int i = 0; i < 64; i++) x[i] = noise();
  void *f = vDSP_biquad_CreateSetup(k, 2); vDSP_biquad(f, state, x, 1, y, 1, 20); vDSP_biquad(f, state, x + 20, 1, y + 20, 1, 44); vDSP_biquad_DestroySetup(f);
  double v[64]; for (int i = 0; i < 64; i++) v[i] = x[i];
  for (int s = 0; s < 2; s++) { double w[64]; const double *c = k + 5 * s; for (int i = 0; i < 64; i++) w[i] = c[0] * v[i] + (i > 0 ? c[1] * v[i - 1] - c[3] * w[i - 1] : 0) + (i > 1 ? c[2] * v[i - 2] - c[4] * w[i - 2] : 0); memcpy(v, w, sizeof v); }
  for (int i = 0; i < 64; i++) z[i] = (float)v[i]; CHECK(apart(y, z, 64) < 1e-5f);
  // Two channels, the second one unchanged.
  double both[20]; for (int s = 0; s < 2; s++) { memcpy(both + 10 * s, k + 5 * s, 40); memcpy(both + 10 * s + 5, (double[5]){1}, 40); } float l[64], r[64]; const float *from[] = {x, x}; float *to[] = {l, r}; f = vDSP_biquadm_CreateSetup(both, 2, 2); vDSP_biquadm(f, from, 1, to, 1, 64); CHECK(apart(l, z, 64) < 1e-5f && apart(r, x, 64) == 0); vDSP_biquadm_DestroySetup(f);
  float c[3]; vDSP_conv((float[]){1, 2, 3, 4, 5}, 1, (float[]){1, 10, 100}, 1, c, 1, 3, 3); CHECK(c[0] == 321 && c[1] == 432 && c[2] == 543); const float turned[] = {1, 10, 100}; vDSP_conv((float[]){1, 2, 3, 4, 5}, 1, turned + 2, -1, c, 1, 3, 3); CHECK(c[0] == 123 && c[2] == 345);
}

typedef struct { void *data; N height, width; size_t row; } Picture;
long vImageBufferFill_ARGB8888(const Picture *, const uint8_t *, uint32_t); long vImageLookupTable_Planar8toPlanarF(const Picture *, const Picture *, const float *, uint32_t);
long vImagePermuteChannels_ARGB8888(const Picture *, const Picture *, const uint8_t *, uint32_t); long vImagePremultiplyData_RGBA8888(const Picture *, const Picture *, uint32_t);
static void pictures(void) {
  // The bytes behind a row stay as they are.
  uint8_t a[24]; memset(a, 9, 24); Picture p = {a, 2, 2, 12}; CHECK(!vImageBufferFill_ARGB8888(&p, (uint8_t[]){1, 2, 3, 4}, 0) && a[0] == 1 && a[7] == 4 && a[8] == 9 && a[12] == 1 && a[23] == 9);
  CHECK(!vImagePermuteChannels_ARGB8888(&p, &p, (uint8_t[]){3, 2, 1, 0}, 0) && a[0] == 4 && a[3] == 1 && a[8] == 9); CHECK(vImagePermuteChannels_ARGB8888(&p, &(Picture){a, 3, 2, 12}, (uint8_t[]){3, 2, 1, 0}, 0) < 0);
  uint8_t c[4] = {255, 100, 0, 128}; Picture q = {c, 1, 1, 4}; CHECK(!vImagePremultiplyData_RGBA8888(&q, &q, 0) && c[0] == 128 && c[1] == 50 && c[3] == 128);
  float table[256], out[2]; for (int i = 0; i < 256; i++) table[i] = i / 255.f; CHECK(!vImageLookupTable_Planar8toPlanarF(&(Picture){(uint8_t[]){0, 255}, 1, 2, 2}, &(Picture){out, 1, 2, 8}, table, 0) && out[0] == 0 && out[1] == 1);
}
int main(void) {
  transforms(); filters(); pictures();
  float a[] = {3, 1, 2}, m; N at[] = {0, 1, 2}, w; vDSP_vsorti(a, at, NULL, 3, 1); CHECK(at[0] == 1 && at[1] == 2 && at[2] == 0); vDSP_vsort(a, 3, -1); CHECK(a[0] == 3 && a[2] == 1); vDSP_maxvi((float[]){1, 0, 7, 0, 5, 0}, 2, &m, &w, 3); CHECK(m == 7 && w == 2);
  float p[4], t[6]; vDSP_mmul((float[]){1, 2, 3, 4, 5, 6}, 1, (float[]){1, 0, 0, 1, 1, 1}, 1, p, 1, 2, 2, 3); CHECK(p[0] == 4 && p[1] == 5 && p[2] == 10 && p[3] == 11); vDSP_mtrans((float[]){1, 2, 3, 4, 5, 6}, 1, t, 1, 3, 2); CHECK(t[0] == 1 && t[1] == 4 && t[2] == 2 && t[5] == 6);
  float q[2], back[2]; vDSP_polar((float[]){3, 4}, 2, q, 2, 1); vDSP_rect(q, 2, back, 2, 1); CHECK(q[0] == 5 && fabsf(back[0] - 3) < 1e-5f && fabsf(back[1] - 4) < 1e-5f);
  float x = 1, y = 2, u = 3, v = 4; Split i = {&x, &y}, j = {&u, &v}; vDSP_zvmul(&i, 1, &j, 1, &j, 1, 1, -1); CHECK(u == 11 && v == -2); vvsqrtf(p, (float[]){4, 9}, &(int){2}); CHECK(p[0] == 2 && p[1] == 3);
  printf("arrays: %d checks, %d failures\n", checks, failures); return failures != 0;
}
