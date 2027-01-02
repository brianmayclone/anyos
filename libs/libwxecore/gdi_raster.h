// SPDX-License-Identifier: MIT
// Shared PE32 and PE32+ software raster operations. Coordinates are
// bounded by the callers. Source colours are already in target order.
#pragma once
#include <stdint.h>

typedef uint32_t Color;
typedef struct {
  int x, y;
} Point;
typedef struct {
  int left, top, right, bottom;
} Rect;
typedef struct {
  Color *bits;
  int w, h, bottom_up;
} Image;

// Region rectangles are in device coordinates with exclusive right and bottom edges.
static int point_in_parts(const Rect *parts, unsigned count, int x, int y) {
    for (unsigned i = 0; i < count; ++i) {
        const Rect *r = &parts[i];
        if (r->left <= x && x < r->right && r->top <= y && y < r->bottom) return 1;
    }
    return 0;
}

static Color swap_rb(Color v) {
  return ((v & 255) << 16) | (v & 0xFF00) | ((v >> 16) & 255);
}
static int min_i(int a, int b) { return a < b ? a : b; }
static int max_i(int a, int b) { return a > b ? a : b; }
static int limited(int x) { return x >= -65536 && x <= 65536; }
// Programs pass INT_MAX as the right or lower edge for "as much as it takes".
static int far_edge(int x) { return min_i(x, 65536); }

static Color *row(const Image *im, int y) {
  return im->bits + (im->bottom_up ? im->h - y - 1 : y) * im->w;
}
// Keep the pattern anchored to the original outline. Overlapping paint
// rectangles must invert each pixel only once.
static void raster_focus(Image *im, Rect box, Rect clip, const Rect *parts, unsigned count) {
  for (int y = clip.top; y < clip.bottom; ++y) {
    Color *line = row(im, y);
    int edge = y == box.top || y == box.bottom - 1;
    for (int x = clip.left; x < clip.right; ++x)
      if ((edge || x == box.left || x == box.right - 1) && !((x + y) & 1) &&
          (!count || point_in_parts(parts, count, x, y)))
        line[x] ^= 0xffffff;
  }
}
static void fill(Image *im, int l, int t, int r, int b, Color color) {
  l = max_i(l, 0);
  t = max_i(t, 0);
  r = min_i(r, im->w);
  b = min_i(b, im->h);
  for (int y = t; y < b; y++) {
    Color *line = row(im, y);
    for (int x = l; x < r; x++)
      line[x] = color;
  }
}
static Rect image_bounds(const Image *im) {
  return (Rect){0, 0, im->w, im->h};
}
static void fill_clipped(Image *im, Rect clip, int l, int t, int r, int b, Color color) {
  fill(im, max_i(l, clip.left), max_i(t, clip.top),
       min_i(r, clip.right), min_i(b, clip.bottom), color);
}
// Each bit of the mode less one is the result for one pair of pen and surface.
static Color raster_mix(Color pen, Color old, int rop) {
  if (rop == 13)
    return pen;
  const unsigned m = (unsigned)rop - 1;
  Color out = 0;
  if (m & 1) out |= ~pen & ~old;
  if (m & 2) out |= ~pen & old;
  if (m & 4) out |= pen & ~old;
  if (m & 8) out |= pen & old;
  return (old & 0xff000000u) | (out & 0xffffff);
}
// Accumulate the union for a wide pen in small tiles. Each column holds
// 32 rows, so overlapping updates never apply an XOR twice to one stamp.
static void stroke_tile(Image *im, Rect box, const Rect *parts, unsigned count, Color color, int rop) {
  uint32_t columns[128] = {0};
  for (unsigned i = 0; i < count; ++i) {
    int t = max_i(box.top, parts[i].top), b = min_i(box.bottom, parts[i].bottom);
    int l = max_i(box.left, parts[i].left), r = min_i(box.right, parts[i].right);
    if (t >= b || l >= r) continue;
    uint32_t mask = (UINT32_MAX << (t - box.top)) & (UINT32_MAX >> (32 - (b - box.top)));
    for (int x = l; x < r; ++x) columns[x - box.left] |= mask;
  }
  for (int y = box.top; y < box.bottom; ++y) {
    Color *line = row(im, y);
    uint32_t bit = 1u << (y - box.top);
    for (int x = box.left; x < box.right; ++x)
      if (columns[x - box.left] & bit) line[x] = raster_mix(color, line[x], rop);
  }
}
// Clip the coverage, never the geometry. This keeps dash phases, stroke
// endpoints and the four rectangle edges in their original positions.
static void raster_stroke_parts(Image *im, Rect clip, Point a, Point b, int style, int width,
                                Color color, int rop, const Rect *parts, unsigned count) {
  if (style == 5)
    return;
  const int sx = a.x < b.x ? 1 : -1, sy = a.y < b.y ? 1 : -1;
  const int dx = (b.x - a.x) * sx, dy = (a.y - b.y) * sy;
  int error = dx + dy;
  const unsigned pattern[] = {255, 0x3f, 0x55, 0x17, 0x57};
  unsigned i = 0;
  while (a.x != b.x || a.y != b.y) {
    if (pattern[style] & (1u << (i++ & 7))) {
      int l = a.x - width / 2, t = a.y - width / 2;
      int left = max_i(l, clip.left), right = min_i(l + width, clip.right);
      int top = max_i(t, clip.top), bottom = min_i(t + width, clip.bottom);
      if (count && width > 1) {
        for (int y = top; y < bottom; y += 32)
          for (int x = left; x < right; x += 128)
            stroke_tile(im, (Rect){x, y, min_i(x + 128, right), min_i(y + 32, bottom)}, parts, count, color, rop);
      } else {
        for (int y = top; y < bottom; y++) {
          Color *line = row(im, y);
          for (int x = left; x < right; x++)
            if (!count || point_in_parts(parts, count, x, y))
              line[x] = raster_mix(color, line[x], rop);
        }
      }
    }
    int e = 2 * error;
    if (e >= dy) {
      error += dy;
      a.x += sx;
    }
    if (e <= dx) {
      error += dx;
      a.y += sy;
    }
  }
}

