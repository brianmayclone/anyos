// SPDX-License-Identifier: MIT
// Polygons, curves and the USER32 frame helpers of the PE32+ surface.
// Curves become device polygons, so brushes, pens and clipping are shared.
#pragma once

EXPORT Handle CreatePatternBrush(Handle);
enum { SHAPE_POINTS = 4096, CIRCLE = 128 };

typedef struct { unsigned style; Color color; uintptr_t hatch; } LogicalBrush;
typedef struct { unsigned style; Point width; Color color; } LogicalPen;

EXPORT Handle CreateHatchBrush(int hatch, Color value) {
  // Rows of the 8x8 cells, most significant bit first.
  static const uint8_t cells[6][8] = {
      {0, 0, 0, 0, 0xff, 0, 0, 0},                             // horizontal
      {8, 8, 8, 8, 8, 8, 8, 8},                                // vertical
      {0x80, 0x40, 0x20, 0x10, 8, 4, 2, 1},                    // downward
      {1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80},                    // upward
      {8, 8, 8, 8, 0xff, 8, 8, 8},                             // cross
      {0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81}};       // diagonal cross
  if (hatch < 0 || hatch > 5) return 0;
  Object *o = make(BRUSH);
  if (!o) return 0;
  if (!allocate(&o->image, 8, 8, 0)) {
    o->kind = NONE;
    return 0;
  }
  for (int i = 0; i < 64; ++i) o->image.bits[i] = cells[hatch][i / 8] >> (7 - i % 8) & 1;
  o->color = swap_rb(value);
  o->style = 2; // BS_HATCHED, gaps use the DC background
  o->pattern_source = o->id;
  return o->id;
}
EXPORT Handle CreateBrushIndirect(const LogicalBrush *b) {
  if (!b) return 0;
  switch (b->style) {
  case 0: return CreateSolidBrush(b->color);
  case 1: return GetStockObject(5);
  case 2: return CreateHatchBrush((int)b->hatch, b->color);
  case 3: return CreatePatternBrush(b->hatch);
  }
  SetLastError(87);
  return 0;
}
EXPORT Handle CreatePenIndirect(const LogicalPen *p) {
  return p ? CreatePen(p->style == 6 ? 0 : (int)p->style, p->width.x, p->color) : 0;
}
EXPORT Handle ExtCreatePen(unsigned style, unsigned width, const LogicalBrush *b, unsigned count,
                           const unsigned *dashes) {
  unsigned kind = style & 15;
  if (!b || kind > 8 || (kind == 7) != (count && dashes)) {
    SetLastError(87);
    return 0;
  }
  // Join and cap styles do not change the square raster stroke.
  if (kind >= 6) kind = kind == 6 ? 0 : 2;
  return CreatePen(b->style == 1 ? 5 : (int)kind, (int)(width > 512 ? 512 : width), b->color);
}

