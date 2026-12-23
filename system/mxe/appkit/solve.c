// Required equations are inserted into each other first. What remains has few
// free variables. For them the sum of all errors is reduced along the edges of
// a polyhedron, as in the simplex method: `m` rows hold the errors as a sum of
// `n` values that are zero at the present corner. Errors of a higher priority
// always count more than all lower ones, so slopes are compared level by level.
#include "solve.h"
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { LEVELS = 16 };
#define SMALL 1e-9
typedef struct { double value; int free, level; bool equal; } Row; // `free` is a variable without a cost, or -1

static int falling(const void *a, const void *b) { float x = *(const float *)a, y = *(const float *)b; return x < y ? 1 : x > y ? -1 : 0; }
// Whether a slope leads down: the first level that is not even decides.
static bool down(const double *d, int levels) { for (int l = 0; l < levels; l++) if (fabs(d[l]) > 1e-7) return d[l] < 0; return false; }
static bool steeper(const double *a, const double *b, int levels) { for (int l = 0; l < levels; l++) if (fabs(a[l] - b[l]) > 1e-7) return a[l] < b[l]; return false; }
// What it costs when the error of a row begins to change by `c`.
static double slope(const Row *r, double c) { if (r->free >= 0) return 0; if (r->value > SMALL) return r->equal ? c : 0; if (r->value < -SMALL) return -c; return r->equal ? fabs(c) : c < 0 ? -c : 0; }

