// Pictures into files: PNG, and TIFF without compression.
#include <ImageIO/ImageIO.h>
#include "../graphics/cg.h"
#include "../../../third_party/zlib/zlib.h"

struct CGImageDestination { CFRuntimeBase base; CFMutableDataRef data; CFURLRef url; CGDataConsumerRef to; bool tiff, done; CGImageRef image; };
static void destination_free(CFTypeRef cf) { CGImageDestinationRef d = (CGImageDestinationRef)cf; if (d->data) CFRelease(d->data); if (d->url) CFRelease(d->url); CGDataConsumerRelease(d->to); if (d->image) CGImageRelease(d->image); }
CG_CLASS(CGImageDestination, destination_free, NULL, NULL)
const CFStringRef kCGImageDestinationLossyCompressionQuality = CFSTR("kCGImageDestinationLossyCompressionQuality"), kCGImageDestinationBackgroundColor = CFSTR("kCGImageDestinationBackgroundColor");

CFArrayRef CGImageDestinationCopyTypeIdentifiers(void) { const void *t[] = {CFSTR("public.png"), CFSTR("public.tiff")}; return CFArrayCreate(NULL, t, 2, &kCFTypeArrayCallBacks); }
CGImageDestinationRef CGImageDestinationCreateWithData(CFMutableDataRef m, CFStringRef type, size_t count, CFDictionaryRef o) {
  if (!m || !type || count != 1) return NULL; bool tiff = CFEqual(type, CFSTR("public.tiff")); if (!tiff && !CFEqual(type, CFSTR("public.png"))) return NULL;
  CGImageDestinationRef d = CG_NEW(CGImageDestination); d->data = (CFMutableDataRef)CFRetain(m); d->tiff = tiff; return d;
}
CGImageDestinationRef CGImageDestinationCreateWithURL(CFURLRef u, CFStringRef type, size_t count, CFDictionaryRef o) { if (!u) return NULL; CFMutableDataRef m = CFDataCreateMutable(NULL, 0); CGImageDestinationRef d = CGImageDestinationCreateWithData(m, type, count, o); CFRelease(m); if (d) d->url = CFRetain(u); return d; }
CGImageDestinationRef CGImageDestinationCreateWithDataConsumer(CGDataConsumerRef c, CFStringRef type, size_t count, CFDictionaryRef o) { if (!c) return NULL; CFMutableDataRef m = CFDataCreateMutable(NULL, 0); CGImageDestinationRef d = CGImageDestinationCreateWithData(m, type, count, o); CFRelease(m); if (d) d->to = CGDataConsumerRetain(c); return d; }
void CGImageDestinationAddImage(CGImageDestinationRef d, CGImageRef i, CFDictionaryRef o) { if (d && i && !d->image) d->image = CGImageRetain(i); }
void CGImageDestinationAddImageFromSource(CGImageDestinationRef d, CGImageSourceRef s, size_t n, CFDictionaryRef o) { CGImageRef i = CGImageSourceCreateImageAtIndex(s, n, NULL); CGImageDestinationAddImage(d, i, o); if (i) CGImageRelease(i); }
void CGImageDestinationSetProperties(CGImageDestinationRef d, CFDictionaryRef o) { }

