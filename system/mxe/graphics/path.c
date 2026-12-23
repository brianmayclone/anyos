// Paths, and turning them into lines and outlines of strokes.
#include "cg.h"

static void path_free(CFTypeRef cf) { CGMutablePathRef p = (CGMutablePathRef)cf; free(p->ops); free(p->points); }
static Boolean path_equal(CFTypeRef a, CFTypeRef b) { CGPathRef p = a, q = b; return p->used == q->used && p->count == q->count && !memcmp(p->ops, q->ops, p->used) && !memcmp(p->points, q->points, p->count * sizeof(CGPoint)); }
static CFHashCode path_hash(CFTypeRef cf) { CGPathRef p = cf; return p->used * 31 + p->count; }
CG_CLASS(CGPath, path_free, path_equal, path_hash)
CGPathRef CGPathRetain(CGPathRef p) { if (p) CFRetain(p); return p; }
void CGPathRelease(CGPathRef p) { if (p) CFRelease(p); }
bool CGPathEqualToPath(CGPathRef a, CGPathRef b) { return a == b || (a && b && path_equal(a, b)); }
CGMutablePathRef CGPathCreateMutable(void) { return CG_NEW(CGPath); }

static const uint8_t uses[] = {1, 1, 2, 3, 0};
static void add(CGMutablePathRef p, const CGAffineTransform *m, uint8_t op, const CGPoint *q) {
  if (!p) return; size_t n = uses[op];
  if (p->used == p->room) p->ops = realloc(p->ops, p->room = p->room * 2 + 8);
  if (p->count + n > p->space) p->points = realloc(p->points, (p->space = p->space * 2 + 12) * sizeof(CGPoint));
  p->ops[p->used++] = op; for (size_t i = 0; i < n; i++) p->points[p->count++] = m ? CGPointApplyAffineTransform(q[i], *m) : q[i];
  if (op == kCGPathElementMoveToPoint) p->start = p->points[p->count - 1];
}
bool CGPathIsEmpty(CGPathRef p) { return !p || !p->used; }
CGPoint CGPathGetCurrentPoint(CGPathRef p) { return !p || !p->used ? CGPointZero : p->ops[p->used - 1] == kCGPathElementCloseSubpath ? p->start : p->points[p->count - 1]; }
// After a closed part a new one begins at the same point.
static bool ready(CGMutablePathRef p) { if (CGPathIsEmpty(p)) return false; if (p->ops[p->used - 1] == kCGPathElementCloseSubpath) { CGPoint s = p->start; add(p, NULL, kCGPathElementMoveToPoint, &s); } return true; }
void CGPathMoveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) { CGPoint q = {x, y}; if (p && p->used && p->ops[p->used - 1] == kCGPathElementMoveToPoint) { p->used--; p->count--; } add(p, m, kCGPathElementMoveToPoint, &q); }
void CGPathAddLineToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) { CGPoint q = {x, y}; if (ready(p)) add(p, m, kCGPathElementAddLineToPoint, &q); }
void CGPathAddQuadCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y) { CGPoint q[] = {{cx, cy}, {x, y}}; if (ready(p)) add(p, m, kCGPathElementAddQuadCurveToPoint, q); }
void CGPathAddCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat x, CGFloat y) { CGPoint q[] = {{ax, ay}, {bx, by}, {x, y}}; if (ready(p)) add(p, m, kCGPathElementAddCurveToPoint, q); }
void CGPathCloseSubpath(CGMutablePathRef p) { if (!CGPathIsEmpty(p) && p->ops[p->used - 1] != kCGPathElementCloseSubpath) add(p, NULL, kCGPathElementCloseSubpath, NULL); }
void CGPathAddRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r) {
  if (CGRectIsNull(r)) return; CGFloat x = r.origin.x, y = r.origin.y, X = x + r.size.width, Y = y + r.size.height;
  CGPathMoveToPoint(p, m, x, y); CGPathAddLineToPoint(p, m, X, y); CGPathAddLineToPoint(p, m, X, Y); CGPathAddLineToPoint(p, m, x, Y); CGPathCloseSubpath(p);
}
void CGPathAddRects(CGMutablePathRef p, const CGAffineTransform *m, const CGRect *r, size_t n) { for (size_t i = 0; i < n; i++) CGPathAddRect(p, m, r[i]); }
void CGPathAddLines(CGMutablePathRef p, const CGAffineTransform *m, const CGPoint *q, size_t n) { if (n) CGPathMoveToPoint(p, m, q[0].x, q[0].y); for (size_t i = 1; i < n; i++) CGPathAddLineToPoint(p, m, q[i].x, q[i].y); }
void CGPathAddRelativeArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat delta) {
  if (!p || !isfinite(delta)) return; int n = (int)fmin(ceil(fabs(delta) / M_PI_2 - 1e-9), 1000); CGFloat step = n ? delta / n : 0, k = 4.0 / 3 * tan(step / 4), a = from, c = cos(a), s = sin(a);
  if (CGPathIsEmpty(p)) CGPathMoveToPoint(p, m, x + r * c, y + r * s); else CGPathAddLineToPoint(p, m, x + r * c, y + r * s);
  for (int i = 1; i <= n; i++) { a = from + step * i; CGFloat C = cos(a), S = sin(a); CGPathAddCurveToPoint(p, m, x + r * (c - k * s), y + r * (s + k * c), x + r * (C + k * S), y + r * (S - k * C), x + r * C, y + r * S); c = C; s = S; }
}
void CGPathAddArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat to, bool clockwise) {
  CGFloat d = to - from; if (!isfinite(d)) return;
  if (clockwise) { if (d < -2 * M_PI - 1e-9) d = -2 * M_PI; else if (d > 0) d = fmod(d, 2 * M_PI) - 2 * M_PI; } else { if (d > 2 * M_PI + 1e-9) d = 2 * M_PI; else if (d < 0) d = fmod(d, 2 * M_PI) + 2 * M_PI; }
  CGPathAddRelativeArc(p, m, x, y, r, from, d);
}
void CGPathAddArcToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat r) {
  if (CGPathIsEmpty(p)) return; CGPoint o = CGPathGetCurrentPoint(p); if (m) o = CGPointApplyAffineTransform(o, CGAffineTransformInvert(*m));
  CGFloat ux = o.x - ax, uy = o.y - ay, vx = bx - ax, vy = by - ay, u = hypot(ux, uy), v = hypot(vx, vy), cross = ux * vy - uy * vx;
  if (u == 0 || v == 0 || r == 0 || fabs(cross) < 1e-9 * u * v) { CGPathAddLineToPoint(p, m, ax, ay); return; }
  ux /= u; uy /= u; vx /= v; vy /= v; CGFloat half = acos(fmax(-1, fmin(1, ux * vx + uy * vy))) / 2, d = r / tan(half), h = r / sin(half), bxx = ux + vx, byy = uy + vy, b = hypot(bxx, byy), cx = ax + bxx / b * h, cy = ay + byy / b * h;
  CGFloat from = atan2(ay + uy * d - cy, ax + ux * d - cx), to = atan2(ay + vy * d - cy, ax + vx * d - cx); CGPathAddArc(p, m, cx, cy, r, from, to, cross > 0);
}
#define ROUND 0.5522847498307936
void CGPathAddRoundedRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r, CGFloat w, CGFloat h) {
  r = CGRectStandardize(r); if (CGRectIsNull(r)) return; w = fmin(w, r.size.width / 2); h = fmin(h, r.size.height / 2); if (w <= 0 || h <= 0) { CGPathAddRect(p, m, r); return; }
  CGFloat x = r.origin.x, y = r.origin.y, X = x + r.size.width, Y = y + r.size.height, i = w * (1 - ROUND), j = h * (1 - ROUND);
  CGPathMoveToPoint(p, m, X, (y + Y) / 2); CGPathAddLineToPoint(p, m, X, Y - h); CGPathAddCurveToPoint(p, m, X, Y - j, X - i, Y, X - w, Y); CGPathAddLineToPoint(p, m, x + w, Y); CGPathAddCurveToPoint(p, m, x + i, Y, x, Y - j, x, Y - h);
  CGPathAddLineToPoint(p, m, x, y + h); CGPathAddCurveToPoint(p, m, x, y + j, x + i, y, x + w, y); CGPathAddLineToPoint(p, m, X - w, y); CGPathAddCurveToPoint(p, m, X - i, y, X, y + j, X, y + h); CGPathCloseSubpath(p);
}
void CGPathAddEllipseInRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r) {
  if (CGRectIsNull(r)) return; CGFloat a = r.size.width / 2, b = r.size.height / 2, x = r.origin.x + a, y = r.origin.y + b, i = a * ROUND, j = b * ROUND;
  CGPathMoveToPoint(p, m, x + a, y); CGPathAddCurveToPoint(p, m, x + a, y + j, x + i, y + b, x, y + b); CGPathAddCurveToPoint(p, m, x - i, y + b, x - a, y + j, x - a, y); CGPathAddCurveToPoint(p, m, x - a, y - j, x - i, y - b, x, y - b); CGPathAddCurveToPoint(p, m, x + i, y - b, x + a, y - j, x + a, y); CGPathCloseSubpath(p);
}
void CGPathAddPath(CGMutablePathRef p, const CGAffineTransform *m, CGPathRef q) { if (!p || !q) return; size_t n = q->used; for (size_t i = 0, k = 0; i < n; i++) { uint8_t op = q->ops[i]; CGPoint t[3]; memcpy(t, q->points + k, uses[op] * sizeof(CGPoint)); add(p, m, op, t); k += uses[op]; } }
CGMutablePathRef CGPathCreateMutableCopyByTransformingPath(CGPathRef q, const CGAffineTransform *m) { if (!q) return NULL; CGMutablePathRef p = CGPathCreateMutable(); CGPathAddPath(p, m, q); return p; }
CGMutablePathRef CGPathCreateMutableCopy(CGPathRef p) { return CGPathCreateMutableCopyByTransformingPath(p, NULL); }
CGPathRef CGPathCreateCopy(CGPathRef p) { return CGPathCreateMutableCopy(p); }
CGPathRef CGPathCreateCopyByTransformingPath(CGPathRef p, const CGAffineTransform *m) { return CGPathCreateMutableCopyByTransformingPath(p, m); }
CGPathRef CGPathCreateWithRect(CGRect r, const CGAffineTransform *m) { CGMutablePathRef p = CGPathCreateMutable(); CGPathAddRect(p, m, r); return p; }
CGPathRef CGPathCreateWithEllipseInRect(CGRect r, const CGAffineTransform *m) { CGMutablePathRef p = CGPathCreateMutable(); CGPathAddEllipseInRect(p, m, r); return p; }
CGPathRef CGPathCreateWithRoundedRect(CGRect r, CGFloat w, CGFloat h, const CGAffineTransform *m) { CGMutablePathRef p = CGPathCreateMutable(); CGPathAddRoundedRect(p, m, r, w, h); return p; }
void CGPathApply(CGPathRef p, void *info, CGPathApplierFunction f) { if (p) for (size_t i = 0, k = 0; i < p->used; i++) { CGPathElement e = {p->ops[i], p->points + k}; k += uses[p->ops[i]]; f(info, &e); } }
bool CGPathIsRect(CGPathRef p, CGRect *r) {
  static const uint8_t want[] = {0, 1, 1, 1}; if (!p || p->used < 4 || memcmp(p->ops, want, 4)) return false; const CGPoint *q = p->points; size_t i = 4;
  if (i < p->used && p->ops[i] == kCGPathElementAddLineToPoint) { if (!CGPointEqualToPoint(q[4], q[0])) return false; i++; } if (i < p->used && p->ops[i] == kCGPathElementCloseSubpath) i++; if (i != p->used) return false;
  if (!((q[0].y == q[1].y && q[1].x == q[2].x && q[2].y == q[3].y && q[3].x == q[0].x) || (q[0].x == q[1].x && q[1].y == q[2].y && q[2].x == q[3].x && q[3].y == q[0].y))) return false;
  if (r) *r = CGRectStandardize(CGRectMake(q[0].x, q[0].y, q[2].x - q[0].x, q[2].y - q[0].y)); return true;
}
static CGRect around(const CGPoint *p, size_t n) { if (!n) return CGRectNull; double x = p->x, y = p->y, X = x, Y = y; for (size_t i = 1; i < n; i++) { x = fmin(x, p[i].x); y = fmin(y, p[i].y); X = fmax(X, p[i].x); Y = fmax(Y, p[i].y); } return CGRectMake(x, y, X - x, Y - y); }
CGRect CGPathGetBoundingBox(CGPathRef p) { return p ? around(p->points, p->count) : CGRectNull; }
static double at(const double *v, int n, double t) { double s = 1 - t; return n == 3 ? s * s * v[0] + 2 * s * t * v[1] + t * t * v[2] : s * s * s * v[0] + 3 * s * s * t * v[1] + 3 * s * t * t * v[2] + t * t * t * v[3]; }
// The extreme values of a curve in one direction.
static void extremes(const double *v, int n, double *low, double *high) {
  double t[2]; int k = 0;
  if (n == 3) { double d = v[0] - 2 * v[1] + v[2]; if (d) t[k++] = (v[0] - v[1]) / d; }
  else { double a = -v[0] + 3 * v[1] - 3 * v[2] + v[3], b = 2 * (v[0] - 2 * v[1] + v[2]), c = v[1] - v[0]; if (fabs(a) < 1e-12) { if (b) t[k++] = -c / b; } else { double d = b * b - 4 * a * c; if (d >= 0) { d = sqrt(d); t[k++] = (-b + d) / (2 * a); t[k++] = (-b - d) / (2 * a); } } }
  *low = fmin(v[0], v[n - 1]); *high = fmax(v[0], v[n - 1]); while (k--) if (t[k] > 0 && t[k] < 1) { double w = at(v, n, t[k]); *low = fmin(*low, w); *high = fmax(*high, w); }
}
CGRect CGPathGetPathBoundingBox(CGPathRef p) {
  CGRect all = CGRectNull; CGPoint now = {0, 0}; if (p) for (size_t i = 0, k = 0; i < p->used; i++) {
    int n = uses[p->ops[i]]; const CGPoint *q = p->points + k; k += n; if (n < 2) { if (n) { now = q[0]; all = CGRectUnion(all, CGRectMake(now.x, now.y, 0, 0)); } continue; }
    double x[4] = {now.x}, y[4] = {now.y}, a, b, c, d; for (int j = 0; j < n; j++) { x[j + 1] = q[j].x; y[j + 1] = q[j].y; } extremes(x, n + 1, &a, &b); extremes(y, n + 1, &c, &d); all = CGRectUnion(all, CGRectMake(a, c, b - a, d - c)); now = q[n - 1];
  } return all;
}

