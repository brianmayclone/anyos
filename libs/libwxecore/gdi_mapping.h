// SPDX-License-Identifier: MIT
// Device coordinates are relative to the viewport origin, logical coordinates
// to the window origin. Device clipping and the brush origin stay in pixels.
#pragma once
EXPORT int GetGraphicsMode(Handle id) {
  Context *d = context(id);
  return d ? d->graphics : 0;
}
EXPORT int SetGraphicsMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || (mode != 1 && mode != 2)) return 0;
  World m = d->world;
  if (mode == 1 && (m.xx != 1 || m.yy != 1 || m.dx || m.dy)) return 0;
  int old = d->graphics;
  d->graphics = mode;
  return old;
}
EXPORT int GetWorldTransform(Handle id, World *out) {
  Context *d = context(id);
  if (!d || !out) return 0;
  *out = d->world;
  return 1;
}
static int axis_aligned(World m) {
  return m.xx > 0 && m.yy > 0 && !m.xy && !m.yx &&
         __builtin_isfinite(m.xx) && __builtin_isfinite(m.yy) &&
         __builtin_isfinite(m.dx) && __builtin_isfinite(m.dy);
}
EXPORT int ModifyWorldTransform(Handle id, const World *m, unsigned mode) {
  Context *d = context(id);
  if (!d || d->graphics != 2) return 0;
  World next = {1, 0, 0, 1, 0, 0};
  if (mode != 1) {
    if (!m || mode < 2 || mode > 4 || !axis_aligned(*m)) return 0;
    next = *m;
    if (mode != 4) {
      // GDI composes row vectors. Left multiplication applies m first.
      World left = mode == 2 ? *m : d->world;
      World right = mode == 2 ? d->world : *m;
      next.xx = left.xx * right.xx;
      next.yy = left.yy * right.yy;
      next.dx = left.dx * right.xx + right.dx;
      next.dy = left.dy * right.yy + right.dy;
      if (!axis_aligned(next)) return 0;
    }
  }
#ifndef WXE_HOST_TEST
  if (d->recorder) {
    struct { World m; unsigned mode; } change = {mode == 1 ? next : *m, mode};
    wxe_meta_state(d->recorder, mode == 4 ? 35 : 36, &change, mode == 4 ? sizeof(World) : sizeof change);
  }
#endif
  d->world = next;
  return 1;
}
// First a, then b. The result may be one of them.
EXPORT int CombineTransform(World *out, const World *a, const World *b) {
  if (!out || !a || !b)
    return 0;
  *out = (World){a->xx * b->xx + a->xy * b->yx, a->xx * b->xy + a->xy * b->yy,
                 a->yx * b->xx + a->yy * b->yx, a->yx * b->xy + a->yy * b->yy,
                 a->dx * b->xx + a->dy * b->yx + b->dx,
                 a->dx * b->xy + a->dy * b->yy + b->dy};
  return 1;
}
EXPORT int SetWorldTransform(Handle id, const World *m) {
  return ModifyWorldTransform(id, m, 4);
}

EXPORT int GetMapMode(Handle id) {
  Context *d = context(id);
  return d ? d->mode : 0;
}
EXPORT int SetMapMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || mode < 1 || mode > 8)
    return 0;
  RECORD_STATE(d, 17, mode);
  int old = d->mode;
  d->mode = mode;
  if (mode == 1) {
    d->window_ext = d->viewport_ext = (Point){1, 1};
  } else if (mode != 8 && !(mode == 7 && old == 7)) {
    // Tenths or hundredths of a millimetre, hundredths or thousandths
    // of an inch, twips, and the initial isotropic metric mapping.
    static const int units[] = {0, 0, 254, 2540, 100, 1000, 1440, 254};
    int x = GetDeviceCaps(id, 88), y = GetDeviceCaps(id, 90);
    d->window_ext = (Point){units[mode], units[mode]};
    d->viewport_ext = (Point){x > 0 ? x : 96, -(y > 0 ? y : x > 0 ? x : 96)};
  }
  return old;
}

static int64_t magnitude(int x) { return x < 0 ? -(int64_t)x : x; }
static int fit_axis(int value, int base, int denominator, int sign) {
  int64_t n = (magnitude(value) * magnitude(base) + magnitude(denominator) / 2) /
              magnitude(denominator);
  if (!n)
    n = 1;
  return (int)(sign < 0 ? -n : n);
}
static int set_extent(Context *d, Point *p, int x, int y, Point *old) {
  if (d->mode >= 7 && (!x || !y))
    return 0;
  if (old)
    *old = *p;
  if (d->mode < 7)
    return 1;
  *p = (Point){x, y};
  if (d->mode == 7) {
    Point w = d->window_ext, *v = &d->viewport_ext;
    if (magnitude(v->x) * magnitude(w.y) > magnitude(v->y) * magnitude(w.x))
      v->x = fit_axis(v->y, w.x, w.y, v->x);
    else
      v->y = fit_axis(v->x, w.y, w.x, v->y);
  }
  return 1;
}
static int set_origin(Context *d, Point *p, int x, int y, Point *old) {
  (void)d;
  if (old)
    *old = *p;
  *p = (Point){x, y};
  return 1;
}
#define DC_PAIR(name, field, setter, type)                                     \
  EXPORT int Get##name##Ex(Handle id, Point *out) {                       \
    Context *d = context(id);                                             \
    if (!d || !out)                                                       \
      return 0;                                                           \
    *out = d->field;                                                      \
    return 1;                                                             \
  }                                                                       \
  EXPORT int Set##name##Ex(Handle id, int x, int y, Point *old) {         \
    Context *d = context(id);                                             \
    if (!d || !setter(d, &d->field, x, y, old)) return 0;                 \
    RECORD_STATE(d, type, x, y);                                          \
    return 1;                                                             \
  }
