// Calculations with matrices: BLAS and LAPACK in Accelerate. Every result is
// compared with the sum it is defined by.
#include <math.h>
#include <stdio.h>
#include <string.h>
typedef struct { double r, i; } Z; typedef struct { float r, i; } C;
void cblas_sgemm(int, int, int, int, int, int, float, const float *, int, const float *, int, float, float *, int); void cblas_zgemm(int, int, int, int, int, int, const Z *, const Z *, int, const Z *, int, const Z *, Z *, int);
void cblas_zgemv(int, int, int, int, const Z *, const Z *, int, const Z *, int, const Z *, Z *, int); void cblas_dgemv(int, int, int, int, double, const double *, int, const double *, int, double, double *, int);
void cblas_dgbmv(int, int, int, int, int, int, double, const double *, int, const double *, int, double, double *, int);
void cblas_dsymm(int, int, int, int, int, double, const double *, int, const double *, int, double, double *, int); void cblas_dsyrk(int, int, int, int, int, double, const double *, int, double, double *, int);
void cblas_zhemm(int, int, int, int, int, const Z *, const Z *, int, const Z *, int, const Z *, Z *, int); void cblas_zherk(int, int, int, int, int, double, const Z *, int, double, Z *, int); void cblas_zher2k(int, int, int, int, int, const Z *, const Z *, int, const Z *, int, double, Z *, int);
void cblas_dtrmv(int, int, int, int, int, const double *, int, double *, int); void cblas_ztrmv(int, int, int, int, int, const Z *, int, Z *, int); void cblas_ztrsv(int, int, int, int, int, const Z *, int, Z *, int); void cblas_ztrsm(int, int, int, int, int, int, int, const Z *, const Z *, int, Z *, int); void cblas_ztrmm(int, int, int, int, int, int, int, const Z *, const Z *, int, Z *, int);
void cblas_dger(int, int, int, double, const double *, int, const double *, int, double *, int); void cblas_zgerc(int, int, int, const Z *, const Z *, int, const Z *, int, Z *, int); void cblas_zher(int, int, int, double, const Z *, int, Z *, int); void cblas_zher2(int, int, int, const Z *, const Z *, int, const Z *, int, Z *, int); void cblas_zhemv(int, int, int, const Z *, const Z *, int, const Z *, int, const Z *, Z *, int);
void cblas_scopy(int, const float *, int, float *, int); void cblas_saxpy(int, float, const float *, int, float *, int); void cblas_sscal(int, float, float *, int); float cblas_sdot(int, const float *, int, const float *, int); int cblas_isamax(int, const float *, int); float cblas_snrm2(int, const float *, int); void cblas_cdotc_sub(int, const C *, int, const C *, int, C *); float cblas_scnrm2(int, const C *, int);
int sgetrf_(int *, int *, float *, int *, int *, int *); int sgetri_(int *, float *, int *, int *, float *, int *, int *); int dgesv_(int *, int *, double *, int *, int *, double *, int *, int *); int ssyev_(char *, char *, int *, float *, int *, float *, float *, int *, int *);
int dgesdd_(char *, int *, int *, double *, int *, double *, double *, int *, double *, int *, double *, int *, int *, int *); int dgels_(char *, int *, int *, int *, double *, int *, double *, int *, double *, int *, int *); int dpotrf_(char *, int *, double *, int *, int *); int dgeev_(char *, char *, int *, double *, int *, double *, double *, double *, int *, double *, int *, double *, int *, int *); int zheev_(char *, char *, int *, Z *, int *, double *, Z *, int *, double *, int *);
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("matrices: line %d: %s\n", __LINE__, #x); } } while (0)
static double noise(void) { static unsigned s = 7; s = s * 1103515245 + 12345; return (double)(s >> 16 & 0x7fff) / 16384 - 1; }
static Z add(Z a, Z b) { return (Z){a.r + b.r, a.i + b.i}; } static Z mul(Z a, Z b) { return (Z){a.r * b.r - a.i * b.i, a.r * b.i + a.i * b.r}; } static Z con(Z a) { return (Z){a.r, -a.i}; } static double off(Z a, Z b) { return hypot(a.r - b.r, a.i - b.i); }
enum { ROW = 101, COL, NO = 111, TR, CO, UP = 121, LO, NON = 131, UNIT, LEFT = 141, RIGHT, L = 7 };
#define IX(o, i, j) ((o) == ROW ? (i) * L + (j) : (j) * L + (i))
static Z pick(int o, int t, const Z *a, int i, int j) { return t == NO ? a[IX(o, i, j)] : t == TR ? a[IX(o, j, i)] : con(a[IX(o, j, i)]); }
static void fill(Z *a) { for (int i = 0; i < L * L; i++) a[i] = (Z){noise(), noise()}; }

static void products(void) {
  Z a[L * L], b[L * L], c[L * L], was[L * L], al = {.7, -.4}, be = {-.3, .9}; double worst = 0, reals = 0, vectors = 0;
  for (int o = ROW; o <= COL; o++) for (int s = NO; s <= CO; s++) for (int t = NO; t <= CO; t++) {
    int m = 4, n = 5, k = 3; fill(a); fill(b); fill(c); memcpy(was, c, sizeof c); cblas_zgemm(o, s, t, m, n, k, &al, a, L, b, L, &be, c, L);
    for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) { Z x = {0, 0}; for (int q = 0; q < k; q++) x = add(x, mul(pick(o, s, a, i, q), pick(o, t, b, q, j))); x = add(mul(al, x), mul(be, was[IX(o, i, j)])); worst = fmax(worst, off(x, c[IX(o, i, j)])); }
    float fa[L * L], fb[L * L], fc[L * L]; for (int i = 0; i < L * L; i++) { fa[i] = (float)a[i].r; fb[i] = (float)b[i].r; fc[i] = 9; } cblas_sgemm(o, s, t, m, n, k, 2, fa, L, fb, L, 0, fc, L);
    for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) { double x = 0; for (int q = 0; q < k; q++) x += pick(o, s, a, i, q).r * pick(o, t, b, q, j).r; reals = fmax(reals, fabs(2 * x - fc[IX(o, i, j)])); }
    if (t == NO) for (int step = -2; step <= 2; step += 4) { // backwards as well
      Z x[2 * L], y[2 * L], y0[2 * L]; for (int i = 0; i < 2 * L; i++) { x[i] = (Z){noise(), noise()}; y[i] = y0[i] = (Z){noise(), noise()}; } int in = s == NO ? n : m, out = s == NO ? m : n;
      cblas_zgemv(o, s, m, n, &al, a, L, x, step, &be, y, 1); for (int i = 0; i < out; i++) { Z z = {0, 0}; for (int q = 0; q < in; q++) z = add(z, mul(pick(o, s, a, i, q), x[step > 0 ? q * 2 : (in - 1 - q) * 2])); vectors = fmax(vectors, off(add(mul(al, z), mul(be, y0[i])), y[i])); }
    }
  }
  CHECK(worst < 1e-13); CHECK(reals < 1e-5); CHECK(vectors < 1e-13);
}
// What a matrix means of which only one half is given.
static Z half(int o, int u, const Z *a, int i, int j, int herm) { if (i == j) return herm ? (Z){a[IX(o, i, j)].r, 0} : a[IX(o, i, j)]; int here = u == UP ? i < j : i > j; Z z = here ? a[IX(o, i, j)] : a[IX(o, j, i)]; return !here && herm ? con(z) : z; }
static Z tri(int o, int u, int d, const Z *a, int i, int j) { if (i == j) return d == UNIT ? (Z){1, 0} : a[IX(o, i, j)]; return (u == UP ? i < j : i > j) ? a[IX(o, i, j)] : (Z){0, 0}; }
static Z tript(int o, int u, int t, int d, const Z *a, int i, int j) { return t == NO ? tri(o, u, d, a, i, j) : t == TR ? tri(o, u, d, a, j, i) : con(tri(o, u, d, a, j, i)); }

