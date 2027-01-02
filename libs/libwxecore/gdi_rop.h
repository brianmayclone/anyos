// SPDX-License-Identifier: MIT
// Ternary raster operations. Bits 16 to 23 of the code are the truth table
// over pattern, source and destination, so no operation needs its own loop.
static Color rop3(unsigned table, Color p, Color s, Color d) {
  Color out = 0;
  if (table & 1) out |= ~(p | s | d);
  if (table & 2) out |= ~(p | s) & d;
  if (table & 4) out |= ~(p | d) & s;
  if (table & 8) out |= ~p & s & d;
  if (table & 16) out |= p & ~(s | d);
  if (table & 32) out |= p & ~s & d;
  if (table & 64) out |= p & s & ~d;
  if (table & 128) out |= p & s & d;
  return out & 0xffffff;
}
// One axis in device units. A negative extent mirrors around the origin.
static int raster_axis(int *at, int *extent, float world, int window, int viewport) {
  int n = *extent < 0 ? -*extent : *extent, back = *extent < 0;
  if (!n || !limited(n) || !map_length(&n, world, window, viewport) || !limited(n) || n <= 0) return 0;
  if (back) *at -= n;
  *extent = n;
  return back ? 2 : 1;
}
// A raster operation must visit overlapping damage only once. Union the
// horizontal spans in one bounded row, reused until the next vertical edge.
static int paint_row(const Surface *slot, Rect clip, int y, uint64_t *bits) {
  int next = clip.bottom;
  __builtin_memset(bits, 0, ((clip.right + 63) / 64) * sizeof(*bits));
  for (unsigned i = 0; i < slot->paint_count; ++i) {
    Rect r = restrict_bounds(clip, slot->paint_parts[i]);
    if (r.left >= r.right || r.bottom <= y) continue;
    if (r.top > y) {
      next = min_i(next, r.top);
      continue;
    }
    next = min_i(next, r.bottom);
    for (int x = r.left; x < r.right; ) {
      int end = min_i(r.right, (x | 63) + 1);
      bits[x / 64] |= (~(uint64_t)0 << (x & 63)) & (~(uint64_t)0 >> (63 - ((end - 1) & 63)));
      x = end;
    }
  }
  return next;
}
static int raster_pixels(Handle id, Context *d, Context *s, Surface *slot,
                         int dx, int dy, int dw, int dh, int sx, int sy, int sw, int sh,
                         unsigned table, int needs_source, int needs_brush) {
  Image *target = image(d), *source = s ? image(s) : NULL, temp = {0}, pattern = {0};
  Object *brush = d ? d->selected[BRUSH] : NULL;
  if ((needs_source && !source) || !limited(dx) || !limited(dy)) return 0;
  if (!d) return (!needs_source || (limited(sx) && limited(sy))) && draws_nothing(id);
  if (needs_brush && !brush) return 0;
  if (!dw || !dh || (needs_source && (!sw || !sh))) return target || draws_nothing(id); // nothing to draw
  if (!map_xy(d, &dx, &dy, 0)) return 0;
  int mx = raster_axis(&dx, &dw, d->world.xx, d->window_ext.x, d->viewport_ext.x);
  int my = raster_axis(&dy, &dh, d->world.yy, d->window_ext.y, d->viewport_ext.y);
  if (!mx || !my || !limited(dx) || !limited(dy)) return 0;
  if (needs_source) {
    if (!limited(sx) || !limited(sy) || !map_xy(s, &sx, &sy, 0)) return 0;
    int ax = raster_axis(&sx, &sw, s->world.xx, s->window_ext.x, s->viewport_ext.x);
    int ay = raster_axis(&sy, &sh, s->world.yy, s->window_ext.y, s->viewport_ext.y);
    if (!ax || !ay || !limited(sx) || !limited(sy)) return 0;
    mx = ax != mx, my = ay != my; // equal signs cancel out
  }
  if (!target) return draws_nothing(id);
  if (needs_brush && brush->style == 5) return 1; // a hollow brush leaves the target alone
  Rect clip = restrict_bounds((Rect){dx, dy, dx + dw, dy + dh}, dc_bounds(d, image_bounds(target)));
  if (clip.left >= clip.right || clip.top >= clip.bottom) return 1;
  if (source == target) {
    if (!allocate(&temp, source->w, source->h, source->bottom_up)) return 0;
    for (int i = 0; i < source->w * source->h; ++i) temp.bits[i] = source->bits[i];
    source = &temp;
  }
  int tiled = needs_brush && brush->pattern_source;
  if (tiled) {
    // Let the brush paint its own copy, so hatches and origins agree with FillRect.
    if (!allocate(&pattern, target->w, target->h, target->bottom_up)) {
      release(&temp);
      return 0;
    }
    for (int y = clip.top; y < clip.bottom; ++y)
      for (int x = clip.left; x < clip.right; ++x) row(&pattern, y)[x] = row(target, y)[x];
    brush_fill(d, &pattern, brush, clip, clip.left, clip.top, clip.right, clip.bottom);
  }
  Color solid = needs_brush && !tiled ? dc_color(d, brush) : 0;
  int src_mono = s && s->selected[BITMAP]->monochrome, dst_mono = d->selected[BITMAP]->monochrome;
  uint64_t coverage[MAX_EDGE / 64];
  int partial = slot && d->painting && slot->paint_count;
  int next = clip.top;
  for (int y = clip.top; y < clip.bottom; ++y) {
    if (partial && y == next) next = paint_row(slot, clip, y, coverage);
    int cut = copy_cut_row(d, y);
    int v = 0;
    if (needs_source) {
      v = (int)((int64_t)(y - dy) * sh / dh);
      v = sy + (my ? sh - 1 - v : v);
      if ((unsigned)v >= (unsigned)source->h) continue;
    }
    Color *to = row(target, y), *from = needs_source ? row(source, v) : NULL, *paint = tiled ? row(&pattern, y) : NULL;
    for (int x = clip.left; x < clip.right; ++x) {
      if (cut && d->hole.cut.left <= x && x < d->hole.cut.right) continue;
      if (partial && !(coverage[x / 64] & ((uint64_t)1 << (x & 63)))) continue;
      Color sample = 0;
      if (needs_source) {
        int u = (int)((int64_t)(x - dx) * sw / dw);
        u = sx + (mx ? sw - 1 - u : u);
        if ((unsigned)u >= (unsigned)source->w) continue;
        sample = from[u];
        if (src_mono && !dst_mono) sample = sample ? d->background : d->text;
        if (!src_mono && dst_mono) sample = (sample & 0xffffff) == s->background ? 0xffffff : 0;
      }
      // The reserved byte of the target survives, as in brush_fill.
      Color value = rop3(table, paint ? paint[x] : solid, sample, to[x]);
      to[x] = (to[x] & 0xff000000u) | value;
    }
  }
  release(&temp);
  release(&pattern);
  changed(d);
  return 1;
}
static int raster(Handle id, int dx, int dy, int dw, int dh, Handle src, int sx, int sy, int sw, int sh, unsigned op) {
  if (!(op & 0xffff)) return 0; // every documented code has a nonzero low word
  unsigned table = (op >> 16) & 255;
  int needs_source = ((table >> 2) & 0x33) != (table & 0x33), needs_brush = (table >> 4) != (table & 15);
  Context *d = context(id), *s = needs_source ? context(src) : NULL;
  RECORD(d, wxe_meta_blit(m, id, 0, (const int[]){dx, dy, dw, dh}, needs_source ? src : 0, (const int[]){sx, sy, sw, sh}, op));
  Surface *slot = d && d->window ? lock_surface(id) : NULL;
  if (d && d->window && !slot) return 0;
  int ok = raster_pixels(id, d, s, slot, dx, dy, dw, dh, sx, sy, sw, sh, table, needs_source, needs_brush);
  if (slot) unlock_surface(slot);
  return ok;
}
EXPORT int PatBlt(Handle id, int x, int y, int w, int h, unsigned op) {
  unsigned table = (op >> 16) & 255;
  if (((table >> 2) & 0x33) != (table & 0x33)) return 0; // needs a source
  Context *d = context(id);
  ClipWalk walk = {0};
  int ok = 0;
  while (d && clip_next(&d->hole, &d->app_clip, &d->clipped, &walk)) ok |= raster(id, x, y, w, h, 0, 0, 0, 0, 0, op);
  return ok;
}
