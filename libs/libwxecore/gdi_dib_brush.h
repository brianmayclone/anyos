// SPDX-License-Identifier: MIT
// Brushes from a packed bitmap: the header, its colors and the rows.
#pragma once
EXPORT Handle CreateDIBPatternBrushPt(const void *packed, unsigned usage) {
  const Header *h = packed;
  unsigned colors = 0;
  if (!h || h->size < 40 || h->size > 124 || h->width <= 0 || h->width > MAX_EDGE || !h->height || h->height > MAX_EDGE ||
      h->height < -MAX_EDGE || (h->compression && !(h->compression == 3 && h->depth == 32)) || usage ||
      (h->depth != 1 && h->depth != 4 && h->depth != 8 && h->depth != 24 && h->depth != 32)) {
    SetLastError(87);
    return 0;
  }
  const Color *table = (const Color *)((const uint8_t *)packed + h->size);
  if (h->depth <= 8) {
    unsigned used = ((const unsigned *)packed)[8];
    colors = used && used < 1u << h->depth ? used : 1u << h->depth;
  }
  const uint8_t *bits = (const uint8_t *)(table + colors + (h->compression && h->size == 40 ? 3 : 0));
  int stride = (h->width * h->depth + 31) / 32 * 4, height = h->height < 0 ? -h->height : h->height;
  Object *brush = make(BRUSH);
  if (!brush) return 0;
  if (!allocate(&brush->image, h->width, height, 0)) {
    brush->kind = NONE;
    SetLastError(8);
    return 0;
  }
  for (int y = 0; y < height; ++y) {
    const uint8_t *line = bits + (size_t)stride * (size_t)(h->height < 0 ? y : height - 1 - y);
    Color *to = row(&brush->image, y);
    for (int x = 0; x < h->width; ++x) {
      if (h->depth >= 24) {
        const uint8_t *p = line + x * (h->depth / 8);
        to[x] = p[0] | p[1] << 8 | p[2] << 16;
      } else {
        unsigned place = (unsigned)x * h->depth, i = line[place / 8] >> (8 - h->depth - place % 8) & ((1u << h->depth) - 1);
        to[x] = i < colors ? table[i] & 0xffffff : 0;
      }
    }
  }
  brush->pattern_source = brush->id;
  return brush->id;
}
