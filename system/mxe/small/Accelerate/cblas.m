// The C interface of BLAS. The work is done by the routines with the names of
// Fortran (third_party/clapack), which know matrices by columns. A matrix by
// rows is the transposed one for them.
#include "blas.h"
#include <stdlib.h>
#define ROWS (o == 101)
static char trans(int t) { return t == 112 ? 'T' : t == 113 ? 'C' : 'N'; }
static char other(int t) { return t == 111 ? 'T' : 'N'; } // the transposed way
static char part(int u, int turn) { return (u == 121) != turn ? 'U' : 'L'; }
static char unit(int d) { return d == 132 ? 'U' : 'N'; }
static char side(int s, int turn) { return (s == 141) != turn ? 'L' : 'R'; }

// ---- Vectors
#define VECTOR(p, T) \
  void cblas_##p##swap(int n, T *x, int ix, T *y, int iy) { p##swap_(&n, x, &ix, y, &iy); } \
  void cblas_##p##copy(int n, const T *x, int ix, T *y, int iy) { p##copy_(&n, x, &ix, y, &iy); }
VECTOR(s, float) VECTOR(d, double) VECTOR(c, C32) VECTOR(z, C64)
#define REAL(p, T) \
  void cblas_##p##scal(int n, T a, T *x, int ix) { p##scal_(&n, &a, x, &ix); } \
  void cblas_##p##axpy(int n, T a, const T *x, int ix, T *y, int iy) { p##axpy_(&n, &a, x, &ix, y, &iy); } \
  T cblas_##p##dot(int n, const T *x, int ix, const T *y, int iy) { return (T)p##dot_(&n, x, &ix, y, &iy); } \
  T cblas_##p##nrm2(int n, const T *x, int ix) { return (T)p##nrm2_(&n, x, &ix); } \
  T cblas_##p##asum(int n, const T *x, int ix) { return (T)p##asum_(&n, x, &ix); } \
  int cblas_i##p##amax(int n, const T *x, int ix) { int k = i##p##amax_(&n, x, &ix); return k ? k - 1 : 0; } \
  void cblas_##p##rot(int n, T *x, int ix, T *y, int iy, T c, T s) { p##rot_(&n, x, &ix, y, &iy, &c, &s); } \
  void cblas_##p##rotg(T *a, T *b, T *c, T *s) { p##rotg_(a, b, c, s); } \
  void cblas_##p##rotm(int n, T *x, int ix, T *y, int iy, const T *h) { p##rotm_(&n, x, &ix, y, &iy, h); } \
  void cblas_##p##rotmg(T *a, T *b, T *x, T y, T *h) { p##rotmg_(a, b, x, &y, h); }
REAL(s, float) REAL(d, double)
float cblas_sdsdot(int n, float a, const float *x, int ix, const float *y, int iy) { return (float)sdsdot_(&n, &a, x, &ix, y, &iy); }
double cblas_dsdot(int n, const float *x, int ix, const float *y, int iy) { return dsdot_(&n, x, &ix, y, &iy); }
#define COMPLEX(p, r, T, R) \
  void cblas_##p##scal(int n, const T *a, T *x, int ix) { p##scal_(&n, a, x, &ix); } void cblas_##p##r##scal(int n, R a, T *x, int ix) { p##r##scal_(&n, &a, x, &ix); } \
  void cblas_##p##axpy(int n, const T *a, const T *x, int ix, T *y, int iy) { p##axpy_(&n, a, x, &ix, y, &iy); } \
  void cblas_##p##dotu_sub(int n, const T *x, int ix, const T *y, int iy, T *out) { p##dotu_(out, &n, x, &ix, y, &iy); } \
  void cblas_##p##dotc_sub(int n, const T *x, int ix, const T *y, int iy, T *out) { p##dotc_(out, &n, x, &ix, y, &iy); } \
  R cblas_##r##p##nrm2(int n, const T *x, int ix) { return (R)r##p##nrm2_(&n, x, &ix); } R cblas_##r##p##asum(int n, const T *x, int ix) { return (R)r##p##asum_(&n, x, &ix); } \
  int cblas_i##p##amax(int n, const T *x, int ix) { int k = i##p##amax_(&n, x, &ix); return k ? k - 1 : 0; } \
  void cblas_##p##rotg(T *a, T *b, R *c, T *s) { p##rotg_(a, b, c, s); } void cblas_##p##r##rot(int n, T *x, int ix, T *y, int iy, R c, R s) { p##r##rot_(&n, x, &ix, y, &iy, &c, &s); }
COMPLEX(c, s, C32, float) COMPLEX(z, d, C64, double)

