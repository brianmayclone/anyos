// SPDX-License-Identifier: MIT
// Polygons, curves and the USER32 frame helpers of the PE32+ surface.
// Curves become device polygons, so brushes, pens and clipping are shared.
#pragma once

#include "gdi_curves.h"

EXPORT Handle CreatePatternBrush(Handle);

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
  o->width = hatch;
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

typedef struct {
  Context *d;
  Image *im;
  Rect clip;
  const Rect *parts;
  unsigned count;
} FillTarget;
static void fill_span(void *to, int l, int r, int y) {
  FillTarget *t = to;
  for (unsigned i = 0; i < (t->count ? t->count : 1); ++i) {
    Rect clip = t->count ? restrict_bounds(t->clip, t->parts[i]) : t->clip;
    if (y >= clip.top && y < clip.bottom)
      brush_fill(t->d, t->im, t->d->selected[BRUSH], clip, l, y, r, y + 1);
  }
}
// Keep the same surface and damage region for the fill and all contours.
static int paint_paths(Context *d, const Point *points, const int *counts, int n, int closed) {
  Image *im = image(d);
  if (!im) return 0;
  Surface *slot = d->window ? lock_surface(d->id) : NULL;
  if (d->window && !slot) return 0;
  Rect clip = dc_bounds(d, image_bounds(im));
  FillTarget target = {d, im, clip, slot ? slot->paint_parts : NULL,
                       slot && d->painting ? slot->paint_count : 0};
  int ok = !closed || d->selected[BRUSH]->style == 5 ||
           scan_polygons(points, counts, n, d->fill_mode == 2, clip,
                         d->hole.set ? &d->hole.cut : NULL, fill_span, &target);
  Object *pen = d->selected[PEN];
  if (ok && pen->style != 5) {
    Color color = dc_color(d, pen);
    for (int k = 0; k < n; points += counts[k++]) {
      int len = counts[k];
      for (int i = 0; i + !closed < len; ++i)
        stroke_clipped(im, clip, &d->hole, points[i], points[(i + 1) % len], pen->style,
                       pen->width, color, d->rop, target.parts, target.count);
    }
  }
  if (slot) unlock_surface(slot);
  if (ok) changed(d);
  else SetLastError(8);
  return ok;
}
static int paint_shape(Context *d, const Point *p, int n) {
  return paint_paths(d, p, &n, 1, 1);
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
  RECORD_STATE(d, 19, mode);
  int old = GetPolyFillMode(id);
  d->fill_mode = mode;
  return old;
}
EXPORT int PolyPolygon(Handle id, const Point *in, const int *counts, int n) {
  Context *d = context(id);
  RECORD(d, wxe_meta_polygons(m, id, (const int *)in, counts, n));
  int64_t total = 0;
  for (int i = 0; counts && i < n; ++i) {
    if (counts[i] < 2) total = 1 << 21;
    total += counts[i];
  }
  Point *p = counts && n > 0 && total <= 1 << 20 ? device_points(d, in, (int)total) : NULL;
  if (!p) return 0;
  int ok = paint_paths(d, p, counts, n, 1);
  HeapFree(GetProcessHeap(), 0, p);
  return ok;
}
EXPORT int Polygon(Handle id, const Point *in, int n) { return PolyPolygon(id, in, &n, 1); }
EXPORT int Polyline(Handle id, const Point *in, int n) {
  Context *d = context(id);
  RECORD(d, wxe_meta_polyline(m, id, (const int *)in, n));
  Point *p = n >= 2 ? device_points(d, in, n) : NULL;
  if (!p) return 0;
  int ok = paint_paths(d, p, &n, 1, 0);
  HeapFree(GetProcessHeap(), 0, p);
  return ok;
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
  RECORD(d, wxe_meta_shape(m, id, 44, (const int[]){l, t, r - 1, b - 1, w, h}, 6, (const int[]){min_i(l, r), min_i(t, b), max_i(l, r), max_i(t, b)}));
  Rect box = {l, t, r, b}, size = {0, 0, w, h}, zero = {0};
  Point p[CIRCLE + 4];
  if (!d || !shape_bounds(d, &box) || !map_bounds(d, &size, 0) || !map_bounds(d, &zero, 0)) return 0;
  return paint_shape(d, p, rounded_points(box, size.right - zero.left, size.bottom - zero.top, p));
}
EXPORT int Ellipse(Handle id, int l, int t, int r, int b) {
  Context *d = context(id);
  RECORD(d, wxe_meta_shape(m, id, 42, (const int[]){l, t, r - 1, b - 1}, 4, (const int[]){min_i(l, r), min_i(t, b), max_i(l, r), max_i(t, b)}));
  Rect box = {l, t, r, b};
  Point p[CIRCLE + 4];
  if (!d || !shape_bounds(d, &box)) return 0;
  return paint_shape(d, p, rounded_points(box, 1 << 20, 1 << 20, p));
}
// kind 0 is an open arc, 1 a chord and 2 a pie. Both radial points select
// the closest step of the circle, and the arc runs counterclockwise.
static int draw_arc(Handle id, Rect box, Point from, Point to, int kind) {
  Context *d = context(id);
  RECORD(d, wxe_meta_shape(m, id, 45 + (unsigned)kind, (const int[]){box.left, box.top, box.right - 1, box.bottom - 1, from.x, from.y, to.x, to.y}, 8,
                           (const int[]){min_i(box.left, box.right), min_i(box.top, box.bottom), max_i(box.left, box.right), max_i(box.top, box.bottom)}));
  Point p[CIRCLE + 2];
  if (!d || !shape_bounds(d, &box) || !map_xy(d, &from.x, &from.y, 0) || !map_xy(d, &to.x, &to.y, 0))
    return 0;
  int n = arc_points(box, from, to, kind == 2, p);
  if (kind) return paint_shape(d, p, n);
  return paint_paths(d, p, &n, 1, 0);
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
static void invert_part(Image *im, Rect box, const Surface *slot) {
  // Use the same union as DSTINVERT so overlapping damage is inverted once.
  uint64_t coverage[MAX_EDGE / 64];
  int partial = slot && slot->paint_count;
  int next = box.top;
  for (int y = box.top; box.left < box.right && y < box.bottom; ++y) {
    if (partial && y == next) next = paint_row(slot, box, y, coverage);
    Color *line = row(im, y);
    for (int x = box.left; x < box.right; ++x)
      if (!partial || (coverage[x / 64] & ((uint64_t)1 << (x & 63)))) line[x] ^= 0xffffff;
  }
}
EXPORT int InvertRect(Handle id, const Rect *r) {
  Context *d = context(id);
  RECORD(d, r ? wxe_meta_blit(m, id, 0, (const int[]){r->left, r->top, r->right - r->left, r->bottom - r->top}, 0, (const int[]){0, 0, 0, 0}, 0x550009) : 0);
  Image *im = image(d);
  if (!im || !r) return 0;
  Rect box = *r;
  if (!map_bounds(d, &box, 0)) return 0;
  Surface *slot = d->window ? lock_surface(id) : NULL;
  if (d->window && !slot) return 0;
  box = restrict_bounds(box, dc_bounds(d, image_bounds(im)));
  ClipWalk walk = {0};
  int clipped = 1;
  while (clip_next(&d->hole, &box, &clipped, &walk))
    invert_part(im, box, d->painting ? slot : NULL);
  if (slot) unlock_surface(slot);
  changed(d);
  return 1;
}
// Alternate pixels are inverted, so a second call removes the rectangle.
EXPORT int DrawFocusRect(Handle id, const Rect *r) {
  Context *d = context(id);
  RECORD(d, r ? wxe_meta_blit(m, id, 0, (const int[]){r->left, r->top, r->right - r->left, r->bottom - r->top}, 0, (const int[]){0, 0, 0, 0}, 0x550009) : 0);
  Image *im = image(d);
  if (!im || !r) return 0;
  Rect box = *r;
  if (!map_bounds(d, &box, 0)) return 0;
  Surface *slot = d->window ? lock_surface(id) : NULL;
  if (d->window && !slot) return 0;
  Rect clip = restrict_bounds(box, dc_bounds(d, image_bounds(im)));
  focus_clipped(im, box, clip, &d->hole, slot ? slot->paint_parts : NULL,
               slot && d->painting ? slot->paint_count : 0);
  if (slot) unlock_surface(slot);
  changed(d);
  return 1;
}

#include "gdi_frames.h"
EXPORT int DrawEdge(Handle id, Rect *r, unsigned edge, unsigned flags) { return draw_edge(id, r, edge, flags); }
EXPORT int DrawFrameControl(Handle id, Rect *r, unsigned type, unsigned state) {
  return draw_frame_control(id, r, type, state);
}
