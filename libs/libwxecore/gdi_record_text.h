// SPDX-License-Identifier: MIT
// Text of a context that records a metafile, and how the recorder reaches it.
#pragma once
EXPORT int GetTextExtentPoint32W(Handle, const void *, int, Point *);
unsigned wxe_glyph_text(unsigned, uint16_t *);

Handle wxe_dc_record(Handle reference, Recorder *m) {
  Handle id = CreateCompatibleDC(reference);
  if (id) contexts[id % DCS].recorder = m;
  return id;
}
Recorder *wxe_dc_recorder(Handle id) {
  Context *d = &contexts[id % DCS];
  return id && d->id == id ? d->recorder : NULL;
}
int wxe_brush_hatch(Handle id) {
  Object *o = object(id);
  return o && o->kind == BRUSH && o->style == 2 ? o->width : -1;
}

static int record_text(Context *d, int x, int y, unsigned flags, const Rect *rect, const uint16_t *s, unsigned n,
                       const int *spacing) {
  uint16_t local[256], *text = NULL;
  if (flags & 16 && n) { // Glyph numbers mean nothing without the font, so the file gets characters.
    unsigned i = 0;
    text = n <= 256 ? local : malloc((size_t)n * 2);
    for (uint16_t units[2]; text && i < n && wxe_glyph_text(s[i], units) == 1; ++i) text[i] = units[0];
    if (text && i == n) s = text, flags &= ~16u;
  }
  int ok = wxe_meta_text(d->recorder, d->id, x, y, flags, (const int *)rect, s, n, spacing);
  if (ok && d->text_align & 1 && (d->text_align & 6) != 6) {
    int width = 0;
    Point size;
    if (spacing) for (unsigned i = 0; i < n; ++i) width += spacing[flags & 0x2000 ? 2 * i : i];
    else if (n && GetTextExtentPoint32W(d->id, s, (int)n, &size)) width = size.x;
    d->pos.x += d->text_align & 2 ? -width : width;
  }
  if (text && text != local) free(text);
  return ok;
}

// DrawText: lines at line ends, and between words on request
static int record_lines(Context *d, const uint16_t *s, int n, const Rect *r, unsigned flags) {
  enum { CENTER = 1, RIGHT = 2, MIDDLE = 4, BOTTOM = 8, BREAK = 16, SINGLE = 32, NOCLIP = 256, PLAIN = 2048 };
  if (!s || !r || n < -1 || n > 4096) return 0;
  if (n < 0) for (n = 0; n < 4096 && s[n]; ++n) {}
  uint16_t *text = malloc((size_t)n * 2 + 2);
  Point size = {0, 0};
  int count = 0, y = r->top, height, ok = text != NULL, wide = r->right - r->left;
  if (!ok) return 0;
  for (int i = 0; i < n; ++i) {
    if (s[i] == '&' && !(flags & PLAIN) && ++i >= n) break;
    if (s[i] != '\r' && (s[i] != '\n' || !(flags & SINGLE))) text[count++] = s[i];
  }
  GetTextExtentPoint32W(d->id, L"X", 1, &size);
  height = size.y;
  if (flags & SINGLE && flags & (MIDDLE | BOTTOM)) y = flags & BOTTOM ? r->bottom - height : r->top + (r->bottom - r->top - height) / 2;
  unsigned align = d->text_align;
  d->text_align = 0;
  for (int from = 0; ok && from < count; y += height) {
    int end = from, next;
    while (end < count && text[end] != '\n') ++end;
    next = end + 1;
    if (flags & BREAK && !(flags & SINGLE)) {
      while (end > from && GetTextExtentPoint32W(d->id, text + from, end - from, &size) && size.x > wide) {
        int cut = end - 1;
        while (cut > from && text[cut] != ' ') --cut;
        if (cut == from) break; // a word wider than the box stays whole
        end = cut, next = cut + 1;
      }
    }
    if (end > from) {
      GetTextExtentPoint32W(d->id, text + from, end - from, &size);
      int x = flags & CENTER ? r->left + (wide - size.x) / 2 : flags & RIGHT ? r->right - size.x : r->left;
      ok = record_text(d, x, y, flags & NOCLIP ? 0 : 4, r, text + from, (unsigned)(end - from), NULL);
    }
    from = next;
  }
  d->text_align = align;
  free(text);
  return ok ? y - r->top : 0;
}
