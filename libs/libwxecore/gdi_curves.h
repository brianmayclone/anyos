// SPDX-License-Identifier: MIT
// Geometry of polygons and curves in device pixels, shared by PE32 and PE32+.
// The includer provides band_alloc and band_free, as for region_bands.h.
#pragma once
enum { CIRCLE = 128 };
static void *band_alloc(size_t bytes);
static void band_free(void *p);
static int nearest(double v) { return (int)(v < 0 ? v - .5 : v + .5); }

// Each scan line samples the pixel centre. Alternate mode toggles, winding
// mode sums the edge directions. False if there is no memory.
static int scan_polygons(const Point *points, const int *counts, int n, int winding, Rect clip, const Rect *cut,
                         void (*span)(void *to, int left, int right, int y), void *to) {
  int total = 0, top = INT32_MAX, bottom = INT32_MIN;
  for (int i = 0; i < n; ++i) total += counts[i];
  for (int i = 0; i < total; ++i) {
    top = min_i(top, points[i].y);
    bottom = max_i(bottom, points[i].y);
  }
  struct Cross { int x, turn; } *cross = band_alloc((size_t)max_i(total, 1) * sizeof(*cross));
  if (!cross) return 0;
  top = max_i(top, clip.top);
  bottom = min_i(bottom, clip.bottom);
  for (int y = top; y < bottom; ++y) {
    int hits = 0;
    const Point *p = points;
    for (int k = 0; k < n; p += counts[k++])
      for (int i = 0; i < counts[k]; ++i) {
        Point a = p[i], b = p[(i + 1) % counts[k]];
        int turn = a.y < b.y ? 1 : -1;
        if (turn < 0) { Point t = a; a = b; b = t; }
        if (y < a.y || y >= b.y) continue;
        // Round to the first pixel centre right of the edge.
        int x = a.x + nearest((2.0 * y + 1 - 2.0 * a.y) * ((double)b.x - a.x) / (2.0 * b.y - 2.0 * a.y));
        int at = hits++;
        for (; at && cross[at - 1].x > x; --at) cross[at] = cross[at - 1];
        cross[at].x = x;
        cross[at].turn = turn;
      }
    int inside = 0;
    for (int i = 0; i + 1 < hits; ++i) {
      inside = winding ? inside + cross[i].turn : !inside;
      if (!inside) continue;
      // Split only the filled span. The cut is not a polygon edge and
      // must not change winding or produce a new outline.
      int l = cross[i].x, r = cross[i + 1].x;
      if (!cut || y < cut->top || y >= cut->bottom || r <= cut->left || l >= cut->right) {
        span(to, l, r, y);
      } else {
        if (l < cut->left) span(to, l, cut->left, y);
        if (r > cut->right) span(to, cut->right, r, y);
      }
    }
  }
  band_free(cross);
  return 1;
}
// Counterclockwise on screen, starting at the right end of the axis.
static void circle(double (*unit)[2]) {
  const double c = 0.99879545620517239, s = 0.049067674327418015; // 2*pi/128
  double x = 1, y = 0;
  for (int i = 0; i < CIRCLE; ++i) {
    unit[i][0] = x;
    unit[i][1] = -y;
    double t = x * c - y * s;
    y = x * s + y * c;
    x = t;
  }
}
// An ellipse is a rounded rectangle whose corners meet.
static int rounded_points(Rect r, int w, int h, Point *out) {
  double unit[CIRCLE][2], rx = min_i(w < 0 ? -w : w, r.right - r.left) / 2.0;
  double ry = min_i(h < 0 ? -h : h, r.bottom - r.top) / 2.0;
  int n = 0;
  circle(unit);
  for (int i = 0; i < CIRCLE + 4; ++i) {
    // Each quadrant repeats its end point, which draws the straight sides.
    int quadrant = i / (CIRCLE / 4 + 1);
    double *u = unit[(i - quadrant) % CIRCLE];
    double cx = quadrant == 0 || quadrant == 3 ? r.right - rx : r.left + rx;
    double cy = quadrant < 2 ? r.top + ry : r.bottom - ry;
    Point p = {nearest(cx + u[0] * rx), nearest(cy + u[1] * ry)};
    if (!n || p.x != out[n - 1].x || p.y != out[n - 1].y) out[n++] = p;
  }
  return n;
}
// Both radial points select the closest step of the circle, and the arc runs
// counterclockwise. A pie ends in the centre.
static int arc_points(Rect box, Point from, Point to, int pie, Point *p) {
  double unit[CIRCLE][2];
  double rx = (box.right - box.left) / 2.0, ry = (box.bottom - box.top) / 2.0;
  double cx = box.left + rx, cy = box.top + ry, best[2] = {-1e30, -1e30};
  int at[2] = {0, 0}, n = 0;
  circle(unit);
  for (int i = 0; i < CIRCLE; ++i)
    for (int k = 0; k < 2; ++k) {
      Point q = k ? to : from;
      double dot = (q.x - cx) / rx * unit[i][0] + (q.y - cy) / ry * unit[i][1];
      if (dot > best[k]) best[k] = dot, at[k] = i;
    }
  int steps = (at[1] - at[0] + CIRCLE) % CIRCLE;
  if (!steps) steps = CIRCLE;
  for (int i = 0; i <= steps; ++i) {
    double *u = unit[(at[0] + i) % CIRCLE];
    p[n++] = (Point){nearest(cx + u[0] * rx), nearest(cy + u[1] * ry)};
  }
  if (pie) p[n++] = (Point){nearest(cx), nearest(cy)};
  return n;
}
