// vImage: simple work on pictures. Buffers may share their memory if they are the same.
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef struct { void *data; unsigned long height, width; size_t rowBytes; } vImage_Buffer;
typedef long vImage_Error;
typedef uint32_t vImage_Flags;
enum { TOO_LARGE = -21766, NO_BUFFER = -21772, BAD_ARGUMENT = -21773 };
#define ROW(b, type, y) ((type *)((char *)(b)->data + (y) * (b)->rowBytes))

// Whether both are there and the source is large enough.
static vImage_Error fits(const vImage_Buffer *from, const vImage_Buffer *to) {
  if (!from || !to || !from->data || !to->data) return NO_BUFFER;
  return to->width > from->width || to->height > from->height ? TOO_LARGE : 0;
}
vImage_Error vImageBufferFill_ARGB8888(const vImage_Buffer *to, const uint8_t color[4], vImage_Flags f) {
  if (!to || !to->data) return NO_BUFFER;
  uint32_t pixel; memcpy(&pixel, color, 4);
  for (size_t y = 0; y < to->height; y++) for (size_t x = 0; x < to->width; x++) memcpy(ROW(to, uint32_t, y) + x, &pixel, 4);
  return 0;
}
vImage_Error vImageLookupTable_Planar8toPlanarF(const vImage_Buffer *from, const vImage_Buffer *to, const float table[256], vImage_Flags f) {
  vImage_Error e = fits(from, to); if (e) return e;
  for (size_t y = 0; y < to->height; y++) for (size_t x = 0; x < to->width; x++) ROW(to, float, y)[x] = table[ROW(from, uint8_t, y)[x]];
  return 0;
}
// `map` names for each byte of a pixel the one it comes from.
vImage_Error vImagePermuteChannels_ARGB8888(const vImage_Buffer *from, const vImage_Buffer *to, const uint8_t map[4], vImage_Flags f) {
  vImage_Error e = fits(from, to); if (e) return e;
  for (int i = 0; i < 4; i++) if (map[i] > 3) return BAD_ARGUMENT;
  for (size_t y = 0; y < to->height; y++) for (size_t x = 0; x < to->width; x++) {
    uint8_t p[4]; memcpy(p, ROW(from, uint8_t, y) + 4 * x, 4); uint8_t *q = ROW(to, uint8_t, y) + 4 * x;
    for (int i = 0; i < 4; i++) q[i] = p[map[i]];
  }
  return 0;
}
static vImage_Error premultiply(const vImage_Buffer *from, const vImage_Buffer *to, int alpha) {
  vImage_Error e = fits(from, to); if (e) return e;
  for (size_t y = 0; y < to->height; y++) for (size_t x = 0; x < to->width; x++) {
    const uint8_t *p = ROW(from, uint8_t, y) + 4 * x; uint8_t *q = ROW(to, uint8_t, y) + 4 * x; unsigned a = p[alpha];
    for (int i = 0; i < 4; i++) q[i] = i == alpha ? (uint8_t)a : (uint8_t)((p[i] * a + 127) / 255);
  }
  return 0;
}
vImage_Error vImagePremultiplyData_ARGB8888(const vImage_Buffer *from, const vImage_Buffer *to, vImage_Flags f) { return premultiply(from, to, 0); }
vImage_Error vImagePremultiplyData_RGBA8888(const vImage_Buffer *from, const vImage_Buffer *to, vImage_Flags f) { return premultiply(from, to, 3); }
