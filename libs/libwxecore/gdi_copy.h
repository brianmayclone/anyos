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
EXPORT int StretchDIBits(Handle dc, int dx, int dy, int dw, int dh,
                         int sx, int sy, int sw, int sh, const void *bits,
                         const Header *h, unsigned usage, unsigned op) {
  Context *d = context(dc);
  if (d && bits && !usage && indexed(h)) {
    Header wide;
    void *rows = expand_rows(h, bits, h->height < 0 ? -h->height : h->height, &wide);
    int done = rows ? StretchDIBits(dc, dx, dy, dw, dh, sx, sy, sw, sh, rows, &wide, usage, op) : 0;
    if (rows)
      HeapFree(GetProcessHeap(), 0, rows);
    return done;
  }
  if (d && bits && !usage && valid_dib(h))
    RECORD(d, wxe_meta_dib(m, dc, (const int[]){dx, dy, dw, dh}, (const int[]){sx, sy, sw, sh}, bits, h, usage, op));
  Image *target = image(d);
  if (!target || !bits || usage || op != SRCCOPY || !valid_dib(h) ||
      sx < 0 || sy < 0 || sw <= 0 || sh <= 0 ||
      !limited(dx) || !limited(dy) || !limited(dw) || !limited(dh) ||
      dw <= 0 || dh <= 0)
    return 0;
  int height = h->height < 0 ? -h->height : h->height;
  if (sw > h->width - sx || sh > height - sy ||
      !map_xy(d, &dx, &dy, 0) ||
      !map_length(&dw, d->world.xx, d->window_ext.x, d->viewport_ext.x) ||
      !map_length(&dh, d->world.yy, d->window_ext.y, d->viewport_ext.y) ||
      !limited(dx) || !limited(dy) || !limited(dw) || !limited(dh) ||
      dw <= 0 || dh <= 0)
    return 0;
  if (beyond(d, target, dx + dw, dy + dh)) fit_kept_dc(d->id);
  Surface *slot = d->window ? lock_surface(dc) : NULL;
  if (d->window && !slot) return 0;
  Rect clip = dc_bounds(d, image_bounds(target));
  int x0 = max_i(clip.left, dx), x1 = min_i(clip.right, dx + dw);
  int y0 = max_i(clip.top, dy), y1 = min_i(clip.bottom, dy + dh);
  if (x1 <= x0 || y1 <= y0) {
    if (slot) unlock_surface(slot);
    return 0;
  }
  uint64_t coverage[MAX_EDGE / 64];
  int partial = slot && d->painting && slot->paint_count;
  int next = y0;
  // Sample padded source rows directly unless scaling into the same DIB.
  int n = h->depth / 8, stride = (h->width * n + 3) & ~3;
  // Packed BGRA already matches the color DC. Preserve the high byte
  // and use the clipped source origin for unscaled presentation.
  int direct = !partial && n == 4 && dw == sw && dh == sh && !d->selected[BITMAP]->monochrome;
  uint8_t *snapshot = NULL;
  if (bits == target->bits && n == 4 && (dw != sw || dh != sh)) {
    snapshot = HeapAlloc(GetProcessHeap(), 0, (size_t)sw * sh * 4);
    if (!snapshot) {
      if (slot) unlock_surface(slot);
      SetLastError(8);
      return 0;
    }
    snapshot_dib_rect(snapshot, bits, stride, sx, sy, sw, sh);
    bits = snapshot;
    stride = sw * 4;
    sx = sy = 0;
  }
  // For a selected DIB section, read each source row before overwriting it.
  // A bottom-up source measures sy from the bottom of the bitmap.
  int source_top = h->height < 0 ? sy : height - sy - sh;
  int reverse = direct && bits == target->bits && h->width == target->w &&
                height == target->h && (h->height > 0) == target->bottom_up && dy > source_top;
  for (int i = 0; i < y1 - y0; ++i) {
    int y = reverse ? y1 - 1 - i : y0 + i;
    if (partial && y == next)
      next = paint_row(slot, (Rect){x0, y0, x1, y1}, y, coverage);
    int v = direct ? y - dy : (int)((int64_t)(y - dy) * sh / dh);
    int src_y = sy + (h->height < 0 ? v : sh - 1 - v);
    const uint8_t *line = (const uint8_t *)bits + src_y * stride;
    Color *out = row(target, y);
    if (direct) {
      copy_dib_row(&d->hole, y, x0, x1, out + x0, line + (sx + x0 - dx) * 4);
      continue;
    }
    int cut = copy_cut_row(d, y);
    for (int x = x0; x < x1; x++) {
      if (cut && d->hole.cut.left <= x && x < d->hole.cut.right) continue;
      if (partial && !(coverage[x / 64] & ((uint64_t)1 << (x & 63)))) continue;
      int u = sx + (int)((int64_t)(x - dx) * sw / dw);
      const uint8_t *p = line + u * n;
      Color sample = p[0] | p[1] << 8 | p[2] << 16 | (n == 4 ? (Color)p[3] << 24 : 0);
      if (d->selected[BITMAP]->monochrome)
        sample = (sample & 0xffffff) == 0xffffff ? 0xffffff : 0;
      out[x] = sample;
    }
  }
  if (snapshot) HeapFree(GetProcessHeap(), 0, snapshot);
  if (slot) unlock_surface(slot);
  changed(d);
  return sh;
}
