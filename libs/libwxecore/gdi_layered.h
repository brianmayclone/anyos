// SPDX-License-Identifier: MIT
// Windows whose picture carries its own opacity.
IMPORT int WxeLayerPixels(Handle, int, int, unsigned, unsigned, int, int,
                          unsigned, unsigned, const void *, const void *, unsigned);
EXPORT int SetWindowPos(Handle, Handle, int, int, int, int, unsigned);
intptr_t GetWindowLongPtrW(Handle, int);
#include "layer_pixels.h"
// The program supplies the whole picture.
static int update_layer(Handle window, const int *place, const int *extent, Handle source, const int *origin,
                        Color key, const unsigned char *blend, unsigned flags, int fixed) {
  if (!IsWindow(window)) {
    SetLastError(1400); // ERROR_INVALID_WINDOW_HANDLE
    return 0;
  }
  LayerMix mix = {layer_key(key), flags & 1, (flags & 2) && blend && blend[3] == 1, (flags & 2) && blend ? blend[2] : 255};
  if (!(GetWindowLongPtrW(window, -20) & 0x80000) || child_dc(window) || flags > 4 || (!extent) != (!source) ||
      ((flags & 2) && (!blend || blend[0] || blend[3] > 1))) {
    SetLastError(87);
    return 0;
  }
  Rect now;
  if (fixed && extent && GetClientRect(window, &now) && (now.right != extent[0] || now.bottom != extent[1])) {
    SetLastError(31); // ERROR_GEN_FAILURE
    return 0;
  }
  if (place && !SetWindowPos(window, 0, place[0], place[1], 0, 0, 0x15)) return 0;
  if (!source) return 1;
  if (extent[0] <= 0 || extent[1] <= 0 || extent[0] > 4096 || extent[1] > 4096 || !GetClientRect(window, &now)) {
    SetLastError(87);
    return 0;
  }
  if ((now.right != extent[0] || now.bottom != extent[1]) &&
      !SetWindowPos(window, 0, 0, 0, extent[0], extent[1], 0x16))
    return 0;
  Image *im = image(context(source)), out = {0};
  if (!im || !allocate(&out, extent[0], extent[1], 0)) {
    SetLastError(im ? 8 : 6);
    return 0;
  }
  for (int y = 0; y < extent[1]; ++y) {
    int64_t sy = (int64_t)y + (origin ? origin[1] : 0);
    layer_line(row(&out, y), extent[0], sy < 0 || sy >= im->h ? NULL : row(im, (int)sy), im->w, origin ? origin[0] : 0, mix);
  }
  Header info = {.size = 40, .width = out.w, .height = -out.h, .planes = 1, .depth = 32};
  int ok = WxeLayerPixels(window, 0, 0, out.w, out.h, 0, 0, 0, out.h, out.bits, &info, 0) == out.h;
  release(&out);
  if (!ok) SetLastError(31);
  return ok;
}
EXPORT int UpdateLayeredWindow(Handle window, Handle screen, const int *place, const int *extent, Handle source,
                               const int *origin, Color key, const unsigned char *blend, unsigned flags) {
  (void)screen;
  return update_layer(window, place, extent, source, origin, key, blend, flags, 0);
}
typedef struct {
  unsigned size;
  Handle screen;
  const int *place, *extent;
  Handle source;
  const int *origin;
  Color key;
  const unsigned char *blend;
  unsigned flags;
  const Rect *dirty;
} LayerUpdate;
_Static_assert(sizeof(LayerUpdate) == 80, "UPDATELAYEREDWINDOWINFO");
// The changed part is a hint. The whole picture is always at hand.
// ULW_EX_NORESIZE (8) forbids a picture of another size than the window.
EXPORT int UpdateLayeredWindowIndirect(Handle window, const LayerUpdate *u) {
  if (!u || u->size != sizeof *u) {
    SetLastError(87);
    return 0;
  }
  return update_layer(window, u->place, u->extent, u->source, u->origin, u->key, u->blend, u->flags & ~8u,
                      (u->flags & 8) != 0);
}