// ---- A matrix and vectors
#define MATRIX_VECTOR(p, T, V, A) \
  static void p##mv(int o, int t, int m, int n, V a, const T *x, int l, const T *v, int iv, V b, T *w, int iw) { char c = ROWS ? other(t) : trans(t); p##gemv_(&c, ROWS ? &n : &m, ROWS ? &m : &n, A a, x, &l, v, &iv, A b, w, &iw); } \
  static void p##bv(int o, int t, int m, int n, int kl, int ku, V a, const T *x, int l, const T *v, int iv, V b, T *w, int iw) { char c = ROWS ? other(t) : trans(t); p##gbmv_(&c, ROWS ? &n : &m, ROWS ? &m : &n, ROWS ? &ku : &kl, ROWS ? &kl : &ku, A a, x, &l, v, &iv, A b, w, &iw); }
MATRIX_VECTOR(s, float, float, &) MATRIX_VECTOR(d, double, double, &) MATRIX_VECTOR(c, C32, const C32 *, ) MATRIX_VECTOR(z, C64, const C64 *, )
#define TRIANGLE(p, T) \
  static void p##tr(int o, int solve, int u, int t, int d, int n, const T *a, int l, T *x, int ix) { char up = part(u, ROWS), c = ROWS ? other(t) : trans(t), e = unit(d); (solve ? p##trsv_ : p##trmv_)(&up, &c, &e, &n, a, &l, x, &ix); } \
  static void p##tb(int o, int solve, int u, int t, int d, int n, int k, const T *a, int l, T *x, int ix) { char up = part(u, ROWS), c = ROWS ? other(t) : trans(t), e = unit(d); (solve ? p##tbsv_ : p##tbmv_)(&up, &c, &e, &n, &k, a, &l, x, &ix); } \
  static void p##tp(int o, int solve, int u, int t, int d, int n, const T *a, T *x, int ix) { char up = part(u, ROWS), c = ROWS ? other(t) : trans(t), e = unit(d); (solve ? p##tpsv_ : p##tpmv_)(&up, &c, &e, &n, a, x, &ix); }
TRIANGLE(s, float) TRIANGLE(d, double) TRIANGLE(c, C32) TRIANGLE(z, C64)
#define REAL2(p, T) \
  void cblas_##p##gemv(int o, int t, int m, int n, T a, const T *x, int l, const T *v, int iv, T b, T *w, int iw) { p##mv(o, t, m, n, a, x, l, v, iv, b, w, iw); } \
  void cblas_##p##gbmv(int o, int t, int m, int n, int kl, int ku, T a, const T *x, int l, const T *v, int iv, T b, T *w, int iw) { p##bv(o, t, m, n, kl, ku, a, x, l, v, iv, b, w, iw); } \
  void cblas_##p##trmv(int o, int u, int t, int d, int n, const T *a, int l, T *x, int ix) { p##tr(o, 0, u, t, d, n, a, l, x, ix); } void cblas_##p##trsv(int o, int u, int t, int d, int n, const T *a, int l, T *x, int ix) { p##tr(o, 1, u, t, d, n, a, l, x, ix); } \
  void cblas_##p##tbmv(int o, int u, int t, int d, int n, int k, const T *a, int l, T *x, int ix) { p##tb(o, 0, u, t, d, n, k, a, l, x, ix); } void cblas_##p##tbsv(int o, int u, int t, int d, int n, int k, const T *a, int l, T *x, int ix) { p##tb(o, 1, u, t, d, n, k, a, l, x, ix); } \
  void cblas_##p##tpmv(int o, int u, int t, int d, int n, const T *a, T *x, int ix) { p##tp(o, 0, u, t, d, n, a, x, ix); } void cblas_##p##tpsv(int o, int u, int t, int d, int n, const T *a, T *x, int ix) { p##tp(o, 1, u, t, d, n, a, x, ix); } \
  void cblas_##p##symv(int o, int u, int n, T a, const T *x, int l, const T *v, int iv, T b, T *w, int iw) { char c = part(u, ROWS); p##symv_(&c, &n, &a, x, &l, v, &iv, &b, w, &iw); } \
  void cblas_##p##sbmv(int o, int u, int n, int k, T a, const T *x, int l, const T *v, int iv, T b, T *w, int iw) { char c = part(u, ROWS); p##sbmv_(&c, &n, &k, &a, x, &l, v, &iv, &b, w, &iw); } \
  void cblas_##p##spmv(int o, int u, int n, T a, const T *x, const T *v, int iv, T b, T *w, int iw) { char c = part(u, ROWS); p##spmv_(&c, &n, &a, x, v, &iv, &b, w, &iw); } \
  void cblas_##p##ger(int o, int m, int n, T a, const T *x, int ix, const T *y, int iy, T *z, int l) { if (ROWS) p##ger_(&n, &m, &a, y, &iy, x, &ix, z, &l); else p##ger_(&m, &n, &a, x, &ix, y, &iy, z, &l); } \
  void cblas_##p##syr(int o, int u, int n, T a, const T *x, int ix, T *z, int l) { char c = part(u, ROWS); p##syr_(&c, &n, &a, x, &ix, z, &l); } void cblas_##p##spr(int o, int u, int n, T a, const T *x, int ix, T *z) { char c = part(u, ROWS); p##spr_(&c, &n, &a, x, &ix, z); } \
  void cblas_##p##syr2(int o, int u, int n, T a, const T *x, int ix, const T *y, int iy, T *z, int l) { char c = part(u, ROWS); p##syr2_(&c, &n, &a, x, &ix, y, &iy, z, &l); } void cblas_##p##spr2(int o, int u, int n, T a, const T *x, int ix, const T *y, int iy, T *z) { char c = part(u, ROWS); p##spr2_(&c, &n, &a, x, &ix, y, &iy, z); }