int rules_solve(int n, double *x, const Rule *rules, int count) {
  if (n < 1) return 0;
  int wrong = 0; size_t wide = (size_t)n + 1; double *e = calloc((size_t)n * wide, sizeof *e), *line = malloc(wide * sizeof *line); bool *gone = calloc((size_t)n, sizeof *gone); int *at = malloc((size_t)n * sizeof *at);
  if (!e || !line || !gone || !at) { free(e); free(line); free(gone); free(at); return 0; }
#define E(i, j) e[(size_t)(i) * wide + (size_t)(j)]
  for (int i = 0; i < n; i++) E(i, i) = 1;
  // ---- Insert the required equations. Column n is the constant.
#define INSERTED(r) do { memset(line, 0, wide * sizeof *line); line[n] = (r)->constant; for (int t = 0; t < (r)->terms; t++) { const double *v = &E((r)->term[t].variable, 0); for (int j = 0; j <= n; j++) line[j] += (r)->term[t].factor * v[j]; } } while (0)
  for (int k = 0; k < count; k++) {
    const Rule *r = &rules[k]; if (r->relation || r->priority < REQUIRED) continue; INSERTED(r); int p = -1; for (int j = 0; j < n; j++) if (fabs(line[j]) > 1e-7 && (p < 0 || fabs(line[j]) > fabs(line[p]) + 1e-7)) p = j;
    if (p < 0) { if (fabs(line[n]) > .5) wrong++; continue; }
    double q = line[p]; gone[p] = true; for (int i = 0; i < n; i++) { double f = E(i, p) / q; if (f == 0) continue; double *v = &E(i, 0); for (int j = 0; j <= n; j++) v[j] -= f * line[j]; v[p] = 0; }
  }
  int w = 0; for (int j = 0; j < n; j++) if (!gone[j]) at[w++] = j;
  // ---- One row for each other rule, one for the present value of each variable.
  float seen[LEVELS]; int levels = 0; for (int k = 0; k < count; k++) { float p = rules[k].priority; if (!rules[k].relation && p >= REQUIRED) continue; int l = 0; while (l < levels && seen[l] != p) l++; if (l == levels && levels < LEVELS - 1) seen[levels++] = p; } qsort(seen, (size_t)levels, sizeof *seen, falling);
  int most = count + n, m = 0; Row *row = malloc((size_t)most * sizeof *row), *side = malloc((size_t)(w + 1) * sizeof *side); double *t = malloc((size_t)most * (size_t)(w + 1) * sizeof *t);
  if (w && row && side && t) {
#define T(i, j) t[(size_t)(i) * (size_t)w + (size_t)(j)]
    uint64_t noise = 1;
    for (int k = 0; k < most; k++) {
      Row r = {.free = -1, .level = levels, .equal = true}; double sign = 1;
      if (k < count) { const Rule *u = &rules[k]; if (!u->relation && u->priority >= REQUIRED) continue; INSERTED(u); r.level = 0; while (r.level < levels - 1 && seen[r.level] > u->priority) r.level++; r.equal = !u->relation; if (u->relation < 0) sign = -1; }
      else { memcpy(line, &E(k - count, 0), wide * sizeof *line); line[n] -= x[k - count]; }
      bool any = false; double v = line[n]; for (int j = 0; j < w; j++) { T(m, j) = sign * line[at[j]]; if (fabs(T(m, j)) > SMALL) any = true; v += line[at[j]] * x[at[j]]; } if (!any) continue;
      // No two errors vanish at the same place, so that no corner is ambiguous.
      noise = noise * 6364136223846793005u + 1442695040888963407u; r.value = sign * v + 1e-5 * (1 + (double)(noise >> 32) / 4294967296.); row[m++] = r;
    }
    levels++; for (int j = 0; j < w; j++) side[j] = (Row){.free = j}; // the change of a free variable
    for (int turn = 0; turn < 40 * (w + 10); turn++) {
      int col = -1; double way = 0, best[LEVELS] = {0};
      for (int j = 0; j < w; j++) for (int d = -1; d <= 1; d += 2) { double c[LEVELS] = {0}; if (side[j].free < 0) c[side[j].level] = slope(&side[j], d); for (int i = 0; i < m; i++) { double k = T(i, j) * d; if (fabs(k) > SMALL) c[row[i].level] += slope(&row[i], k); } if (down(c, levels) && (col < 0 || steeper(c, best, levels))) { col = j; way = d; memcpy(best, c, sizeof c); } }
      if (col < 0) break;
      // Go on until it does not lead down any more. Each error that passes zero on the way makes it less steep.
      int stop = -1; double gone_to = 0; for (;;) { int next = -1; double near = INFINITY; for (int i = 0; i < m; i++) { double k = T(i, col) * way; if (row[i].free >= 0 || fabs(k) <= SMALL || fabs(row[i].value) <= SMALL) continue; double to = -row[i].value / k; if (to > gone_to && to < near) { near = to; next = i; } } if (next < 0) break; stop = next; gone_to = near; best[row[next].level] += fabs(T(next, col)) * (row[next].equal ? 2 : 1); if (!down(best, levels)) break; }
      if (stop < 0) break;
      // The row and the column change places.
      double p = T(stop, col); for (int i = 0; i < m; i++) if (i != stop) row[i].value += T(i, col) * way * gone_to; Row in = side[col]; in.value = way * gone_to; side[col] = row[stop]; side[col].value = 0; row[stop] = in;
      { for (int j = 0; j < w; j++) T(stop, j) = j == col ? 1 / p : T(stop, j) / -p; }
      for (int i = 0; i < m; i++) { double f = T(i, col); if (i == stop || f == 0) continue; for (int j = 0; j < w; j++) if (j != col) T(i, j) += f * T(stop, j); T(i, col) = f / p; }
    }
    for (int i = 0; i < m; i++) if (row[i].free >= 0) x[at[row[i].free]] += row[i].value;
  }
  // ---- Everything else follows from the free variables.
  double *y = malloc((size_t)n * sizeof *y); if (y) { for (int i = 0; i < n; i++) { y[i] = E(i, n); for (int j = 0; j < w; j++) y[i] += E(i, at[j]) * x[at[j]]; } memcpy(x, y, (size_t)n * sizeof *y); }
  free(y); free(t); free(side); free(row); free(at); free(gone); free(line); free(e); return wrong;
}
