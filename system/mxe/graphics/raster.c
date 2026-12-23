// Turns outlines into rows of coverage. Each row is sampled at 16 heights; along
// a row the share of a pixel that is covered is exact.
#include "cg.h"

typedef struct { double x, slope, y0, y1; int turn; } Edge;
typedef struct { double x; int turn; } Hit;
static int by_top(const void *a, const void *b) { double p = ((const Edge *)a)->y0, q = ((const Edge *)b)->y0; return p < q ? -1 : p > q; }

void raster(const Lines *l, bool eo, bool smooth, Box clip, RowFunction row, void *info) {
  if (box_empty(clip) || !l->n) return; Edge *edges = malloc((l->n + 1) * sizeof(Edge)); size_t count = 0; double top = INFINITY, bottom = -INFINITY;
  for (size_t i = 0; i < l->parts; i++) {
    size_t a = l->starts[i], n = l->starts[i + 1] - a;
    for (size_t j = 0; j < n; j++) {
      CGPoint p = l->p[a + j], q = l->p[a + (j + 1) % n]; if (p.y == q.y) continue; int turn = 1; if (p.y > q.y) { CGPoint t = p; p = q; q = t; turn = -1; }
      if (q.y <= clip.y0 || p.y >= clip.y1) continue; double slope = (q.x - p.x) / (q.y - p.y); edges[count++] = (Edge){p.x - p.y * slope, slope, p.y, q.y, turn}; top = fmin(top, p.y); bottom = fmax(bottom, q.y);
    }
  }
  if (!count) { free(edges); return; }
  qsort(edges, count, sizeof(Edge), by_top); int w = clip.x1 - clip.x0, subs = smooth ? 16 : 1, full = 256 * subs; size_t next = 0, active = 0; uint32_t *live = malloc(count * sizeof *live); Hit *hits = malloc(count * sizeof *hits);
  int *part = calloc((size_t)w + 2, sizeof(int)), *step = calloc((size_t)w + 2, sizeof(int)); uint8_t *cover = malloc((size_t)w + 1);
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
        if (i0 == i1) part[i0] += B - A; else { part[i0] += 256 - (A & 255); step[i0 + 1] += 256; step[i1] -= 256; part[i1] += B & 255; }
      }
    }
    if (low >= high) continue; high = MIN2(high, w); int sum = 0; for (int x = low; x < high; x++) { sum += step[x]; int v = sum + part[x]; cover[x] = (uint8_t)MIN2(255, (v * 255 + full / 2) / full); }
    memset(part + low, 0, (size_t)(high - low + 1) * sizeof(int)); memset(step + low, 0, (size_t)(high - low + 2) * sizeof(int)); row(info, y, clip.x0 + low, clip.x0 + high, cover + low);
  }
  free(edges); free(live); free(hits); free(part); free(step); free(cover);
}
