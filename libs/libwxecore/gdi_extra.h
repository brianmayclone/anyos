// SPDX-License-Identifier: MIT
// Region construction, scrolling and small GDI helpers of the PE32+ profile.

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
    Rect *more = HeapAlloc(GetProcessHeap(), 0, (size_t)cap * sizeof(Rect));
    if (!more) return 0;
    for (int i = 0; i < s->n; ++i) more[i] = s->parts[i];
    if (s->parts) HeapFree(GetProcessHeap(), 0, s->parts);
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
    Rect box = s->parts[0];
    for (int i = 1; i < s->n; ++i) {
      box.left = min_i(box.left, s->parts[i].left);
      box.right = max_i(box.right, s->parts[i].right);
      box.bottom = max_i(box.bottom, s->parts[i].bottom);
    }
    SetRectRgn(id, box.left, box.top, box.right, box.bottom);
    if (s->n > 1) {
      Object *o = object(id);
      o->parts = s->parts;
      o->part_count = (unsigned)s->n;
      s->parts = NULL;
    }
  }
  if (s->parts) HeapFree(GetProcessHeap(), 0, s->parts);
  if (!id) SetLastError(8);
  return id;
}
EXPORT Handle CreatePolygonRgn(const Point *p, int n, int mode) {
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
  struct Cross { int x, turn; } *cross = HeapAlloc(GetProcessHeap(), 0, (size_t)n * sizeof(*cross));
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
      int x = (int)(a.x + num / den + (num % den > 0));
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
  if (cross) HeapFree(GetProcessHeap(), 0, cross);
  return span_region(&s, ok);
}
EXPORT Handle CreateRoundRectRgn(int left, int top, int right, int bottom, int w, int h) {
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
EXPORT int InvertRgn(Handle id, Handle rgn) {
  unsigned n;
  const Rect *parts = wxe_region_parts(rgn, &n);
  if (!parts || !context(id)) return 0;
  for (unsigned i = 0; i < n; ++i) InvertRect(id, parts + i);
  return 1;
}
// Clips are rectangles. An exclusion is exact while it cuts a full side.
// A hole in the middle would need a complex clip, so it keeps the old one.
EXPORT int ExcludeClipRect(Handle id, int left, int top, int right, int bottom) {
  Context *dc = context(id);
  Rect clip;
  if (!dc) {
    SetLastError(6);
    return 0;
  }
  int kind = GetClipBox(id, &clip);
  if (kind != 2) return kind;
  Rect cut = restrict_bounds((Rect){min_i(left, right), min_i(top, bottom), max_i(left, right), max_i(top, bottom)}, clip);
  if (cut.left >= cut.right || cut.top >= cut.bottom) return kind;
  int wide = cut.left <= clip.left && cut.right >= clip.right, high = cut.top <= clip.top && cut.bottom >= clip.bottom;
  if (wide && cut.top <= clip.top) clip.top = cut.bottom;
  else if (wide && cut.bottom >= clip.bottom) clip.bottom = cut.top;
  else if (high && cut.left <= clip.left) clip.left = cut.right;
  else if (high && cut.right >= clip.right) clip.right = cut.left;
  else {
    RECORD_STATE(dc, 29, left, top, right, bottom);
    // Fills leave the piece out. One hole at a time, the first one stays.
    if (!dc->hole.set && map_bounds(dc, &cut, 0)) dc->hole = (ClipHole){cut, 1};
    return 3; // COMPLEXREGION
  }
  return IntersectClipRect(id, clip.left, clip.top, clip.right, clip.bottom);
}
// Like SelectClipRgn, a result of several pieces clips to its bounds.
EXPORT int ExtSelectClipRgn(Handle id, Handle rgn, int mode) {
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
EXPORT int ExcludeUpdateRgn(Handle id, Handle hwnd) {
  Rect r;
  if (!GetUpdateRect(hwnd, &r, 0)) return GetClipBox(id, &r);
  return ExcludeClipRect(id, r.left, r.top, r.right, r.bottom);
}
EXPORT Handle CreateICW(const uint16_t *driver, const uint16_t *device, const uint16_t *output, const void *mode) {
  return CreateDCW(driver, device, output, mode); // an information context accepts fewer calls
}
#ifndef WXE_HOST_TEST
EXPORT Handle CreateFontA(int height, int width, int escapement, int orientation, int weight, unsigned italic,
                          unsigned underline, unsigned strike, unsigned charset, unsigned out, unsigned clip,
                          unsigned quality, unsigned pitch, const char *face) {
  uint16_t name[32] = {0};
  if (face && !MultiByteToWideChar(0, 0, face, -1, name, 32)) name[31] = 0;
  return CreateFontW(height, width, escapement, orientation, weight, italic, underline, strike, charset, out, clip,
                     quality, pitch, face ? name : NULL);
}
#endif
EXPORT int ScaleViewportExtEx(Handle id, int xn, int xd, int yn, int yd, Point *old) {
  Point e;
  if (!xd || !yd || !GetViewportExtEx(id, &e)) return 0;
  if (old) *old = e;
  return SetViewportExtEx(id, (int)((int64_t)e.x * xn / xd), (int)((int64_t)e.y * yn / yd), NULL);
}
EXPORT unsigned GetNearestPaletteIndex(Handle palette, Color value) {
  Color entries[256];
  unsigned n = GetPaletteEntries(palette, 0, 256, entries), best = UINT32_MAX, index = 0;
  if (!n) return UINT32_MAX; // CLR_INVALID
  for (unsigned i = 0; i < n && best; ++i) {
    unsigned sum = 0;
    for (int shift = 0; shift < 24; shift += 8) {
      int d = (int)((entries[i] >> shift) & 255) - (int)((value >> shift) & 255);
      sum += (unsigned)(d * d);
    }
    if (sum < best) best = sum, index = i;
  }
  return index;
}

// ---- Scrolling. The exposed area is what the moved pixels do not cover.
static Handle scroll_pixels(Handle dc, int dx, int dy, const Rect *scroll, const Rect *clip, Rect *exposed) {
  Rect box;
  *exposed = (Rect){0};
  if (GetClipBox(dc, &box) < 2) return CreateRectRgn(0, 0, 0, 0);
  if (clip) box = restrict_bounds(box, *clip);
  Rect area = scroll ? restrict_bounds(*scroll, clip ? *clip : box) : box;
  Rect from = restrict_bounds(area, box);
  Rect to = restrict_bounds((Rect){from.left + dx, from.top + dy, from.right + dx, from.bottom + dy}, box);
  int moved = to.left < to.right && to.top < to.bottom;
  if (moved) BitBlt(dc, to.left, to.top, to.right - to.left, to.bottom - to.top, dc, to.left - dx, to.top - dy, SRCCOPY);
  Handle all = CreateRectRgnIndirect(&from), kept = moved ? CreateRectRgnIndirect(&to) : 0;
  if (all && kept) CombineRgn(all, all, kept, 4); // RGN_DIFF
  if (kept) DeleteObject(kept);
  if (all) GetRgnBox(all, exposed);
  return all;
}
EXPORT int ScrollDC(Handle dc, int dx, int dy, const Rect *scroll, const Rect *clip, Handle rgn, Rect *update) {
  Rect exposed;
  if (!context(dc)) return 0;
  Handle all = scroll_pixels(dc, dx, dy, scroll, clip, &exposed);
  if (!all) return 0;
  if (rgn) CombineRgn(rgn, all, 0, 5);
  if (update) *update = exposed;
  DeleteObject(all);
  return 1;
}
#ifndef WXE_HOST_TEST
IMPORT Handle WxeRelatedWindow(Handle, unsigned);
int InvalidateRect(Handle, const Rect *, int);
IMPORT int ClientToScreen(Handle, Point *);
IMPORT int GetWindowRect(Handle, Rect *);
EXPORT int SetWindowPos(Handle, Handle, int, int, int, int, unsigned);
EXPORT int ScrollWindowEx(Handle hwnd, int dx, int dy, const Rect *scroll, const Rect *clip, Handle rgn, Rect *update,
                          unsigned flags) {
  Rect exposed;
  Handle dc = GetDC(hwnd);
  if (!dc) return 0;
  // A pending update moves along with the pixels it belongs to.
  Rect pending;
  int stale = GetUpdateRect(hwnd, &pending, 0);
  Handle all = scroll_pixels(dc, dx, dy, scroll, clip, &exposed);
  ReleaseDC(hwnd, dc);
  if (!all) return 0;
  if (flags & 1) { // SW_SCROLLCHILDREN
    Point origin = {0, 0};
    ClientToScreen(hwnd, &origin);
    for (Handle child = WxeRelatedWindow(hwnd, 5), next; child; child = next) {
      Rect r;
      next = WxeRelatedWindow(child, 2);
      if (!GetWindowRect(child, &r)) continue;
      r = (Rect){r.left - origin.x, r.top - origin.y, r.right - origin.x, r.bottom - origin.y};
      if (scroll) {
        Rect hit = restrict_bounds(r, *scroll);
        if (hit.left >= hit.right || hit.top >= hit.bottom) continue;
      }
      SetWindowPos(child, 0, r.left + dx, r.top + dy, 0, 0, 0x15); // no size, z-order or activation
    }
  }
  if (rgn) CombineRgn(rgn, all, 0, 5);
  if (update) *update = exposed;
  int kind = GetRgnBox(all, &exposed);
  if ((flags & 2) && kind > 1) { // SW_INVALIDATE
    unsigned n;
    const Rect *parts = wxe_region_parts(all, &n);
    for (unsigned i = 0; parts && i < n; ++i) InvalidateRect(hwnd, parts + i, !!(flags & 4));
    if (stale) {
      Rect moved = {pending.left + dx, pending.top + dy, pending.right + dx, pending.bottom + dy};
      InvalidateRect(hwnd, &moved, 0);
    }
  }
  DeleteObject(all);
  return kind;
}
EXPORT int ScrollWindow(Handle hwnd, int dx, int dy, const Rect *scroll, const Rect *clip) {
  return ScrollWindowEx(hwnd, dx, dy, scroll, clip, 0, NULL, 2 | 4 | (scroll ? 0 : 1)) != 0;
}
EXPORT int InvalidateRgn(Handle hwnd, Handle rgn, int erase) {
  unsigned n;
  if (!rgn) return InvalidateRect(hwnd, NULL, erase);
  const Rect *parts = wxe_region_parts(rgn, &n);
  if (!parts) return 0;
  for (unsigned i = 0; i < n; ++i) InvalidateRect(hwnd, parts + i, erase);
  return 1;
}
EXPORT int ValidateRgn(Handle hwnd, Handle rgn) {
  unsigned n;
  if (!rgn) return ValidateRect(hwnd, NULL);
  const Rect *parts = wxe_region_parts(rgn, &n);
  if (!parts) return 0;
  for (unsigned i = 0; i < n; ++i) ValidateRect(hwnd, (const int *)(parts + i));
  return 1;
}
EXPORT Handle GetDCEx(Handle hwnd, Handle rgn, unsigned flags) {
  Handle dc = flags & 1 ? GetWindowDC(hwnd) : GetDC(hwnd); // DCX_WINDOW
  Rect r;
  if (!dc || !rgn || !(flags & 0xc0) || GetRgnBox(rgn, &r) < 2) return dc;
  if (flags & 0x80) IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
  else ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom);
  return dc;
}
#endif
