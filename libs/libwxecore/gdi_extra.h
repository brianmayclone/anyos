// SPDX-License-Identifier: MIT
// Region construction, scrolling and small GDI helpers of the PE32+ profile.

#define SHAPE(name, bytes) __declspec(dllexport) name
#define REGION_TAKES(id, list, n) (object(id)->parts = (list), object(id)->part_count = (n))
#include "region_shapes.h"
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