// The four bytes red, green, blue and alpha of every dot, colours not multiplied.
static uint8_t *dots(CGImageRef i, size_t w, size_t h) {
  uint8_t *p = calloc(w * h, 4); if (!p) return NULL; CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGContextRef c = CGBitmapContextCreate(p, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big); CGColorSpaceRelease(s); if (!c) { free(p); return NULL; }
  CGContextSetBlendMode(c, kCGBlendModeCopy); CGContextDrawImage(c, CGRectMake(0, 0, w, h), i); CGContextRelease(c);
  for (size_t k = 0; k < w * h; k++) { uint8_t *q = p + k * 4, a = q[3]; if (a && a < 255) for (int j = 0; j < 3; j++) { int v = (q[j] * 255 + a / 2) / a; q[j] = v > 255 ? 255 : (uint8_t)v; } }
  return p;
}
static void put32(uint8_t *p, uint32_t v) { p[0] = v >> 24; p[1] = v >> 16; p[2] = v >> 8; p[3] = v; }
static void chunk(CFMutableDataRef m, const char *name, const uint8_t *b, size_t n) { uint8_t v[4]; put32(v, (uint32_t)n); CFDataAppendBytes(m, v, 4); CFDataAppendBytes(m, (const uint8_t *)name, 4); if (n) CFDataAppendBytes(m, b, n); uLong c = crc32(crc32(0, NULL, 0), (const Bytef *)name, 4); if (n) c = crc32(c, b, (uInt)n); put32(v, (uint32_t)c); CFDataAppendBytes(m, v, 4); }
static bool png(CFMutableDataRef m, const uint8_t *p, size_t w, size_t h) {
  size_t row = w * 4 + 1; uint8_t *raw = malloc(row * h); if (!raw) return false;
  // Each line holds the differences to the dot on its left, which pack well.
  for (size_t y = 0; y < h; y++) { uint8_t *o = raw + y * row; const uint8_t *q = p + y * w * 4; *o++ = 1; for (size_t x = 0; x < w * 4; x++) o[x] = q[x] - (x < 4 ? 0 : q[x - 4]); }
  uLongf n = compressBound(row * h); uint8_t *z = malloc(n); bool good = z && compress2(z, &n, raw, row * h, 6) == Z_OK; free(raw);
  if (good) { uint8_t head[13] = {0, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0}; put32(head, (uint32_t)w); put32(head + 4, (uint32_t)h); CFDataAppendBytes(m, (const uint8_t *)"\x89PNG\r\n\x1a\n", 8); chunk(m, "IHDR", head, 13); chunk(m, "IDAT", z, n); chunk(m, "IEND", NULL, 0); } free(z); return good;
}
static void tiff(CFMutableDataRef m, const uint8_t *p, size_t w, size_t h) {
  uint32_t n = (uint32_t)(w * h * 4), at = 8 + n; struct __attribute__((packed)) { char order[2]; uint16_t magic; uint32_t list; } head = {{'I', 'I'}, 42, at}; CFDataAppendBytes(m, (void *)&head, 8); CFDataAppendBytes(m, p, n);
  struct __attribute__((packed)) { uint16_t tag, type; uint32_t count, value; } e[] = {{256, 4, 1, (uint32_t)w}, {257, 4, 1, (uint32_t)h}, {258, 3, 4, at + 2 + 11 * 12 + 4}, {259, 3, 1, 1}, {262, 3, 1, 2}, {273, 4, 1, 8}, {277, 3, 1, 4}, {278, 4, 1, (uint32_t)h}, {279, 4, 1, n}, {284, 3, 1, 1}, {338, 3, 1, 2}};
  uint16_t count = 11, bits[] = {8, 8, 8, 8}; uint32_t none = 0; CFDataAppendBytes(m, (void *)&count, 2); CFDataAppendBytes(m, (void *)e, sizeof e); CFDataAppendBytes(m, (void *)&none, 4); CFDataAppendBytes(m, (void *)bits, 8);
}
bool CGImageDestinationFinalize(CGImageDestinationRef d) {
  if (!d || !d->image || d->done) return false; d->done = true; size_t w = CGImageGetWidth(d->image), h = CGImageGetHeight(d->image); if (!w || !h || w > 1 << 16 || h > 1 << 16 || w * h > 1 << 28) return false;
  uint8_t *p = dots(d->image, w, h); if (!p) return false; bool good = true; if (d->tiff) tiff(d->data, p, w, h); else good = png(d->data, p, w, h); free(p);
  if (good && d->to) { size_t n = (size_t)CFDataGetLength(d->data); good = d->to->f.putBytes(d->to->info, CFDataGetBytePtr(d->data), n) == n; }
  if (good && d->url) { char path[1024]; good = CFURLGetFileSystemRepresentation(d->url, true, (uint8_t *)path, sizeof path); FILE *f = good ? fopen(path, "wb") : NULL; size_t n = (size_t)CFDataGetLength(d->data); good = f && fwrite(CFDataGetBytePtr(d->data), 1, n, f) == n; if (f && fclose(f)) good = false; } return good;
}