// ---- Lines

static void begin(Lines *l) { if (l->parts + 1 >= l->slots) { l->slots = l->slots * 2 + 8; l->starts = realloc(l->starts, l->slots * sizeof *l->starts); l->closed = realloc(l->closed, l->slots); } l->starts[l->parts] = l->n; l->closed[l->parts] = false; l->starts[++l->parts] = l->n; }
static void put(Lines *l, CGPoint p) { if (!isfinite(p.x) || !isfinite(p.y)) return; if (l->n == l->room) l->p = realloc(l->p, (l->room = l->room * 2 + 32) * sizeof(CGPoint)); l->p[l->n++] = p; l->starts[l->parts] = l->n; }
void lines_free(Lines *l) { free(l->p); free(l->starts); free(l->closed); memset(l, 0, sizeof *l); }
void lines_flatten(Lines *l, CGPathRef p, const CGAffineTransform *m, double tolerance) {
  memset(l, 0, sizeof *l); if (!p) return; CGPoint now = {0, 0}, start = now;
  for (size_t i = 0, k = 0; i < p->used; i++) {
    int op = p->ops[i], n = uses[op]; double x[4] = {now.x}, y[4] = {now.y}; for (int j = 0; j < n; j++) { CGPoint q = p->points[k++]; if (m) q = CGPointApplyAffineTransform(q, *m); x[j + 1] = q.x; y[j + 1] = q.y; }
    if (op == kCGPathElementMoveToPoint) { begin(l); start = CGPointMake(x[1], y[1]); put(l, start); now = start; continue; }
    if (op == kCGPathElementCloseSubpath) { if (l->parts) l->closed[l->parts - 1] = true; now = start; continue; }
    // The distance from the lines to the curve falls with the square of their number.
    double bend = 0; for (int j = 0; j + 2 <= n; j++) bend = fmax(bend, hypot(x[j] - 2 * x[j + 1] + x[j + 2], y[j] - 2 * y[j + 1] + y[j + 2]));
    double want = n < 2 ? 1 : ceil(sqrt(bend * (n == 2 ? 0.25 : 0.75) / tolerance)); int steps = want >= 1 ? (int)fmin(want, 500) : 1;
    for (int s = 1; s < steps; s++) put(l, CGPointMake(at(x, n + 1, (double)s / steps), at(y, n + 1, (double)s / steps)));
    now = CGPointMake(x[n], y[n]); put(l, now);
  }
}
void lines_dash(Lines *out, const Lines *in, double phase, const CGFloat *len, size_t n) {
  memset(out, 0, sizeof *out); double sum = 0; for (size_t i = 0; i < n; i++) sum += fmax(len[i], 0); if (sum <= 0) return; double whole = n & 1 ? sum * 2 : sum; phase = fmod(phase, whole); if (phase < 0) phase += whole;
  for (size_t part = 0; part < in->parts; part++) {
    size_t a = in->starts[part], count = in->starts[part + 1] - a, k = 0; double left = phase; bool on = true; while (left >= len[k % n]) { left -= len[k % n]; k++; on = !on; } left = len[k % n] - left;
    size_t segments = count ? in->closed[part] ? count : count - 1 : 0, pieces = 0; if (on && count) { begin(out); put(out, in->p[a]); }
    for (size_t s = 0; s < segments; s++) {
      CGPoint p = in->p[a + s], q = in->p[a + (s + 1) % count]; double d = hypot(q.x - p.x, q.y - p.y), done = 0; if (d == 0) continue;
      while (d - done > left) { done += left; CGPoint t = {p.x + (q.x - p.x) * done / d, p.y + (q.y - p.y) * done / d}; if (on) put(out, t); on = !on; if (on) { begin(out); put(out, t); } left = len[++k % n]; if (++pieces > 200000) return; }
      left -= d - done; if (on) put(out, q);
    }
  }
}
// Adds an outline; all turn the same way, so that together they never cancel.
static void outline(Lines *l, const CGAffineTransform *m, const CGPoint *p, int n) {
  double area = 0; for (int i = 0; i < n; i++) { CGPoint a = p[i], b = p[(i + 1) % n]; area += (a.x - p[0].x) * (b.y - p[0].y) - (b.x - p[0].x) * (a.y - p[0].y); } if (m && m->a * m->d - m->b * m->c < 0) area = -area;
  begin(l); l->closed[l->parts - 1] = true; for (int i = 0; i < n; i++) { CGPoint q = p[area < 0 ? n - 1 - i : i]; put(l, m ? CGPointApplyAffineTransform(q, *m) : q); }
}
static void dot(Lines *l, const CGAffineTransform *m, CGPoint c, double r, double tolerance) { CGPoint p[64]; int n = r > tolerance ? (int)ceil(M_PI / acos(1 - fmin(tolerance / r, 0.5))) : 4; n = MAX2(8, MIN2(n, 64)); for (int i = 0; i < n; i++) p[i] = CGPointMake(c.x + r * cos(2 * M_PI * i / n), c.y + r * sin(2 * M_PI * i / n)); outline(l, m, p, n); }
void lines_stroke(Lines *out, const Lines *in, const CGAffineTransform *m, double width, CGLineCap cap, CGLineJoin join, double miter, double tolerance) {
  memset(out, 0, sizeof *out); double r = width / 2; if (!(r > 0)) return; CGPoint *v = NULL;
  for (size_t part = 0; part < in->parts; part++) {
    size_t a = in->starts[part], count = in->starts[part + 1] - a, n = 0; if (!count) continue; v = realloc(v, (count + 1) * sizeof(CGPoint));
    for (size_t i = 0; i < count; i++) if (!n || !CGPointEqualToPoint(v[n - 1], in->p[a + i])) v[n++] = in->p[a + i];
    bool closed = in->closed[part]; if (closed && n > 1 && CGPointEqualToPoint(v[0], v[n - 1])) n--;
    if (n == 1) { if (count < 2 && !closed) continue; if (cap == kCGLineCapRound) dot(out, m, v[0], r, tolerance); else if (cap == kCGLineCapSquare) { CGPoint q[] = {{v[0].x - r, v[0].y - r}, {v[0].x + r, v[0].y - r}, {v[0].x + r, v[0].y + r}, {v[0].x - r, v[0].y + r}}; outline(out, m, q, 4); } continue; }
    size_t segments = closed ? n : n - 1; double px = 0, py = 0;
    if (closed) { CGPoint p = v[n - 1], q = v[0]; double d = hypot(q.x - p.x, q.y - p.y); px = (q.x - p.x) / d; py = (q.y - p.y) / d; }
    for (size_t s = 0; s < segments; s++) {
      CGPoint p = v[s], q = v[(s + 1) % n]; double d = hypot(q.x - p.x, q.y - p.y), x = (q.x - p.x) / d, y = (q.y - p.y) / d; bool first = !closed && s == 0, last = !closed && s + 1 == segments;
      if (!first) {
        double cross = px * y - py * x, dots = px * x + py * y; CGPoint b = p;
        if (join == kCGLineJoinRound) { if (dots < 0.999) dot(out, m, b, r, tolerance); }
        else if (fabs(cross) > 1e-9 || dots < 0) {
          double side = cross > 0 ? -r : r; CGPoint e = {b.x - py * side, b.y + px * side}, f = {b.x - y * side, b.y + x * side}; double half = sqrt(fmax(0, (1 + dots) / 2)); // the cosine of half the turn
          if (join == kCGLineJoinMiter && half > 1e-6 && 1 / half <= miter) { double mx = (e.x + f.x) / 2 - b.x, my = (e.y + f.y) / 2 - b.y, k = 1 / (half * half); CGPoint t[] = {b, e, {b.x + mx * k, b.y + my * k}, f}; outline(out, m, t, 4); }
          else { CGPoint t[] = {b, e, f}; outline(out, m, t, 3); }
        }
      }
      if (cap == kCGLineCapRound) { if (first) dot(out, m, p, r, tolerance); if (last) dot(out, m, q, r, tolerance); }
      if (cap == kCGLineCapSquare) { if (first) { p.x -= x * r; p.y -= y * r; } if (last) { q.x += x * r; q.y += y * r; } }
      CGPoint t[] = {{p.x - y * r, p.y + x * r}, {q.x - y * r, q.y + x * r}, {q.x + y * r, q.y - x * r}, {p.x + y * r, p.y - x * r}}; outline(out, m, t, 4); px = x; py = y;
    }
  }
  free(v);
}
static CGPathRef from_lines(Lines *l) { CGMutablePathRef p = CGPathCreateMutable(); for (size_t i = 0; i < l->parts; i++) { size_t a = l->starts[i], n = l->starts[i + 1] - a; if (!n) continue; CGPathAddLines(p, NULL, l->p + a, n); if (l->closed[i]) CGPathCloseSubpath(p); } lines_free(l); return p; }
CGPathRef CGPathCreateCopyByDashingPath(CGPathRef p, const CGAffineTransform *m, CGFloat phase, const CGFloat *len, size_t n) { if (!p) return NULL; if (!n) return CGPathCreateCopyByTransformingPath(p, m); Lines a, b; lines_flatten(&a, p, m, 0.05); lines_dash(&b, &a, phase, len, n); lines_free(&a); return from_lines(&b); }
CGPathRef CGPathCreateCopyByStrokingPath(CGPathRef p, const CGAffineTransform *m, CGFloat width, CGLineCap cap, CGLineJoin join, CGFloat miter) { if (!p) return NULL; Lines a, b; lines_flatten(&a, p, NULL, 0.05); lines_stroke(&b, &a, m, width, cap, join, miter, 0.05); lines_free(&a); return from_lines(&b); }
bool CGPathContainsPoint(CGPathRef p, const CGAffineTransform *m, CGPoint q, bool eo) {
  Lines l; lines_flatten(&l, p, m, 0.01); int turns = 0;
  for (size_t i = 0; i < l.parts; i++) { size_t a = l.starts[i], n = l.starts[i + 1] - a; for (size_t j = 0; j < n; j++) { CGPoint s = l.p[a + j], e = l.p[a + (j + 1) % n]; if ((s.y <= q.y) != (e.y <= q.y) && s.x + (q.y - s.y) / (e.y - s.y) * (e.x - s.x) > q.x) turns += s.y < e.y ? 1 : -1; } }
  lines_free(&l); return eo ? turns & 1 : turns != 0;
}