static void halves(void) {
  Z a[L * L], b[L * L], c[L * L], was[L * L], al = {.7, -.4}, be = {-.3, .9}; double hemm = 0, symm = 0, herk = 0, her2k = 0, hemv = 0, her = 0, her2 = 0, trmv = 0, trsv = 0, trmm = 0, trsm = 0, one = 0;
  for (int o = ROW; o <= COL; o++) for (int u = UP; u <= LO; u++) {
    for (int s = LEFT; s <= RIGHT; s++) {
      int m = 4, n = 5; fill(a); fill(b); fill(c); memcpy(was, c, sizeof c); cblas_zhemm(o, s, u, m, n, &al, a, L, b, L, &be, c, L);
      for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) { Z x = {0, 0}; for (int q = 0; q < (s == LEFT ? m : n); q++) x = add(x, s == LEFT ? mul(half(o, u, a, i, q, 1), b[IX(o, q, j)]) : mul(b[IX(o, i, q)], half(o, u, a, q, j, 1))); hemm = fmax(hemm, off(add(mul(al, x), mul(be, was[IX(o, i, j)])), c[IX(o, i, j)])); }
      double da[L * L], db[L * L], dc[L * L]; for (int i = 0; i < L * L; i++) { da[i] = a[i].r; db[i] = b[i].r; dc[i] = 0; } cblas_dsymm(o, s, u, m, n, 1, da, L, db, L, 0, dc, L);
      for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) { double x = 0; for (int q = 0; q < (s == LEFT ? m : n); q++) x += s == LEFT ? half(o, u, a, i, q, 0).r * db[IX(o, q, j)] : db[IX(o, i, q)] * half(o, u, a, q, j, 0).r; symm = fmax(symm, fabs(x - dc[IX(o, i, j)])); }
      for (int t = NO; t <= CO; t++) for (int d = NON; d <= UNIT; d++) {
        fill(a); fill(b); for (int i = 0; i < L; i++) a[i * L + i].r += 3; memcpy(c, b, sizeof b); cblas_ztrmm(o, s, u, t, d, m, n, &al, a, L, c, L);
        for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) { Z x = {0, 0}; for (int q = 0; q < (s == LEFT ? m : n); q++) x = add(x, s == LEFT ? mul(tript(o, u, t, d, a, i, q), b[IX(o, q, j)]) : mul(b[IX(o, i, q)], tript(o, u, t, d, a, q, j))); trmm = fmax(trmm, off(mul(al, x), c[IX(o, i, j)])); }
        Z back = {.7 / .65, .4 / .65}; cblas_ztrsm(o, s, u, t, d, m, n, &back, a, L, c, L); for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) trsm = fmax(trsm, off(b[IX(o, i, j)], c[IX(o, i, j)]));
      }
    }
    for (int t = NO; t <= CO; t += 2) { // the product with the conjugate transposed
      int n = 4, k = 3; fill(a); fill(b); fill(c); for (int i = 0; i < L; i++) c[i * L + i].i = 0; memcpy(was, c, sizeof c); cblas_zherk(o, u, t, n, k, .6, a, L, -.2, c, L);
      for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) { Z x = {0, 0}; for (int q = 0; q < k; q++) x = add(x, t == NO ? mul(a[IX(o, i, q)], con(a[IX(o, j, q)])) : mul(con(a[IX(o, q, i)]), a[IX(o, q, j)])); Z w = was[IX(o, i, j)]; if (i == j || (u == UP) == (i < j)) w = (Z){.6 * x.r - .2 * w.r, .6 * x.i - .2 * w.i}; herk = fmax(herk, off(w, c[IX(o, i, j)])); }
      memcpy(c, was, sizeof c); cblas_zher2k(o, u, t, n, k, &al, a, L, b, L, .5, c, L);
      for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) { Z x = {0, 0}; for (int q = 0; q < k; q++) { Z p = t == NO ? mul(a[IX(o, i, q)], con(b[IX(o, j, q)])) : mul(con(a[IX(o, q, i)]), b[IX(o, q, j)]), r = t == NO ? mul(b[IX(o, i, q)], con(a[IX(o, j, q)])) : mul(con(b[IX(o, q, i)]), a[IX(o, q, j)]); x = add(x, add(mul(al, p), mul(con(al), r))); }
        Z w = was[IX(o, i, j)]; if (i == j || (u == UP) == (i < j)) w = (Z){x.r + .5 * w.r, x.i + .5 * w.i}; her2k = fmax(her2k, off(w, c[IX(o, i, j)])); }
    }
    Z x[L], y[L], z[L]; int n = 5; fill(a); fill(c); for (int i = 0; i < L; i++) { x[i] = (Z){noise(), noise()}; y[i] = z[i] = (Z){noise(), noise()}; c[i * L + i].i = 0; }
    cblas_zhemv(o, u, n, &al, a, L, x, 1, &be, y, 1); for (int i = 0; i < n; i++) { Z w = {0, 0}; for (int q = 0; q < n; q++) w = add(w, mul(half(o, u, a, i, q, 1), x[q])); hemv = fmax(hemv, off(add(mul(al, w), mul(be, z[i])), y[i])); }
    memcpy(was, c, sizeof c); cblas_zher(o, u, n, .8, x, 1, c, L); for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) { Z w = was[IX(o, i, j)], p = mul(x[i], con(x[j])); if (i == j || (u == UP) == (i < j)) w = (Z){w.r + .8 * p.r, w.i + .8 * p.i}; her = fmax(her, off(w, c[IX(o, i, j)])); }
    memcpy(c, was, sizeof c); cblas_zher2(o, u, n, &al, x, 1, z, 1, c, L); for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) { Z w = was[IX(o, i, j)]; if (i == j || (u == UP) == (i < j)) w = add(w, add(mul(al, mul(x[i], con(z[j]))), mul(con(al), mul(z[i], con(x[j]))))); her2 = fmax(her2, off(w, c[IX(o, i, j)])); }
    memcpy(c, was, sizeof c); cblas_zgerc(o, 4, n, &al, x, 1, z, 1, c, L); for (int i = 0; i < 4; i++) for (int j = 0; j < n; j++) one = fmax(one, off(add(was[IX(o, i, j)], mul(al, mul(x[i], con(z[j])))), c[IX(o, i, j)]));
    for (int t = NO; t <= CO; t++) for (int d = NON; d <= UNIT; d++) { fill(a); for (int i = 0; i < L; i++) a[i * L + i].r += 3; memcpy(y, x, sizeof x); cblas_ztrmv(o, u, t, d, n, a, L, y, 1); for (int i = 0; i < n; i++) { Z w = {0, 0}; for (int q = 0; q < n; q++) w = add(w, mul(tript(o, u, t, d, a, i, q), x[q])); trmv = fmax(trmv, off(w, y[i])); } cblas_ztrsv(o, u, t, d, n, a, L, y, 1); for (int i = 0; i < n; i++) trsv = fmax(trsv, off(x[i], y[i])); }
  }
  CHECK(hemm < 1e-13); CHECK(symm < 1e-13); CHECK(herk < 1e-13); CHECK(her2k < 1e-13); CHECK(hemv < 1e-13); CHECK(her < 1e-13); CHECK(her2 < 1e-13); CHECK(one < 1e-13); CHECK(trmv < 1e-13); CHECK(trsv < 1e-11); CHECK(trmm < 1e-13); CHECK(trsm < 1e-11);
}
static void bands(void) { // a band: one line below the middle and two above it
  double worst = 0; int m = 5, n = 6, kl = 1, ku = 2; for (int o = ROW; o <= COL; o++) for (int t = NO; t <= TR; t++) { double full[5][6] = {{0}}, band[64] = {0}, x[6], y[6] = {0}; for (int i = 0; i < m; i++) for (int j = 0; j < n; j++) if (j - i <= ku && i - j <= kl) { full[i][j] = noise(); band[o == COL ? j * 5 + ku + i - j : i * 5 + kl + j - i] = full[i][j]; } for (int i = 0; i < 6; i++) x[i] = noise();
    cblas_dgbmv(o, t, m, n, kl, ku, 1, band, 5, x, 1, 0, y, 1); for (int i = 0; i < (t == NO ? m : n); i++) { double w = 0; for (int q = 0; q < (t == NO ? n : m); q++) w += (t == NO ? full[i][q] : full[q][i]) * x[q]; worst = fmax(worst, fabs(w - y[i])); } } CHECK(worst < 1e-14);
}
static void vectors(void) {
  float a[] = {1, -7, 3, 4}, b[4]; cblas_scopy(4, a, 1, b, 1); CHECK(!memcmp(a, b, 16)); cblas_saxpy(4, 2, a, 1, b, 1); CHECK(b[1] == -21 && b[3] == 12); cblas_sscal(2, .5f, b, 2); CHECK(b[0] == 1.5f && b[1] == -21 && b[2] == 4.5f); CHECK(cblas_sdot(4, a, 1, a, 1) == 75 && cblas_isamax(4, a, 1) == 1 && cblas_isamax(0, a, 1) == 0); CHECK(fabsf(cblas_snrm2(4, a, 1) - sqrtf(75)) < 1e-5f);
  C x[] = {{1, 2}, {3, -1}}, y[] = {{0, 1}, {2, 2}}, r; cblas_cdotc_sub(2, x, 1, y, 1, &r); CHECK(r.r == 6 && r.i == 9); CHECK(fabsf(cblas_scnrm2(2, x, 1) - sqrtf(15)) < 1e-5f);
}
typedef long S; typedef unsigned long N_; void vDSP_vsubD(const double *, S, const double *, S, double *, S, N_); void vDSP_vsmulD(const double *, S, const double *, double *, S, N_); void vDSP_dotprD(const double *, S, const double *, S, double *, N_); void vDSP_meanvD(const double *, S, double *, N_); void vDSP_minmgviD(const double *, S, double *, N_ *, N_); void vDSP_deq22D(const double *, S, const double *, double *, S, N_); void vDSP_vmsa(const float *, S, const float *, S, const float *, float *, S, N_); void vDSP_vmmsb(const float *, S, const float *, S, const float *, S, const float *, S, float *, S, N_); void vDSP_vgathr(const float *, const N_ *, S, float *, S, N_); void vvfmodf(float *, const float *, const float *, const int *);
static void arrays(void) {
  double a[] = {4, -1, 6, 2}, b[] = {1, 2, 3, 4}, c[6], r, k = 2; N_ at; vDSP_vsubD(b, 1, a, 1, c, 1, 4); CHECK(c[0] == 3 && c[1] == -3 && c[3] == -2); vDSP_vsmulD(a, 2, &k, c, 1, 2); CHECK(c[0] == 8 && c[1] == 12); vDSP_dotprD(a, 1, b, 1, &r, 4); CHECK(r == 28); vDSP_meanvD(a, 1, &r, 4); CHECK(r == 2.75); vDSP_minmgviD(a, 1, &r, &at, 4); CHECK(r == 1 && at == 1);
  double in[] = {0, 0, 1, 0, 0, 0}, how[] = {1, 0, 0, -.5, 0}, out[6] = {0}; vDSP_deq22D(in, 1, how, out, 1, 4); CHECK(out[2] == 1 && out[3] == .5 && out[5] == .125);
  float x[] = {1, 2, 3, 4}, y[] = {5, 6, 7, 8}, z[4], one = 1; vDSP_vmsa(x, 1, y, 1, &one, z, 1, 4); CHECK(z[0] == 6 && z[3] == 33); vDSP_vmmsb(x, 1, y, 1, x, 1, x, 1, z, 1, 4); CHECK(z[0] == 4 && z[3] == 16); N_ which[] = {4, 1}; vDSP_vgathr(x, which, 1, z, 1, 2); CHECK(z[0] == 4 && z[1] == 1); int n = 4; vvfmodf(z, y, x, &n); CHECK(z[1] == 0 && z[2] == 1);
}
static void solving(void) {
  enum { N = 40 }; static float a[N * N], b[N * N], work[N * 64]; int n = N, piv[N], info = 9, size = N * 64; for (int i = 0; i < N * N; i++) a[i] = b[i] = (float)noise(); for (int i = 0; i < N; i++) a[i * N + i] = b[i * N + i] += 8;
  sgetrf_(&n, &n, b, &n, piv, &info); CHECK(!info); sgetri_(&n, b, &n, piv, work, &size, &info); CHECK(!info); double worst = 0; for (int i = 0; i < N; i++) for (int j = 0; j < N; j++) { double x = 0; for (int q = 0; q < N; q++) x += a[q * N + i] * b[j * N + q]; worst = fmax(worst, fabs(x - (i == j))); } CHECK(worst < 1e-5);
  double g[9] = {2, 1, 0, 1, 3, 1, 0, 1, 4}, h[3] = {3, 5, 5}; int three = 3, one = 1; dgesv_(&three, &one, g, &three, piv, h, &three, &info); CHECK(!info && fabs(h[0] - 1) < 1e-14 && fabs(h[1] - 1) < 1e-14 && fabs(h[2] - 1) < 1e-14);
  double zero[9] = {0}; dgesv_(&three, &one, zero, &three, piv, h, &three, &info); CHECK(info == 1); // no solution
  for (int i = 0; i < N; i++) for (int j = 0; j < i; j++) a[i * N + j] = a[j * N + i]; memcpy(b, a, sizeof a); float w[N]; ssyev_("V", "U", &n, b, &n, w, work, &size, &info); CHECK(!info); worst = 0; for (int k = 0; k < N; k++) for (int i = 0; i < N; i++) { double x = 0; for (int q = 0; q < N; q++) x += a[q * N + i] * b[k * N + q]; worst = fmax(worst, fabs(x - w[k] * b[k * N + i])); } CHECK(worst < 1e-4 && w[0] <= w[1] && w[N - 2] <= w[N - 1]);
  enum { M = 30, K = 28 }; static double s[M * K], t[M * K], u[M * K], v[K * K], sig[K], room[40000]; static int iw[8 * K]; int m = M, k = K, many = 40000; for (int i = 0; i < M * K; i++) s[i] = t[i] = noise(); dgesdd_("S", &m, &k, t, &m, sig, u, &m, v, &k, room, &many, iw, &info); CHECK(!info); worst = 0; for (int i = 0; i < M; i++) for (int j = 0; j < K; j++) { double x = 0; for (int q = 0; q < K; q++) x += u[q * M + i] * sig[q] * v[j * K + q]; worst = fmax(worst, fabs(x - s[j * M + i])); } CHECK(worst < 1e-12 && sig[0] >= sig[K - 1] && sig[K - 1] >= 0);
  double line[8] = {1, 1, 1, 1, 0, 1, 2, 3}, points[4] = {1, 3, 5, 7}; int four = 4, two = 2; dgels_("N", &four, &two, &one, line, &four, points, &four, room, &many, &info); CHECK(!info && fabs(points[0] - 1) < 1e-13 && fabs(points[1] - 2) < 1e-13);
  double p[4] = {4, 2, 2, 5}; dpotrf_("L", &two, p, &two, &info); CHECK(!info && fabs(p[0] - 2) < 1e-15 && fabs(p[1] - 1) < 1e-15 && fabs(p[3] - 2) < 1e-15); double q[4] = {1, 2, 2, 1}; dpotrf_("L", &two, q, &two, &info); CHECK(info == 2);
  double turn[4] = {0, 1, -1, 0}, re[2], im[2], none; dgeev_("N", "N", &two, turn, &two, re, im, &none, &one, &none, &one, room, &many, &info); CHECK(!info && fabs(re[0]) < 1e-15 && fabs(fabs(im[0]) - 1) < 1e-15 && im[0] == -im[1]);
  Z hm[4] = {{2, 0}, {0, 1}, {0, -1}, {2, 0}}, zw[200]; double ev[2], rw[16]; int zn = 200; zheev_("V", "L", &two, hm, &two, ev, zw, &zn, rw, &info); CHECK(!info && fabs(ev[0] - 1) < 1e-14 && fabs(ev[1] - 3) < 1e-14);
}
int main(void) { products(); halves(); bands(); vectors(); arrays(); solving(); printf("matrices: %d checks, %d failures\n", checks, failures); return failures != 0; }
