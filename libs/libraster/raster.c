// Each row is sampled at 16 heights. Along a row the share of a pixel that is
// covered is exact.
#include "raster.h"
#include <float.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#define MAX2(a, b) ((a) > (b) ? (a) : (b))

typedef struct { double x, slope, y0, y1; int turn; } Edge;
typedef struct { double x; int turn; } Hit;
struct Raster {
  RasterBox clip; bool even_odd, smooth, upright, wide; int y, to, w;
  double left, right, top, bottom; // of an upright rectangle
  Edge *edges; size_t count, next, active; uint32_t *live; Hit *hits;
  int *part, *step; uint64_t *marks;
};
static int by_top(const void *a, const void *b) { double p = ((const Edge *)a)->y0, q = ((const Edge *)b)->y0; return p < q ? -1 : p > q; }
static bool empty(RasterBox b) { return b.x0 >= b.x1 || b.y0 >= b.y1; }

// Most shapes are upright rectangles: windows, controls, pictures. Their rows are the
// same except for the first and the last one. The result is that of the general way.
static bool upright(const RasterShape *s, RasterPoint *a, RasterPoint *b) {
  if (s->parts != 1) return false;
  const RasterPoint *p = s->points + s->starts[0]; size_t n = s->starts[1] - s->starts[0];
  if (n == 5 && p[0].x == p[4].x && p[0].y == p[4].y) n = 4;
  if (n != 4) return false;
  *a = p[0]; *b = p[2];
  return (p[1].x == a->x && p[1].y == b->y && p[3].x == b->x && p[3].y == a->y) || (p[1].x == b->x && p[1].y == a->y && p[3].x == a->x && p[3].y == b->y);
}
// The rows of a rectangle. Returns whether there are any.
static bool rectangle(Raster *r, RasterPoint p, RasterPoint q) {
  RasterBox clip = r->clip; double top = fmin(p.y, q.y), bottom = fmax(p.y, q.y), a = fmax(fmin(p.x, q.x) - clip.x0, 0), b = fmin(fmax(p.x, q.x) - clip.x0, r->w);
  if (!(bottom > clip.y0 && top < clip.y1 && b > a)) return false;
  if (!r->smooth) { a = ceil(a - 0.5); b = ceil(b - 0.5); if (b <= a) return false; }
  r->upright = true; r->left = a; r->right = b; r->top = top; r->bottom = bottom;
  r->y = top <= clip.y0 ? clip.y0 : (int)floor(top); r->to = bottom >= clip.y1 ? clip.y1 : (int)ceil(bottom);
  return true;
}
// Only where an outline crosses a row does its coverage change. Those places are
// marked, and what lies between them is filled at once.
static inline void mark(uint64_t *m, int x) { m[x >> 6] |= 1ull << (x & 63); }
static inline int marked(const uint64_t *m, int x, int end) {
  uint64_t here = m[x >> 6] >> (x & 63); if (here) return MIN2(x + __builtin_ctzll(here), end);
  for (int i = (x >> 6) + 1; i << 6 < end; i++) if (m[i]) return MIN2((i << 6) + __builtin_ctzll(m[i]), end);
  return end;
}
static inline uint8_t share(int v, int bits) { return (uint8_t)MIN2(255, (v * 255 + (1 << bits >> 1)) >> bits); }

static bool outlines(Raster *r, const RasterShape *s) {
  RasterBox clip = r->clip; double top = DBL_MAX, bottom = -DBL_MAX, left = DBL_MAX, right = -DBL_MAX; size_t w = (size_t)r->w, points = 0;
  for (size_t i = 0; i < s->parts; i++) points += s->starts[i + 1] - s->starts[i];
  if (!points || !(r->edges = malloc(points * sizeof(Edge)))) return false;
  for (size_t i = 0; i < s->parts; i++) {
    const RasterPoint *o = s->points + s->starts[i]; size_t n = s->starts[i + 1] - s->starts[i];
    for (size_t j = 0; j < n; j++) {
      RasterPoint p = o[j], q = o[j + 1 < n ? j + 1 : 0]; if (p.y == q.y) continue;
      int turn = 1; if (p.y > q.y) { RasterPoint t = p; p = q; q = t; turn = -1; }
      if (q.y <= clip.y0 || p.y >= clip.y1) continue;
      double slope = (q.x - p.x) / (q.y - p.y); r->edges[r->count++] = (Edge){p.x - p.y * slope, slope, p.y, q.y, turn};
      top = fmin(top, p.y); bottom = fmax(bottom, q.y); left = fmin(left, fmin(p.x, q.x)); right = fmax(right, fmax(p.x, q.x));
    }
  }
  if (!r->count) return false;
  r->live = malloc(r->count * sizeof *r->live); r->hits = malloc(r->count * sizeof *r->hits);
  r->part = calloc(w + 2, sizeof(int)); r->step = calloc(w + 2, sizeof(int)); r->marks = calloc(w / 64 + 1, sizeof *r->marks);
  if (!r->live || !r->hits || !r->part || !r->step || !r->marks) return false;
  qsort(r->edges, r->count, sizeof(Edge), by_top);
  r->wide = right - left >= 64; // for narrow rows the marks cost more than they save
  r->y = top <= clip.y0 ? clip.y0 : (int)floor(top); r->to = bottom >= clip.y1 ? clip.y1 : (int)ceil(bottom);
  return true;
}

