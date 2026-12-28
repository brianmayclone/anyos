// Pictures of films keep brightness and color apart. The host turns them into pixels.
#include "film.h"
#include "../video/video.h"
#include <stdlib.h>

extern uint64_t _mxe_video(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);
enum { HD = 1, SD = 6, HIGHEST_SD = 576 }; // the matrices of ITU-T H.273 for both

static void drop(void *info, const void *pixels, size_t size) { free(info); }

CGImageRef MXEFilmPicture(IOSurfaceRef s) {
  const size_t w = IOSurfaceGetWidth(s), h = IOSurfaceGetHeight(s), planes = IOSurfaceGetPlaneCount(s), row = w * 4;
  MXEVideoTarget from = {IOSurfaceGetPixelFormat(s), (int32_t)w, (int32_t)h, {0}, {0}}, to = {'BGRA', (int32_t)w, (int32_t)h, {0}, {row}};
  if (planes > 4 || !(to.plane[0] = malloc(row * h))) return NULL;
  for (size_t i = 0; i < planes; i++) {
    from.plane[i] = IOSurfaceGetBaseAddressOfPlane(s, i);
    from.row[i] = IOSurfaceGetBytesPerRowOfPlane(s, i);
  }
  const uint64_t matrix = h > HIGHEST_SD ? HD : SD;
  if (!_mxe_video(MXE_VIDEO_CONVERT, (uint64_t)&from, (uint64_t)&to, matrix, matrix)) { free(to.plane[0]); return NULL; }
  CGDataProviderRef p = CGDataProviderCreateWithData(to.plane[0], to.plane[0], row * h, drop);
  CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
  CGImageRef i = CGImageCreate(w, h, 8, 32, row, rgb, kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little, p, NULL, true, kCGRenderingIntentDefault);
  CGColorSpaceRelease(rgb);
  CGDataProviderRelease(p);
  return i;
}