// Fill device polygons. Each scan line samples the pixel centre. Alternate
// mode toggles, winding mode sums the edge directions.
static int fill_polygons(Context *d, const Point *points, const int *counts, int n, Object *brush) {
  Image *im = image(d);
  if (!im) return 0;
  Rect clip = dc_bounds(d, image_bounds(im));
  int total = 0, top = INT32_MAX, bottom = INT32_MIN;
  for (int i = 0; i < n; ++i) total += counts[i];
  for (int i = 0; i < total; ++i) {
    top = min_i(top, points[i].y);
    bottom = max_i(bottom, points[i].y);
  }
  struct Cross { int x, turn; } *cross = HeapAlloc(GetProcessHeap(), 0, (size_t)max_i(total, 1) * sizeof(*cross));
  if (!cross) {
    SetLastError(8);
    return 0;
  }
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
        int64_t den = 2 * ((int64_t)b.y - a.y);
        int64_t num = (2 * ((int64_t)y - a.y) + 1) * ((int64_t)b.x - a.x);
        // Round to the first pixel centre right of the edge.
        int64_t x = a.x + (num >= 0 ? (num + den / 2) / den : -((-num + den / 2) / den));
        int at = hits++;
        for (; at && cross[at - 1].x > x; --at) cross[at] = cross[at - 1];
        cross[at].x = (int)x;
        cross[at].turn = turn;
      }
    int inside = 0;
    for (int i = 0; i + 1 < hits; ++i) {
      inside = d->fill_mode == 2 ? inside + cross[i].turn : !inside;
      if (inside) brush_fill(d, im, brush, clip, cross[i].x, y, cross[i + 1].x, y + 1);
    }
  }
  HeapFree(GetProcessHeap(), 0, cross);
  return 1;
}
static void stroke_points(Context *d, const Point *p, int n, int closed) {
  Image *im = image(d);
  Object *pen = d->selected[PEN];
  if (!im || pen->style == 5) return;
  Rect clip = dc_bounds(d, image_bounds(im));
  for (int i = 0; i + !closed < n; ++i)
    raster_stroke(im, clip, p[i], p[(i + 1) % n], pen->style, pen->width, dc_color(d, pen), d->rop);
}
static int paint_shape(Context *d, const Point *p, int n) {
  if (d->selected[BRUSH]->style != 5 && !fill_polygons(d, p, &n, 1, d->selected[BRUSH])) return 0;
  stroke_points(d, p, n, 1);
  changed(d);
  return 1;
}
// Copy logical points to device space. The caller frees the result.
static Point *device_points(Context *d, const Point *in, int n) {
  if (!d || !in || n < 1 || n > 1 << 20) {
    SetLastError(d ? 87 : 6);
    return NULL;
  }
  Point *p = HeapAlloc(GetProcessHeap(), 0, (size_t)n * sizeof(*p));
  if (!p) SetLastError(8);
  for (int i = 0; p && i < n; ++i) {
    p[i] = in[i];
    if (!map_xy(d, &p[i].x, &p[i].y, 0) || !limited(p[i].x) || !limited(p[i].y)) {
      HeapFree(GetProcessHeap(), 0, p);
      SetLastError(87);
      return NULL;
    }
  }
  return p;
}
EXPORT int GetPolyFillMode(Handle id) {
  Context *d = context(id);
  return !d ? 0 : d->fill_mode == 2 ? 2 : 1;
}
EXPORT int SetPolyFillMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || (mode != 1 && mode != 2)) return 0;
  int old = GetPolyFillMode(id);
  d->fill_mode = mode;
  return old;
}
EXPORT int PolyPolygon(Handle id, const Point *in, const int *counts, int n) {
  Context *d = context(id);
  int64_t total = 0;
  for (int i = 0; counts && i < n; ++i) {
    if (counts[i] < 2) total = 1 << 21;
    total += counts[i];
  }
  Point *p = counts && n > 0 && total <= 1 << 20 ? device_points(d, in, (int)total) : NULL;
  if (!p) return 0;
  int ok = d->selected[BRUSH]->style == 5 || fill_polygons(d, p, counts, n, d->selected[BRUSH]);
  Point *part = p;
  for (int i = 0; ok && i < n; part += counts[i++]) stroke_points(d, part, counts[i], 1);
  HeapFree(GetProcessHeap(), 0, p);
  changed(d);
  return ok;
}
EXPORT int Polygon(Handle id, const Point *in, int n) { return PolyPolygon(id, in, &n, 1); }
EXPORT int Polyline(Handle id, const Point *in, int n) {
  Context *d = context(id);
  Point *p = n >= 2 ? device_points(d, in, n) : NULL;
  if (!p) return 0;
  stroke_points(d, p, n, 0);
  HeapFree(GetProcessHeap(), 0, p);
  changed(d);
  return 1;
}