DC_PAIR(BrushOrg, brush_origin, set_origin, 13)
DC_PAIR(WindowOrg, window_org, set_origin, 10)
DC_PAIR(ViewportOrg, viewport_org, set_origin, 12)
DC_PAIR(WindowExt, window_ext, set_extent, 9)
DC_PAIR(ViewportExt, viewport_ext, set_extent, 11)
#undef DC_PAIR
EXPORT int OffsetWindowOrgEx(Handle id, int dx, int dy, Point *old) {
  Context *d = context(id);
  if (!d) return 0;
  int x, y;
  if (__builtin_add_overflow(d->window_org.x, dx, &x) ||
      __builtin_add_overflow(d->window_org.y, dy, &y)) return 0;
  return SetWindowOrgEx(id, x, y, old);
}

static int map_axis(int *p, int from, int to, int base, int extent) {
  int64_t n = ((int64_t)*p - from) * extent;
  int64_t delta = n / base;
  int64_t remainder = n % base;
  if (magnitude((int)remainder) * 2 >= magnitude(base))
    delta += (n < 0) != (base < 0) ? -1 : 1;
  if (delta < (int64_t)INT32_MIN - to || delta > (int64_t)INT32_MAX - to)
    return 0;
  *p = (int)(to + delta);
  return 1;
}
static int rounded_coordinate(int *out, double value) {
  if (!(value > (double)INT32_MIN - .5 && value < (double)INT32_MAX + .5)) return 0;
  *out = (int)(value + (value < 0 ? -.5 : .5));
  return 1;
}
static int map_length(int *v, float scale, int base, int extent) {
  if (scale == 1) return map_axis(v, 0, 0, base, extent);
  return rounded_coordinate(v, (double)*v * scale * extent / base);
}
static int map_xy(const Context *d, int *x, int *y, int inverse) {
  if (d->graphics == 2) {
    World m = d->world;
    Point w = d->window_org, v = d->viewport_org;
    double sx = (double)d->viewport_ext.x / d->window_ext.x;
    double sy = (double)d->viewport_ext.y / d->window_ext.y;
    // Compose world-to-page and page-to-device before rounding once.
    double dx = (m.dx - (double)w.x) * sx + v.x;
    double dy = (m.dy - (double)w.y) * sy + v.y;
    sx *= m.xx;
    sy *= m.yy;
    return rounded_coordinate(x, inverse ? (*x - dx) / sx : *x * sx + dx) &&
           rounded_coordinate(y, inverse ? (*y - dy) / sy : *y * sy + dy);
  }
  Point a = inverse ? d->viewport_org : d->window_org;
  Point b = inverse ? d->window_org : d->viewport_org;
  Point u = inverse ? d->viewport_ext : d->window_ext;
  Point v = inverse ? d->window_ext : d->viewport_ext;
  return map_axis(x, a.x, b.x, u.x, v.x) && map_axis(y, a.y, b.y, u.y, v.y);
}
static int map_points(Handle id, Point *points, int n, int inverse) {
  Context *d = context(id);
  if (!d || n < 0 || (!points && n))
    return 0;
  for (int i = 0; i < n; ++i) {
    Point p = points[i];
    if (!map_xy(d, &p.x, &p.y, inverse))
      return 0;
    points[i] = p;
  }
  return 1;
}
EXPORT int LPtoDP(Handle id, Point *p, int n) { return map_points(id, p, n, 0); }
EXPORT int DPtoLP(Handle id, Point *p, int n) { return map_points(id, p, n, 1); }
static int map_bounds(const Context *d, Rect *r, int inverse) {
  if (!map_xy(d, &r->left, &r->top, inverse) ||
      !map_xy(d, &r->right, &r->bottom, inverse))
    return 0;
  if ((d->viewport_ext.x < 0) != (d->window_ext.x < 0)) {
    int tmp = r->left;
    r->left = r->right;
    r->right = tmp;
  }
  if ((d->viewport_ext.y < 0) != (d->window_ext.y < 0)) {
    int tmp = r->top;
    r->top = r->bottom;
    r->bottom = tmp;
  }
  return 1;
}
