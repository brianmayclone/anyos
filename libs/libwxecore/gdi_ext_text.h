// SPDX-License-Identifier: MIT
// Extended text uses the same fixed face, origin mapping and DC state as
// TextOutW. Explicit advances are logical distances between successive cells.

enum { EXT_OPAQUE = 2, EXT_CLIP = 4, EXT_GLYPH = 16, EXT_PDY = 0x2000 };

static int positioned_run(Handle id, Context *d, int x, int y, unsigned flags,
                          const uint16_t *s, unsigned n, const int *spacing) {
  unsigned align = d->text_align;
  if (align & 1) { x = d->pos.x; y = d->pos.y; }
  int step = flags & EXT_PDY ? 2 : 1;
  int width = 0, height = 0;
  if (spacing) {
    for (unsigned i = 0; i < n; ++i) {
      int dx = spacing[step * i], dy = step == 2 ? spacing[step * i + 1] : 0;
      if (!limited(dx) || !limited(dy) || !limited(width + dx) || !limited(height + dy))
        return 0;
      width += dx;
      height += dy;
    }
  }
  if ((align & 6) == 6) x -= width / 2;
  else if (align & 2) x -= width;
  Point start = {x, y};
  d->text_align = align & ~7u;
  int result = 1;
  for (unsigned i = 0; i < n;) {
    uint16_t units[2];
    unsigned count = 1;
    const uint16_t *text = s + i;
    if (flags & EXT_GLYPH) {
      count = wxe_glyph_text(id, s[i], units);
      text = units;
    } else if (s[i] >= 0xd800 && s[i] <= 0xdbff && i + 1 < n &&
               s[i + 1] >= 0xdc00 && s[i + 1] <= 0xdfff) {
      count = 2;
    }
    if (!count || !TextOutW(id, x, y, text, count)) {
      result = 0;
      break;
    }
    unsigned next = i + (flags & EXT_GLYPH ? 1 : count);
    while (i < next) {
      x += spacing[step * i];
      if (step == 2) y += spacing[step * i + 1];
      ++i;
    }
  }
  d->text_align = align;
  if (result && (align & 1) && (align & 6) != 6)
    d->pos = (align & 2) ? start : (Point){x, y};
  return result;
}

EXPORT int ExtTextOutW(Handle id, int x, int y, unsigned flags, const Rect *rect,
                       const uint16_t *s, unsigned n, const int *spacing) {
    GFX_COUNT(GS_GDI_EXT);
  Context *d = context(id);
  if (!d || n > 8192 || (!s && n) || !limited(x) || !limited(y) ||
      (flags & ~(EXT_OPAQUE | EXT_CLIP | EXT_GLYPH | EXT_PDY | 0x1000)))
    return 0;
  RECORD(d, record_text(d, x, y, flags, flags & (EXT_OPAQUE | EXT_CLIP) ? rect : NULL, s, n, spacing));
  Rect clip = {0};
  if (flags & (EXT_OPAQUE | EXT_CLIP)) {
    Image *im = image(d);
    if (!im || !rect) return 0;
    clip = *rect;
    if (!map_bounds(d, &clip, 0)) return 0;
    clip = restrict_bounds(clip, dc_bounds(d, image_bounds(im)));
    if ((flags & EXT_OPAQUE) && clip.left < clip.right && clip.top < clip.bottom) {
      fill(im, clip.left, clip.top, clip.right, clip.bottom, d->background);
      changed(d);
    }
  }
  if (!n) return 1;
  int clipped = d->clipped;
  Rect previous = d->app_clip;
  if (flags & EXT_CLIP) {
    d->app_clip = clip;
    d->clipped = 1;
  }
  int result;
  if (spacing) {
    result = positioned_run(id, d, x, y, flags, s, n, spacing);
  } else if (flags & EXT_GLYPH) {
    uint16_t *text = malloc(n * 2 * sizeof *text);
    unsigned len = 0, i = 0;
    if (text) {
      for (; i < n; ++i) {
        unsigned count = wxe_glyph_text(id, s[i], text + len);
        if (!count) break;
        len += count;
      }
    }
    result = i == n && TextOutW(id, x, y, text, len);
    if (text) free(text);
  } else {
    result = TextOutW(id, x, y, s, n);
  }
  d->clipped = clipped;
  d->app_clip = previous;
  return result;
}

EXPORT int ExtTextOutA(Handle id, int x, int y, unsigned flags, const Rect *rect,
                       const char *s, unsigned n, const int *spacing) {
  if (n > 8192) return 0;
  if (flags & EXT_GLYPH) return context(id) != NULL;
  if (!n) return ExtTextOutW(id, x, y, flags, rect, NULL, 0, NULL);
  int count = n;
  uint16_t local[128], *text = ansi_run(s, &count, local);
  if (!text) return 0;
  int result = (!spacing || (unsigned)count == n) &&
               ExtTextOutW(id, x, y, flags, rect, text, count, spacing);
  if (text != local) free(text);
  return result;
}
