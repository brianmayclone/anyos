// Rows of coverage of outlines. The host works them out, see libs/libraster.
#include "cg.h"
#define RASTER_NAME(name) mxe_raster_##name
#include "../../../libs/libraster/raster.h"

_Static_assert(sizeof(CGPoint) == sizeof(RasterPoint) && sizeof(size_t) == 8, "the same points on both sides");
void raster(const Lines *l, bool eo, bool smooth, Box clip, RowFunction row, void *info) {
  RasterShape s = {(const RasterPoint *)l->p, l->starts, l->parts, eo, smooth, {clip.x0, clip.y0, clip.x1, clip.y1}};
  Raster *r = l->n ? mxe_raster_begin(&s) : NULL; if (!r) return;
  _Alignas(8) char some[8 << 10]; size_t room = mxe_raster_room(r) * 4; char *rows = room > sizeof some ? malloc(room) : some; room = MAX2(room, sizeof some);
  for (size_t n; rows && (n = mxe_raster_rows(r, rows, room));)
    for (size_t at = 0; at < n;) {
      const RasterRow *o = (const RasterRow *)(void *)(rows + at); at += sizeof *o; if (!o->whole) at += ((size_t)(o->x1 - o->x0) + 7) & ~(size_t)7;
      row(info, o->y, o->x0, o->x1, o->whole ? NULL : (const uint8_t *)(o + 1));
    }
  if (rows != some) free(rows);
  mxe_raster_end(r);
}