REAL2(s, float) REAL2(d, double)

// With complex numbers the transposed matrix is not enough where the
// conjugate one is meant: the vectors are conjugated before and after.
#define COMPLEX2(p, T, R) \
  static void p##flip(int n, T *x, int ix) { if (ix < 0) ix = -ix; for (long i = 0; i < n; i++) x[i * ix].i = -x[i * ix].i; } \
  static T *p##conj(int n, const T *x, int ix) { T *y = malloc(sizeof(T) * (size_t)(n > 0 ? n : 1)); if (!y) abort(); long at = ix < 0 ? (1 - (long)n) * ix : 0; for (long i = 0; i < n; i++) { y[i].r = x[at + i * ix].r; y[i].i = -x[at + i * ix].i; } return y; } \
  static T p##not(const T *a) { return (T){a->r, -a->i}; } \
  void cblas_##p##gemv(int o, int t, int m, int n, const T *a, const T *x, int l, const T *v, int iv, const T *b, T *w, int iw) { if (!ROWS || t != 113) { p##mv(o, t, m, n, a, x, l, v, iv, b, w, iw); return; } T na = p##not(a), nb = p##not(b), *c = p##conj(m, v, iv); int one = 1; p##flip(n, w, iw); p##gemv_("N", &n, &m, &na, x, &l, c, &one, &nb, w, &iw); p##flip(n, w, iw); free(c); } \
  void cblas_##p##gbmv(int o, int t, int m, int n, int kl, int ku, const T *a, const T *x, int l, const T *v, int iv, const T *b, T *w, int iw) { if (!ROWS || t != 113) { p##bv(o, t, m, n, kl, ku, a, x, l, v, iv, b, w, iw); return; } T na = p##not(a), nb = p##not(b), *c = p##conj(m, v, iv); int one = 1; p##flip(n, w, iw); p##gbmv_("N", &n, &m, &ku, &kl, &na, x, &l, c, &one, &nb, w, &iw); p##flip(n, w, iw); free(c); } \
  static void p##both(int o, int t, int n, T *x, int ix) { if (ROWS && t == 113) p##flip(n, x, ix); } \
  void cblas_##p##trmv(int o, int u, int t, int d, int n, const T *a, int l, T *x, int ix) { p##both(o, t, n, x, ix); p##tr(o, 0, u, t, d, n, a, l, x, ix); p##both(o, t, n, x, ix); } void cblas_##p##trsv(int o, int u, int t, int d, int n, const T *a, int l, T *x, int ix) { p##both(o, t, n, x, ix); p##tr(o, 1, u, t, d, n, a, l, x, ix); p##both(o, t, n, x, ix); } \
  void cblas_##p##tbmv(int o, int u, int t, int d, int n, int k, const T *a, int l, T *x, int ix) { p##both(o, t, n, x, ix); p##tb(o, 0, u, t, d, n, k, a, l, x, ix); p##both(o, t, n, x, ix); } void cblas_##p##tbsv(int o, int u, int t, int d, int n, int k, const T *a, int l, T *x, int ix) { p##both(o, t, n, x, ix); p##tb(o, 1, u, t, d, n, k, a, l, x, ix); p##both(o, t, n, x, ix); } \
  void cblas_##p##tpmv(int o, int u, int t, int d, int n, const T *a, T *x, int ix) { p##both(o, t, n, x, ix); p##tp(o, 0, u, t, d, n, a, x, ix); p##both(o, t, n, x, ix); } void cblas_##p##tpsv(int o, int u, int t, int d, int n, const T *a, T *x, int ix) { p##both(o, t, n, x, ix); p##tp(o, 1, u, t, d, n, a, x, ix); p##both(o, t, n, x, ix); } \
  void cblas_##p##hemv(int o, int u, int n, const T *a, const T *x, int l, const T *v, int iv, const T *b, T *w, int iw) { char c = part(u, ROWS); int one = 1; if (!ROWS) { p##hemv_(&c, &n, a, x, &l, v, &iv, b, w, &iw); return; } T na = p##not(a), nb = p##not(b), *q = p##conj(n, v, iv); p##flip(n, w, iw); p##hemv_(&c, &n, &na, x, &l, q, &one, &nb, w, &iw); p##flip(n, w, iw); free(q); } \
  void cblas_##p##hbmv(int o, int u, int n, int k, const T *a, const T *x, int l, const T *v, int iv, const T *b, T *w, int iw) { char c = part(u, ROWS); int one = 1; if (!ROWS) { p##hbmv_(&c, &n, &k, a, x, &l, v, &iv, b, w, &iw); return; } T na = p##not(a), nb = p##not(b), *q = p##conj(n, v, iv); p##flip(n, w, iw); p##hbmv_(&c, &n, &k, &na, x, &l, q, &one, &nb, w, &iw); p##flip(n, w, iw); free(q); } \
  void cblas_##p##hpmv(int o, int u, int n, const T *a, const T *x, const T *v, int iv, const T *b, T *w, int iw) { char c = part(u, ROWS); int one = 1; if (!ROWS) { p##hpmv_(&c, &n, a, x, v, &iv, b, w, &iw); return; } T na = p##not(a), nb = p##not(b), *q = p##conj(n, v, iv); p##flip(n, w, iw); p##hpmv_(&c, &n, &na, x, q, &one, &nb, w, &iw); p##flip(n, w, iw); free(q); } \
  void cblas_##p##geru(int o, int m, int n, const T *a, const T *x, int ix, const T *y, int iy, T *z, int l) { if (ROWS) p##geru_(&n, &m, a, y, &iy, x, &ix, z, &l); else p##geru_(&m, &n, a, x, &ix, y, &iy, z, &l); } \
  void cblas_##p##gerc(int o, int m, int n, const T *a, const T *x, int ix, const T *y, int iy, T *z, int l) { if (!ROWS) { p##gerc_(&m, &n, a, x, &ix, y, &iy, z, &l); return; } int one = 1; T *q = p##conj(n, y, iy); p##geru_(&n, &m, a, q, &one, x, &ix, z, &l); free(q); } \
  void cblas_##p##her(int o, int u, int n, R a, const T *x, int ix, T *z, int l) { char c = part(u, ROWS); if (!ROWS) { p##her_(&c, &n, &a, x, &ix, z, &l); return; } int one = 1; T *q = p##conj(n, x, ix); p##her_(&c, &n, &a, q, &one, z, &l); free(q); } \
  void cblas_##p##hpr(int o, int u, int n, R a, const T *x, int ix, T *z) { char c = part(u, ROWS); if (!ROWS) { p##hpr_(&c, &n, &a, x, &ix, z); return; } int one = 1; T *q = p##conj(n, x, ix); p##hpr_(&c, &n, &a, q, &one, z); free(q); } \
  void cblas_##p##her2(int o, int u, int n, const T *a, const T *x, int ix, const T *y, int iy, T *z, int l) { char c = part(u, ROWS); if (!ROWS) { p##her2_(&c, &n, a, x, &ix, y, &iy, z, &l); return; } int one = 1; T *q = p##conj(n, x, ix), *r = p##conj(n, y, iy); p##her2_(&c, &n, a, r, &one, q, &one, z, &l); free(q); free(r); } \
  void cblas_##p##hpr2(int o, int u, int n, const T *a, const T *x, int ix, const T *y, int iy, T *z) { char c = part(u, ROWS); if (!ROWS) { p##hpr2_(&c, &n, a, x, &ix, y, &iy, z); return; } int one = 1; T *q = p##conj(n, x, ix), *r = p##conj(n, y, iy); p##hpr2_(&c, &n, a, r, &one, q, &one, z); free(q); free(r); }