static int nearest(double v) { return (int)(v < 0 ? v - .5 : v + .5); }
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
static int shape_bounds(Context *d, Rect *r) {
  if (!image(d) || !map_bounds(d, r, 0) || !limited(r->left) || !limited(r->top) ||
      !limited(r->right) || !limited(r->bottom)) return 0;
  *r = (Rect){min_i(r->left, r->right), min_i(r->top, r->bottom),
              max_i(r->left, r->right) - 1, max_i(r->top, r->bottom) - 1};
  return r->left < r->right && r->top < r->bottom;
}
EXPORT int RoundRect(Handle id, int l, int t, int r, int b, int w, int h) {
  Context *d = context(id);
  Rect box = {l, t, r, b}, size = {0, 0, w, h}, zero = {0};
  Point p[CIRCLE + 4];
  if (!d || !shape_bounds(d, &box) || !map_bounds(d, &size, 0) || !map_bounds(d, &zero, 0)) return 0;
  return paint_shape(d, p, rounded_points(box, size.right - zero.left, size.bottom - zero.top, p));
}
EXPORT int Ellipse(Handle id, int l, int t, int r, int b) {
  Context *d = context(id);
  Rect box = {l, t, r, b};
  Point p[CIRCLE + 4];
  if (!d || !shape_bounds(d, &box)) return 0;
  return paint_shape(d, p, rounded_points(box, 1 << 20, 1 << 20, p));
}
// kind 0 is an open arc, 1 a chord and 2 a pie. Both radial points select
// the closest step of the circle, and the arc runs counterclockwise.
static int draw_arc(Handle id, Rect box, Point from, Point to, int kind) {
  Context *d = context(id);
  double unit[CIRCLE][2];
  Point p[CIRCLE + 2];
  if (!d || !shape_bounds(d, &box) || !map_xy(d, &from.x, &from.y, 0) || !map_xy(d, &to.x, &to.y, 0))
    return 0;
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
  if (kind == 2) p[n++] = (Point){nearest(cx), nearest(cy)};
  if (kind) return paint_shape(d, p, n);
  stroke_points(d, p, n, 0);
  changed(d);
  return 1;
}
EXPORT int Arc(Handle id, int l, int t, int r, int b, int x1, int y1, int x2, int y2) {
  return draw_arc(id, (Rect){l, t, r, b}, (Point){x1, y1}, (Point){x2, y2}, 0);
}
EXPORT int Chord(Handle id, int l, int t, int r, int b, int x1, int y1, int x2, int y2) {
  return draw_arc(id, (Rect){l, t, r, b}, (Point){x1, y1}, (Point){x2, y2}, 1);
}
EXPORT int Pie(Handle id, int l, int t, int r, int b, int x1, int y1, int x2, int y2) {
  return draw_arc(id, (Rect){l, t, r, b}, (Point){x1, y1}, (Point){x2, y2}, 2);
}

EXPORT int GetCurrentPositionEx(Handle id, Point *out) {
  Context *d = context(id);
  if (!d || !out) return 0;
  *out = d->pos;
  return 1;
}
EXPORT int InvertRect(Handle id, const Rect *r) {
  Context *d = context(id);
  Image *im = image(d);
  if (!im || !r) return 0;
  Rect box = *r;
  if (!map_bounds(d, &box, 0)) return 0;
  box = restrict_bounds(box, dc_bounds(d, image_bounds(im)));
  for (int y = box.top; y < box.bottom; ++y) {
    Color *line = row(im, y);
    for (int x = box.left; x < box.right; ++x) line[x] ^= 0xffffff;
  }
  changed(d);
  return 1;
}
// Alternate pixels are inverted, so a second call removes the rectangle.
EXPORT int DrawFocusRect(Handle id, const Rect *r) {
  Context *d = context(id);
  Image *im = image(d);
  if (!im || !r) return 0;
  Rect box = *r;
  if (!map_bounds(d, &box, 0)) return 0;
  Rect clip = restrict_bounds(box, dc_bounds(d, image_bounds(im)));
  for (int y = clip.top; y < clip.bottom; ++y) {
    Color *line = row(im, y);
    int edge = y == box.top || y == box.bottom - 1;
    for (int x = clip.left; x < clip.right; ++x)
      if ((edge || x == box.left || x == box.right - 1) && !((x + y) & 1)) line[x] ^= 0xffffff;
  }
  changed(d);
  return 1;
}

