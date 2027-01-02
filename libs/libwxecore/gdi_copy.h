// SPDX-License-Identifier: MIT
// PE64 bitmap copies and alpha blending, included by gdi.c.
static Color blend(Color source, Color dest, unsigned alpha, unsigned premult) {
  unsigned coverage = premult ? ((source >> 24) * alpha + 127) / 255 : alpha;
  unsigned result = 0;
  for (int bit = 0; bit < 32; bit += 8) { // the alpha of the target as well
    unsigned a = (source >> bit) & 255, b = (dest >> bit) & 255;
    unsigned c = (a * alpha + b * (255 - coverage) + 127) / 255;
    result |= (c > 255 ? 255 : c) << bit;
  }
  return result;
}
static int paint_row(const Surface *, Rect, int, uint64_t *);
// A cut applies to the destination only. Keep the source sampling origin
// and the snapshot of overlapping copies shared across both sides.
static int copy_cut_row(const Context *d, int y) {
  return d->hole.set && d->hole.cut.top <= y && y < d->hole.cut.bottom;
}
// Clip in destination space. Keep the original transform so a partially
// visible stretch has exactly the same sampling origin as an unclipped one.
static int copy(Handle id, int dx, int dy, int dw, int dh, Handle src, int sx,
                int sy, int sw, int sh, int alpha, int premult) {
    GFX_COUNT(GS_GDI_COPY);
  Context *d = context(id);
  RECORD(d, wxe_meta_blit(m, id, alpha >= 0, (const int[]){dx, dy, dw, dh}, src, (const int[]){sx, sy, sw, sh}, alpha >= 0 ? (unsigned)alpha << 16 | (premult ? 1u << 24 : 0) : SRCCOPY));
  Context *s = context(src);
  Image *target = image(d), *source = image(s);
  if (!source || dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0 ||
      !limited(dx) || !limited(dy) || !limited(sx) || !limited(sy) ||
      !limited(dw) || !limited(dh) || !limited(sw) || !limited(sh))
    return 0;
  if (!d) return draws_nothing(id);
  if (!map_xy(d, &dx, &dy, 0) || !map_xy(s, &sx, &sy, 0) ||
      !map_length(&dw, d->world.xx, d->window_ext.x, d->viewport_ext.x) ||
      !map_length(&dh, d->world.yy, d->window_ext.y, d->viewport_ext.y) ||
      !map_length(&sw, s->world.xx, s->window_ext.x, s->viewport_ext.x) ||
      !map_length(&sh, s->world.yy, s->window_ext.y, s->viewport_ext.y) ||
      !limited(dx) || !limited(dy) || !limited(sx) || !limited(sy) ||
      !limited(dw) || !limited(dh) || !limited(sw) || !limited(sh) ||
      dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0)
    return 0;
  int src_mono = s->selected[BITMAP]->monochrome;
  int dst_mono = d->selected[BITMAP]->monochrome;
  if (alpha >= 0 && (src_mono || dst_mono))
    return 0;
  if (!target) return draws_nothing(id);
  if (beyond(d, target, dx + dw, dy + dh)) fit_kept_dc(d->id);
  // fit_kept_dc may resize the surface and takes this same lock.
  Surface *slot = d->window ? lock_surface(id) : NULL;
  if (d->window && !slot) return 0;
  Rect clip = dc_bounds(d, image_bounds(target));
  int x0 = max_i(clip.left, dx), x1 = min_i(clip.right, dx + dw);
  int y0 = max_i(clip.top, dy), y1 = min_i(clip.bottom, dy + dh);
  if (x1 <= x0 || y1 <= y0) {
    if (slot) unlock_surface(slot);
    return 1;
  }
  Image temp = {0};
  if (target == source) {
    // A self-blit can cover pixels we have not read yet.
    if (!allocate(&temp, source->w, source->h, source->bottom_up)) {
      if (slot) unlock_surface(slot);
      return 0;
    }
    for (int p = 0; p < source->w * source->h; p++)
      temp.bits[p] = source->bits[p];
    source = &temp;
  }
  uint64_t coverage[MAX_EDGE / 64];
  int partial = slot && d->painting && slot->paint_count;
  int next = y0;
  for (int y = y0; y < y1; y++) {
    if (partial && y == next)
      next = paint_row(slot, (Rect){x0, y0, x1, y1}, y, coverage);
    int v = sy + (int)((int64_t)(y - dy) * sh / dh);
    if ((unsigned)v >= (unsigned)source->h)
      continue;
    Color *to = row(target, y), *from = row(source, v);
    int cut = copy_cut_row(d, y);
    if (!cut && !partial && alpha < 0 && sw == dw && src_mono == dst_mono) {
      int end = min_i(x1, dx + source->w - sx);
      for (int x = max_i(x0, dx - sx); x < end; x++)
        to[x] = from[x - dx + sx];
    } else {
      for (int x = x0; x < x1; x++) {
        if (cut && d->hole.cut.left <= x && x < d->hole.cut.right) continue;
        if (partial && !(coverage[x / 64] & ((uint64_t)1 << (x & 63)))) continue;
        int u = sx + (int)((int64_t)(x - dx) * sw / dw);
        if ((unsigned)u >= (unsigned)source->w)
          continue;
        Color sample = from[u];
        if (src_mono && !dst_mono)
          sample = sample ? d->background : d->text;
        if (!src_mono && dst_mono)
          sample = (sample & 0xffffff) == s->background ? 0xffffff : 0;
        to[x] = alpha < 0 ? sample : blend(sample, to[x], (unsigned)alpha, premult);
      }
    }
  }
  if (slot) unlock_surface(slot);
  release(&temp);
  changed(d);
  return 1;
}