COMPLEX2(c, C32, float) COMPLEX2(z, C64, double)

// ---- Matrices
#define MATRICES(p, T, V, A) \
  void cblas_##p##gemm(int o, int ta, int tb, int m, int n, int k, V a, const T *x, int lx, const T *y, int ly, V b, T *z, int lz) { char s = trans(ta), t = trans(tb); if (ROWS) p##gemm_(&t, &s, &n, &m, &k, A a, y, &ly, x, &lx, A b, z, &lz); else p##gemm_(&s, &t, &m, &n, &k, A a, x, &lx, y, &ly, A b, z, &lz); } \
  void cblas_##p##symm(int o, int s, int u, int m, int n, V a, const T *x, int lx, const T *y, int ly, V b, T *z, int lz) { char e = side(s, ROWS), c = part(u, ROWS); p##symm_(&e, &c, ROWS ? &n : &m, ROWS ? &m : &n, A a, x, &lx, y, &ly, A b, z, &lz); } \
  void cblas_##p##syrk(int o, int u, int t, int n, int k, V a, const T *x, int lx, V b, T *z, int lz) { char c = part(u, ROWS), s = ROWS ? other(t) : trans(t); p##syrk_(&c, &s, &n, &k, A a, x, &lx, A b, z, &lz); } \
  void cblas_##p##syr2k(int o, int u, int t, int n, int k, V a, const T *x, int lx, const T *y, int ly, V b, T *z, int lz) { char c = part(u, ROWS), s = ROWS ? other(t) : trans(t); p##syr2k_(&c, &s, &n, &k, A a, x, &lx, y, &ly, A b, z, &lz); } \
  void cblas_##p##trmm(int o, int s, int u, int t, int d, int m, int n, V a, const T *x, int lx, T *y, int ly) { char e = side(s, ROWS), c = part(u, ROWS), w = trans(t), f = unit(d); p##trmm_(&e, &c, &w, &f, ROWS ? &n : &m, ROWS ? &m : &n, A a, x, &lx, y, &ly); } \
  void cblas_##p##trsm(int o, int s, int u, int t, int d, int m, int n, V a, const T *x, int lx, T *y, int ly) { char e = side(s, ROWS), c = part(u, ROWS), w = trans(t), f = unit(d); p##trsm_(&e, &c, &w, &f, ROWS ? &n : &m, ROWS ? &m : &n, A a, x, &lx, y, &ly); }
