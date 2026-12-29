// SPDX-License-Identifier: MIT
// Regions from polygons and rounded rectangles, and their use as a clip, for
// the GDI objects of both widths. The including file has region_bands.h and
// supplies SHAPE(name, bytes) for an exported function, and REGION_TAKES, which
// hands a list of disjoint pieces to a region.

// Collects horizontal spans from top to bottom and joins equal rows.
typedef struct {
  Rect *parts;
  int n, cap, row, previous;
} Spans;
static int span_add(Spans *s, int left, int y, int right) {
  if (left >= right) return 1;
  if (s->n > s->row && s->parts[s->n - 1].right >= left) {
    s->parts[s->n - 1].right = max_i(s->parts[s->n - 1].right, right);
    return 1;
  }
  if (s->n == s->cap) {
    int cap = s->cap ? s->cap * 2 : 64;
    if (cap > 2048) return 0;
    Rect *more = band_alloc((size_t)cap * sizeof(Rect));
    if (!more) return 0;
    for (int i = 0; i < s->n; ++i) more[i] = s->parts[i];
    if (s->parts) band_free(s->parts);
    s->parts = more;
    s->cap = cap;
  }
  s->parts[s->n++] = (Rect){left, y, right, y + 1};
  return 1;
}
static void span_row(Spans *s) {
  int count = s->n - s->row, same = count && count == s->row - s->previous;
  for (int i = 0; same && i < count; ++i) {
    const Rect *a = s->parts + s->previous + i, *b = s->parts + s->row + i;
    same = a->left == b->left && a->right == b->right && a->bottom == b->top;
  }
  if (same) {
    for (int i = 0; i < count; ++i) ++s->parts[s->previous + i].bottom;
    s->n = s->row;
  } else s->previous = s->row;
  s->row = s->n;
}
static Handle span_region(Spans *s, int ok) {
  Handle id = ok ? CreateRectRgn(0, 0, 0, 0) : 0;
  if (id && s->n) {
    Rect box = band_bounds(s->parts, (unsigned)s->n);
    SetRectRgn(id, box.left, box.top, box.right, box.bottom);
    if (s->n > 1) {
      REGION_TAKES(id, s->parts, (unsigned)s->n);
      s->parts = NULL;
    }
  }
  if (s->parts) band_free(s->parts);
  if (!id) SetLastError(8);
  return id;
}
Handle SHAPE(CreatePolygonRgn, 12)(const Point *p, int n, int mode) {
  if (!p || n < 2 || n > 4096 || mode < 1 || mode > 2) {
    SetLastError(87);
    return 0;
  }
  int top = INT32_MAX, bottom = INT32_MIN;
  for (int i = 0; i < n; ++i) {
    if (!region_coord(p[i].x) || !region_coord(p[i].y)) {
      SetLastError(87);
      return 0;
    }
    top = min_i(top, p[i].y);
    bottom = max_i(bottom, p[i].y);
  }
  struct Cross { int x, turn; } *cross = band_alloc((size_t)n * sizeof(*cross));
  Spans s = {0};
  int ok = cross != NULL && bottom - top <= 65536;
  for (int y = top; ok && y < bottom; ++y) {
    int hits = 0, inside = 0;
    for (int i = 0; i < n; ++i) {
      Point a = p[i], b = p[(i + 1) % n];
      int turn = a.y < b.y ? 1 : -1;
      if (turn < 0) { Point t = a; a = b; b = t; }
      if (y < a.y || y >= b.y) continue;
      // GDI samples at whole coordinates; the crossing is rounded up, so the
      // left edge belongs to the region and the right edge does not.
      int64_t den = (int64_t)b.y - a.y, num = ((int64_t)y - a.y) * ((int64_t)b.x - a.x);
      // The estimate is corrected in whole numbers. 32-bit code has no
      // division of 64-bit ones.
      int64_t step = (int)((double)num / (double)den);
      while (step * den < num) ++step;
      while ((step - 1) * den >= num) --step;
      int x = (int)(a.x + step);
      int at = hits++;
      for (; at && cross[at - 1].x > x; --at) cross[at] = cross[at - 1];
      cross[at].x = x;
      cross[at].turn = turn;
    }
    for (int i = 0; ok && i + 1 < hits; ++i) {
      inside = mode == 2 ? inside + cross[i].turn : !inside;
      if (inside) ok = span_add(&s, cross[i].x, y, cross[i + 1].x);
    }
    span_row(&s);
  }
  if (cross) band_free(cross);
  return span_region(&s, ok);
}
Handle SHAPE(CreateRoundRectRgn, 24)(int left, int top, int right, int bottom, int w, int h) {
  int l = min_i(left, right), r = max_i(left, right), t = min_i(top, bottom), b = max_i(top, bottom);
  // The right and bottom edges are exclusive once more, as documented for
  // the ellipse and rounded forms.
  --r, --b;
  if (w < 0) w = -w;
  if (h < 0) h = -h;
  w = min_i(w, r - l);
  h = min_i(h, b - t);
  if (w <= 1 || h <= 1) return CreateRectRgn(l, t, r, b);
  Spans s = {0};
  int ok = b - t <= 65536;
  for (int y = t; ok && y < b; ++y) {
    int edge = min_i(y - t, b - 1 - y), inset = 0;
    if (2 * edge < h) {
      // Distance of the row centre from the ellipse centre, in half pixels.
      int64_t dy = h - 2 * edge - 1;
      while (inset < w / 2) {
        int64_t dx = w - 2 * inset - 1;
        if (dx * dx * h * h + dy * dy * w * w <= (int64_t)w * w * h * h) break;
        ++inset;
      }
    }
    ok = span_add(&s, l + inset, y, r - inset);
    span_row(&s);
  }
  return span_region(&s, ok);
}
// Like SelectClipRgn, a result of several pieces clips to its bounds.
int SHAPE(ExtSelectClipRgn, 12)(Handle id, Handle rgn, int mode) {
  if (mode < 1 || mode > 5 || (!rgn && mode != 5)) {
    SetLastError(87);
    return 0;
  }
  if (mode == 5) return SelectClipRgn(id, rgn);
  // Without a clip there is no limit. The device still bounds the result.
  Handle clip = CreateRectRgn(-0x3ffffff, -0x3ffffff, 0x3ffffff, 0x3ffffff);
  if (!clip) return 0;
  int kind = 0;
  if (GetClipRgn(id, clip) >= 0 && CombineRgn(clip, clip, rgn, mode)) kind = SelectClipRgn(id, clip);
  DeleteObject(clip);
  return kind;
}