Raster *RASTER_NAME(begin)(const RasterShape *s) {
  RasterPoint p, q; Raster *r;
  if (empty(s->clip) || !s->parts || !(r = calloc(1, sizeof *r))) return NULL;
  r->clip = s->clip; r->w = s->clip.x1 - s->clip.x0; r->even_odd = s->even_odd; r->smooth = s->smooth;
  if (upright(s, &p, &q) ? rectangle(r, p, q) : outlines(r, s)) return r;
  RASTER_NAME(end)(r); return NULL;
}
void RASTER_NAME(end)(Raster *r) {
  if (r) { free(r->edges); free(r->live); free(r->hits); free(r->part); free(r->step); free(r->marks); free(r); }
}
static size_t filled(int n) { return ((size_t)n + 7) & ~(size_t)7; }
size_t RASTER_NAME(room)(const Raster *r) { return sizeof(RasterRow) + filled(r->w); }

// Coverage of the next row, from `low` to `high`. False if there is none.
static bool rectangle_row(Raster *r, int y, uint8_t *cover, int *low, int *high, bool *whole) {
  int A = (int)lrint(r->left * 256), B = (int)lrint(r->right * 256), subs = r->smooth ? 16 : 1, k = 0; *low = A >> 8; *high = MIN2((B + 255) >> 8, r->w);
  if (*low >= *high) return false;
  if (r->top <= y && r->bottom >= y + 1) k = subs; else for (int s = 0; s < subs; s++) { double at = y + (s + 0.5) / subs; k += r->top <= at && r->bottom > at; }
  if (!k) return false;
  if (k == subs && !(A & 255) && !(B & 255)) return *whole = true;
#define COVER(n) (uint8_t)(((unsigned)(n) * (unsigned)k * 255 + 128 * (unsigned)subs) / (256 * (unsigned)subs))
  for (int x = *low; x < *high; x++) {
    if (x > *low && x < B >> 8) { memset(cover + (x - *low), COVER(256), (size_t)((B >> 8) - x)); x = (B >> 8) - 1; continue; }
    cover[x - *low] = COVER(MIN2(B, (x + 1) * 256) - MAX2(A, x * 256));
  }
  return true;
}
static bool outlines_row(Raster *r, int y, uint8_t *out, int *from, int *to) {
  const int w = r->w, subs = r->smooth ? 16 : 1, bits = r->smooth ? 12 : 8; int low = w, high = 0; const bool wide = r->wide;
  int *part = r->part, *step = r->step; uint64_t *marks = r->marks; Edge *edges = r->edges; Hit *hits = r->hits; uint32_t *live = r->live;
  for (int s = 0; s < subs; s++) {
    double at = y + (s + 0.5) / subs; while (r->next < r->count && edges[r->next].y0 <= at) live[r->active++] = (uint32_t)r->next++;
    size_t n = 0, keep = 0;
    for (size_t i = 0; i < r->active; i++) {
      const Edge *e = &edges[live[i]]; if (e->y1 <= at) continue;
      live[keep++] = live[i]; Hit h = {e->x + e->slope * at - r->clip.x0, e->turn}; size_t k = n++;
      while (k && hits[k - 1].x > h.x) { hits[k] = hits[k - 1]; k--; }
      hits[k] = h;
    }
    r->active = keep; int turns = 0;
    for (size_t i = 0; i + 1 < n; i++) {
      turns += hits[i].turn; if (!(r->even_odd ? turns & 1 : turns)) continue;
      double a = fmax(hits[i].x, 0), b = fmin(hits[i + 1].x, w); if (!(b > a)) continue;
      if (!r->smooth) { a = ceil(a - 0.5); b = ceil(b - 0.5); if (b <= a) continue; }
      int A = (int)lrint(a * 256), B = (int)lrint(b * 256), i0 = A >> 8, i1 = B >> 8; low = MIN2(low, i0); high = MAX2(high, (B + 255) >> 8);
      if (wide) { mark(marks, i0); mark(marks, i1); if (i0 < i1) mark(marks, i0 + 1); }
      if (i0 == i1) part[i0] += B - A; else { part[i0] += 256 - (A & 255); step[i0 + 1] += 256; step[i1] -= 256; part[i1] += B & 255; }
    }
  }
  if (low >= high) return false;
  high = MIN2(high, w); int sum = 0; r->wide = high - low >= 64; uint8_t *cover = out - low; *from = low; *to = high;
  if (!wide) {
    for (int x = low; x < high; x++) { sum += step[x]; cover[x] = share(sum + part[x], bits); }
    memset(part + low, 0, (size_t)(high - low + 1) * sizeof(int)); memset(step + low, 0, (size_t)(high - low + 2) * sizeof(int));
    return true;
  }
  for (int x = low; x < high;) {
    int next = marked(marks, x, high);
    if (next > x) { uint8_t same = share(sum, bits); if (next - x < 16) while (x < next) cover[x++] = same; else { memset(cover + x, same, (size_t)(next - x)); x = next; } continue; }
    sum += step[x]; cover[x] = share(sum + part[x], bits); part[x] = step[x] = 0; x++;
  }
  part[high] = step[high] = 0; for (int i = low >> 6; i <= high >> 6; i++) marks[i] = 0;
  return true;
}
size_t RASTER_NAME(rows)(Raster *r, void *out, size_t room) {
  size_t used = 0, most = RASTER_NAME(room)(r);
  while (r->y < r->to && room - used >= most) {
    RasterRow *row = (RasterRow *)((char *)out + used); int y = r->y++, low, high; bool whole = false; uint8_t *cover = (uint8_t *)(row + 1);
    if (!(r->upright ? rectangle_row(r, y, cover, &low, &high, &whole) : outlines_row(r, y, cover, &low, &high))) continue;
    *row = (RasterRow){y, r->clip.x0 + low, r->clip.x0 + high, whole}; used += sizeof *row + (whole ? 0 : filled(high - low));
  }
  return used;
}