MATRICES(s, float, float, &) MATRICES(d, double, double, &) MATRICES(c, C32, const C32 *, ) MATRICES(z, C64, const C64 *, )
#define HERMITIAN(p, T, R) \
  void cblas_##p##hemm(int o, int s, int u, int m, int n, const T *a, const T *x, int lx, const T *y, int ly, const T *b, T *z, int lz) { char e = side(s, ROWS), c = part(u, ROWS); p##hemm_(&e, &c, ROWS ? &n : &m, ROWS ? &m : &n, a, x, &lx, y, &ly, b, z, &lz); } \
  void cblas_##p##herk(int o, int u, int t, int n, int k, R a, const T *x, int lx, R b, T *z, int lz) { char c = part(u, ROWS), s = (t == 111) != ROWS ? 'N' : 'C'; p##herk_(&c, &s, &n, &k, &a, x, &lx, &b, z, &lz); } \
  void cblas_##p##her2k(int o, int u, int t, int n, int k, const T *a, const T *x, int lx, const T *y, int ly, R b, T *z, int lz) { char c = part(u, ROWS), s = (t == 111) != ROWS ? 'N' : 'C'; T na = ROWS ? p##not(a) : *a; p##her2k_(&c, &s, &n, &k, &na, x, &lx, y, &ly, &b, z, &lz); }
HERMITIAN(c, C32, float) HERMITIAN(z, C64, double)

// Programs for macOS 13.3 and later call some of these by names of their own.
void newer_scopy(int, const float *, int, float *, int) __asm("_cblas_scopy$NEWLAPACK"); void newer_scopy(int n, const float *x, int ix, float *y, int iy) { cblas_scopy(n, x, ix, y, iy); }
void newer_sgemm(int, int, int, int, int, int, float, const float *, int, const float *, int, float, float *, int) __asm("_cblas_sgemm$NEWLAPACK"); void newer_sgemm(int o, int ta, int tb, int m, int n, int k, float a, const float *x, int lx, const float *y, int ly, float b, float *z, int lz) { cblas_sgemm(o, ta, tb, m, n, k, a, x, lx, y, ly, b, z, lz); }
int ssyev_(char *, char *, int *, float *, int *, float *, float *, int *, int *); void newer_ssyev(char *, char *, int *, float *, int *, float *, float *, int *, int *) __asm("_ssyev$NEWLAPACK"); void newer_ssyev(char *j, char *u, int *n, float *a, int *l, float *w, float *work, int *size, int *info) { ssyev_(j, u, n, a, l, w, work, size, info); }
