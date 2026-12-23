// SPDX-License-Identifier: MIT
// Set operations on regions, for the GDI objects of both widths. The
// including file supplies band_alloc and band_free.
// Sweep the disjoint pieces one horizontal band at a time. The result is a new
// list, because either source may also be the destination. NULL without memory
// or with too many pieces.
static Rect *combine_bands(const Rect *const src[2], const unsigned count[2], int mode, unsigned *total) {
  unsigned n = 0, cap = 16;
  Rect *out = band_alloc(cap * sizeof(Rect));
  if (!out) return NULL;
  if (mode == 5) { // RGN_COPY
    if (count[0] > cap) {
      band_free(out);
      if (!(out = band_alloc(count[0] * sizeof(Rect)))) return NULL;
    }
    for (n = 0; n < count[0]; ++n) out[n] = src[0][n];
    *total = n;
    return out;
  }
  // Each bit selects an input membership pair (neither, A, B, both).
  static const unsigned masks[] = {0, 8, 14, 6, 2};
  const int end = 0x4000000;
  int y = -end;
  unsigned previous = 0;
  while (y < end) {
    int bottom = end, x = end;
    for (unsigned k = 0; k < 2; ++k)
      for (unsigned i = 0; i < count[k]; ++i) {
        const Rect *r = src[k] + i;
        if (y < r->top) bottom = min_i(bottom, r->top);
        else if (y < r->bottom) {
          bottom = min_i(bottom, r->bottom);
          x = min_i(x, r->left);
        }
      }
    unsigned start = n;
    while (x < end) {
      unsigned inside = 0;
      int right = end;
      for (unsigned k = 0; k < 2; ++k)
        for (unsigned i = 0; i < count[k]; ++i) {
          const Rect *r = src[k] + i;
          if (r->top > y || r->bottom <= y) continue;
          if (x < r->left) right = min_i(right, r->left);
          else if (x < r->right) {
            right = min_i(right, r->right);
            inside |= 1u << k;
          }
        }
      if (masks[mode] & (1u << inside)) {
        if (n > start && out[n - 1].right == x) out[n - 1].right = right;
        else {
          if (n == cap) {
            if (cap == 2048) goto limit;
            cap = min_i(2048, cap * 2);
            Rect *more = band_alloc(cap * sizeof(Rect));
            if (!more) goto limit;
            for (unsigned j = 0; j < n; ++j) more[j] = out[j];
            band_free(out);
            out = more;
          }
          out[n++] = (Rect){x, y, right, bottom};
        }
      }
      x = right;
    }
    unsigned matched = 0;
    if (start - previous == n - start)
      while (matched < n - start &&
             out[previous + matched].left == out[start + matched].left &&
             out[previous + matched].right == out[start + matched].right)
        ++matched;
    if (matched && matched == n - start) {
      for (unsigned i = previous; i < start; ++i) out[i].bottom = bottom;
      n = start;
    } else previous = start;
    y = bottom;
  }
  *total = n;
  return out;
limit:
  band_free(out);
  return NULL;
}
static Rect band_bounds(const Rect *parts, unsigned n) {
  Rect box = n ? parts[0] : (Rect){0};
  for (unsigned i = 1; i < n; ++i) {
    box.left = min_i(box.left, parts[i].left);
    box.top = min_i(box.top, parts[i].top);
    box.right = max_i(box.right, parts[i].right);
    box.bottom = max_i(box.bottom, parts[i].bottom);
  }
  return box;
}