static void raster_stroke(Image *im, Rect clip, Point a, Point b, int style, int width, Color color, int rop) {
  raster_stroke_parts(im, clip, a, b, style, width, color, rop, 0, 0);
}

static void raster_rectangle(Image *im, Rect clip, int l, int t, int r, int b, int paint,
                             Color interior, int style, int width, Color outline, int rop,
                             const Rect *parts, unsigned count) {
  // Solid copies are idempotent. Split their clip, keeping the original
  // corners. Other pen operations need the union to avoid repeated XOR.
  int solid = !style && rop == 13 && r - l > 1 && b - t > 1;
  if (paint || solid) {
    for (unsigned i = 0; i < (count ? count : 1); ++i) {
      Rect part = clip;
      if (count) {
        part.left = max_i(clip.left, parts[i].left);
        part.top = max_i(clip.top, parts[i].top);
        part.right = min_i(clip.right, parts[i].right);
        part.bottom = min_i(clip.bottom, parts[i].bottom);
      }
      if (paint) fill_clipped(im, part, l, t, r, b, interior);
      if (!solid) continue;
      int lo = width / 2, hi = width - lo - 1;
      fill_clipped(im, part, l - lo, t - lo, r + hi, t + hi + 1, outline);
      fill_clipped(im, part, l - lo, b - 1 - lo, r + hi, b + hi, outline);
      fill_clipped(im, part, l - lo, t + hi + 1, l + hi + 1, b - 1 - lo, outline);
      fill_clipped(im, part, r - 1 - lo, t + hi + 1, r + hi, b - 1 - lo, outline);
    }
  }
  if (solid || style == 5) return;
  Point corners[] = {{l, t}, {r - 1, t}, {r - 1, b - 1}, {l, b - 1}};
  for (int i = 0; i < 4; i++)
    raster_stroke_parts(im, clip, corners[i], corners[(i + 1) % 4], style, width, outline, rop, parts, count);
}
