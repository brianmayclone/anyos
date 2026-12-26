// Turns outlines into rows of coverage. Each row is sampled at 16 heights; along
// a row the share of a pixel that is covered is exact.
#include "cg.h"

typedef struct { double x, slope, y0, y1; int turn; } Edge;
typedef struct { double x; int turn; } Hit;
static int by_top(const void *a, const void *b) { double p = ((const Edge *)a)->y0, q = ((const Edge *)b)->y0; return p < q ? -1 : p > q; }

// Most shapes are upright rectangles: windows, controls, pictures. Their rows are the
// same except for the first and the last one. The result is that of the general way.
static bool upright(const Lines *l, CGPoint *a, CGPoint *b) {
  if (l->parts != 1) return false; const CGPoint *p = l->p + l->starts[0]; size_t n = l->starts[1] - l->starts[0]; if (n == 5 && CGPointEqualToPoint(p[0], p[4])) n = 4; if (n != 4) return false; *a = p[0]; *b = p[2];
  return (p[1].x == a->x && p[1].y == b->y && p[3].x == b->x && p[3].y == a->y) || (p[1].x == b->x && p[1].y == a->y && p[3].x == a->x && p[3].y == b->y);
}
static void rectangle(CGPoint p, CGPoint q, bool smooth, Box clip, RowFunction row, void *info) {
  double top = fmin(p.y, q.y), bottom = fmax(p.y, q.y), a = fmax(fmin(p.x, q.x) - clip.x0, 0), b = fmin(fmax(p.x, q.x) - clip.x0, clip.x1 - clip.x0); if (!(bottom > clip.y0 && top < clip.y1 && b > a)) return;
  if (!smooth) { a = ceil(a - 0.5); b = ceil(b - 0.5); if (b <= a) return; } int A = (int)lrint(a * 256), B = (int)lrint(b * 256), low = A >> 8, high = MIN2((B + 255) >> 8, clip.x1 - clip.x0); if (low >= high) return;
  int from = top <= clip.y0 ? clip.y0 : (int)floor(top), to = bottom >= clip.y1 ? clip.y1 : (int)ceil(bottom), subs = smooth ? 16 : 1, last = -1; bool whole = !(A & 255) && !(B & 255); uint8_t *cover = malloc((size_t)(high - low));
  for (int y = from; y < to; y++) {
    int k = 0; if (top <= y && bottom >= y + 1) k = subs; else for (int s = 0; s < subs; s++) { double at = y + (s + 0.5) / subs; k += top <= at && bottom > at; } if (!k) continue; if (k == subs && whole) { row(info, y, clip.x0 + low, clip.x0 + high, NULL); continue; }
    if (k != last) for (int x = low; x < high; x++) cover[x - low] = (uint8_t)(((unsigned)(MIN2(B, (x + 1) * 256) - MAX2(A, x * 256)) * (unsigned)k * 255 + 128 * (unsigned)subs) / (256 * (unsigned)subs)); last = k; row(info, y, clip.x0 + low, clip.x0 + high, cover);
  }
  free(cover);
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
void raster(const Lines *l, bool eo, bool smooth, Box clip, RowFunction row, void *info) {
  if (box_empty(clip) || !l->n) return; CGPoint from_corner, to_corner; if (upright(l, &from_corner, &to_corner)) { rectangle(from_corner, to_corner, smooth, clip, row, info); return; } Edge *edges = malloc((l->n + 1) * sizeof(Edge)); size_t count = 0; double top = INFINITY, bottom = -INFINITY, left = INFINITY, right = -INFINITY;
  for (size_t i = 0; i < l->parts; i++) {
    size_t a = l->starts[i], n = l->starts[i + 1] - a;
    for (size_t j = 0; j < n; j++) {
      CGPoint p = l->p[a + j], q = l->p[a + (j + 1) % n]; if (p.y == q.y) continue; int turn = 1; if (p.y > q.y) { CGPoint t = p; p = q; q = t; turn = -1; }
      if (q.y <= clip.y0 || p.y >= clip.y1) continue; double slope = (q.x - p.x) / (q.y - p.y); edges[count++] = (Edge){p.x - p.y * slope, slope, p.y, q.y, turn}; top = fmin(top, p.y); bottom = fmax(bottom, q.y); left = fmin(left, fmin(p.x, q.x)); right = fmax(right, fmax(p.x, q.x));
    }
  }
  if (!count) { free(edges); return; }
  bool wide = right - left >= 64;  // for narrow rows the marks cost more than they save
  qsort(edges, count, sizeof(Edge), by_top); int w = clip.x1 - clip.x0, subs = smooth ? 16 : 1, bits = smooth ? 12 : 8; size_t next = 0, active = 0; uint32_t *live = malloc(count * sizeof *live); Hit *hits = malloc(count * sizeof *hits);
  int *part = calloc((size_t)w + 2, sizeof(int)), *step = calloc((size_t)w + 2, sizeof(int)); uint8_t *cover = malloc((size_t)w + 1); uint64_t *marks = calloc((size_t)w / 64 + 1, sizeof *marks);
  int from = top <= clip.y0 ? clip.y0 : (int)floor(top), to = bottom >= clip.y1 ? clip.y1 : (int)ceil(bottom);
  for (int y = from; y < to; y++) {
    int low = w, high = 0;
    for (int s = 0; s < subs; s++) {
      double at = y + (s + 0.5) / subs; while (next < count && edges[next].y0 <= at) live[active++] = (uint32_t)next++;
      size_t n = 0, keep = 0; for (size_t i = 0; i < active; i++) { Edge *e = &edges[live[i]]; if (e->y1 <= at) continue; live[keep++] = live[i]; Hit h = {e->x + e->slope * at - clip.x0, e->turn}; size_t k = n++; while (k && hits[k - 1].x > h.x) { hits[k] = hits[k - 1]; k--; } hits[k] = h; } active = keep;
      int turns = 0; for (size_t i = 0; i + 1 < n; i++) {
        turns += hits[i].turn; if (!(eo ? turns & 1 : turns)) continue; double a = fmax(hits[i].x, 0), b = fmin(hits[i + 1].x, w); if (!(b > a)) continue;
        if (!smooth) { a = ceil(a - 0.5); b = ceil(b - 0.5); if (b <= a) continue; }
        int A = (int)lrint(a * 256), B = (int)lrint(b * 256), i0 = A >> 8, i1 = B >> 8; low = MIN2(low, i0); high = MAX2(high, (B + 255) >> 8);
        if (wide) { mark(marks, i0); mark(marks, i1); if (i0 < i1) mark(marks, i0 + 1); } if (i0 == i1) part[i0] += B - A; else { part[i0] += 256 - (A & 255); step[i0 + 1] += 256; step[i1] -= 256; part[i1] += B & 255; }
      }
    }
    if (low >= high) continue; high = MIN2(high, w); int sum = 0; const bool marked_row = wide; wide = high - low >= 64;
    if (!marked_row) {
      for (int x = low; x < high; x++) { sum += step[x]; cover[x] = share(sum + part[x], bits); }
      memset(part + low, 0, (size_t)(high - low + 1) * sizeof(int)); memset(step + low, 0, (size_t)(high - low + 2) * sizeof(int)); row(info, y, clip.x0 + low, clip.x0 + high, cover + low); continue;
    }
    for (int x = low; x < high;) {
      int next = marked(marks, x, high);
      if (next > x) { uint8_t same = share(sum, bits); if (next - x < 16) while (x < next) cover[x++] = same; else { memset(cover + x, same, (size_t)(next - x)); x = next; } continue; }
      sum += step[x]; cover[x] = share(sum + part[x], bits); part[x] = step[x] = 0; x++;
    }
    part[high] = step[high] = 0; for (int i = low >> 6; i <= high >> 6; i++) marks[i] = 0;
    row(info, y, clip.x0 + low, clip.x0 + high, cover + low);
  }
  free(edges); free(live); free(hits); free(part); free(step); free(cover); free(marks);
}