// One line of a border: 1 left, 2 top, 4 right, 8 bottom.
static void edge_line(Handle id, Rect *r, unsigned sides, int light, int dark) {
  if (sides & 1) FillRect(id, &(Rect){r->left, r->top, r->left + 1, r->bottom}, GetSysColorBrush(light));
  if (sides & 2) FillRect(id, &(Rect){r->left, r->top, r->right, r->top + 1}, GetSysColorBrush(light));
  if (sides & 4) FillRect(id, &(Rect){r->right - 1, r->top, r->right, r->bottom}, GetSysColorBrush(dark));
  if (sides & 8) FillRect(id, &(Rect){r->left, r->bottom - 1, r->right, r->bottom}, GetSysColorBrush(dark));
  if (sides & 1) r->left++;
  if (sides & 2) r->top++;
  if (sides & 4) r->right--;
  if (sides & 8) r->bottom--;
}
EXPORT int DrawEdge(Handle id, Rect *r, unsigned edge, unsigned flags) {
  enum { SHADOW = 16, LIGHT = 20, DARK = 21, FACE = 15, LIGHT3D = 22 };
  if (!r || !context(id)) return 0;
  Rect in = *r;
  int plain = flags & 0xc000; // BF_FLAT, BF_MONO
  int soft = flags & 0x1000;  // BF_SOFT swaps both light shades
  if (edge & 1) edge_line(id, &in, flags & 15, plain ? SHADOW : soft ? LIGHT : LIGHT3D, plain ? SHADOW : DARK);
  else if (edge & 2) edge_line(id, &in, flags & 15, SHADOW, plain ? SHADOW : LIGHT);
  if (edge & 4) edge_line(id, &in, flags & 15, plain ? FACE : soft ? LIGHT3D : LIGHT, plain ? FACE : SHADOW);
  else if (edge & 8) edge_line(id, &in, flags & 15, plain ? FACE : DARK, plain ? FACE : LIGHT3D);
  if (flags & 0x800) FillRect(id, &in, GetSysColorBrush(FACE)); // BF_MIDDLE
  if (flags & 0x2000) *r = in;                                   // BF_ADJUST
  return 1;
}
EXPORT int DrawFrameControl(Handle id, Rect *r, unsigned type, unsigned state) {
  if (!r || !context(id) || type < 1 || type > 5) return 0;
  Rect in = *r;
  unsigned part = state & 0xff, pushed = state & 0x200;
  int check = type == 4 && part < 0x10, glyph = type != 4;
  Color ink = GetSysColor(state & 0x100 ? 17 : 18); // gray or button text
  if (type == 2) FillRect(id, &in, GetSysColorBrush(4)), ink = GetSysColor(7);
  else if (check) {
    int side = min_i(in.right - in.left, in.bottom - in.top);
    in.left += (in.right - in.left - side) / 2;
    in.top += (in.bottom - in.top - side) / 2;
    in.right = in.left + side;
    in.bottom = in.top + side;
    DrawEdge(id, &in, 10, 0x200f);
    FillRect(id, &in, GetSysColorBrush(state & 0x300 ? 15 : 5));
    glyph = (state & 0x400) != 0;
  } else DrawEdge(id, &in, pushed ? 10 : 5, 0x280f);
  if (!glyph) {
    if (state & 0x2000) *r = in; // DFCS_ADJUSTRECT
    return 1;
  }
  // A glyph occupies the middle half: check mark, cross, arrow or bar.
  int w = in.right - in.left, h = in.bottom - in.top, u = max_i(min_i(w, h) / 4, 1);
  int cx = in.left + w / 2 + !!pushed, cy = in.top + h / 2 + !!pushed;
  Handle pen = CreatePen(0, max_i(u / 2, 1), ink), brush = CreateSolidBrush(ink);
  Handle old_pen = SelectObject(id, pen), old_brush = SelectObject(id, brush);
  Point pos;
  GetCurrentPositionEx(id, &pos);
  if (check && (part & 4)) Ellipse(id, cx - u, cy - u, cx + u, cy + u);
  else if (check || (type == 2 && part == 1)) {
    Polyline(id, (Point[]){{cx - u, cy}, {cx - u / 3, cy + u}, {cx + u, cy - u}}, 3);
  } else if (type == 1 && part == 0) { // caption close
    Polyline(id, (Point[]){{cx - u, cy - u}, {cx + u, cy + u}}, 2);
    Polyline(id, (Point[]){{cx - u, cy + u}, {cx + u, cy - u}}, 2);
  } else if (type == 1 && part == 1) FillRect(id, &(Rect){cx - u, cy + u - 1, cx + u, cy + u + 1}, brush);
  else if (type == 1) {
    FrameRect(id, &(Rect){cx - u, cy - u, cx + u, cy + u}, brush);
  } else { // scroll arrows: up, down, left, right. A submenu points right.
    unsigned way = type == 2 ? (part & 4 ? 2 : 3) : part & 3;
    int s = way & 1 ? -1 : 1;
    Point a = way < 2 ? (Point){cx, cy - s * u / 2} : (Point){cx - s * u / 2, cy};
    Point b = way < 2 ? (Point){cx - u, cy + s * u / 2} : (Point){cx + s * u / 2, cy - u};
    Point c = way < 2 ? (Point){cx + u, cy + s * u / 2} : (Point){cx + s * u / 2, cy + u};
    Polygon(id, (Point[]){a, b, c}, 3);
  }
  MoveToEx(id, pos.x, pos.y, NULL);
  SelectObject(id, old_pen);
  SelectObject(id, old_brush);
  DeleteObject(pen);
  DeleteObject(brush);
  if (state & 0x2000) *r = in;
  return 1;
}
