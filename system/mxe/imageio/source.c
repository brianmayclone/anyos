// Pictures from files. The decoders are those of anyOS, in the host. Icon
// files of macOS are a list of pictures and are read here.
#include <ImageIO/ImageIO.h>
#include "../graphics/cg.h"

extern int mxe_picture_size(const void *data, size_t n, uint32_t out[3]);
extern int mxe_picture_decode(const void *data, size_t n, uint32_t *out, size_t count);
extern size_t mxe_tiff_pages(const void *data, size_t n);
extern int mxe_tiff_size(const void *data, size_t n, size_t page, uint32_t out[3]);
extern int mxe_tiff_decode(const void *data, size_t n, size_t page, uint32_t *out, size_t count);
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCGImageSourceShouldCache, "kCGImageSourceShouldCache") NAME(kCGImageSourceShouldCacheImmediately, "kCGImageSourceShouldCacheImmediately") NAME(kCGImageSourceShouldAllowFloat, "kCGImageSourceShouldAllowFloat") NAME(kCGImageSourceTypeIdentifierHint, "kCGImageSourceTypeIdentifierHint") NAME(kCGImageSourceCreateThumbnailFromImageAlways, "kCGImageSourceCreateThumbnailFromImageAlways") NAME(kCGImageSourceCreateThumbnailFromImageIfAbsent, "kCGImageSourceCreateThumbnailFromImageIfAbsent") NAME(kCGImageSourceCreateThumbnailWithTransform, "kCGImageSourceCreateThumbnailWithTransform") NAME(kCGImageSourceThumbnailMaxPixelSize, "kCGImageSourceThumbnailMaxPixelSize")
NAME(kCGImagePropertyDPIWidth, "DPIWidth") NAME(kCGImagePropertyDPIHeight, "DPIHeight") NAME(kCGImagePropertyPixelWidth, "PixelWidth") NAME(kCGImagePropertyPixelHeight, "PixelHeight") NAME(kCGImagePropertyDepth, "Depth") NAME(kCGImagePropertyHasAlpha, "HasAlpha") NAME(kCGImagePropertyColorModel, "ColorModel") NAME(kCGImagePropertyOrientation, "Orientation") NAME(kCGImagePropertyFileSize, "FileSize")

// One picture: a file inside the data, or an icon in the older packed form.
typedef struct { size_t at, size, mask; uint32_t w, h, format, dots, page; } Part; // `mask` is the place of the 8 bit mask of an old icon, `dots` are those of an inch
enum { FORMAT_TIFF = 7, FORMAT_ICNS, PACKED_RGB, PACKED_ARGB };
struct CGImageSource { CFRuntimeBase base; CFDataRef data; uint32_t format; size_t count; Part *parts; };
static void source_free(CFTypeRef cf) { CGImageSourceRef s = (CGImageSourceRef)cf; if (s->data) CFRelease(s->data); free(s->parts); }
CG_CLASS(CGImageSource, source_free, NULL, NULL)

static uint32_t big(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
#define CODE(a, b, c, d) ((uint32_t)(a) << 24 | (uint32_t)(b) << 16 | (uint32_t)(c) << 8 | (uint32_t)(d))
static void icons(CGImageSourceRef s, const uint8_t *b, size_t n) {
  static const struct { uint32_t code, mask, size; } old[] = {{CODE('i','s','3','2'), CODE('s','8','m','k'), 16}, {CODE('i','l','3','2'), CODE('l','8','m','k'), 32}, {CODE('i','h','3','2'), CODE('h','8','m','k'), 48}, {CODE('i','t','3','2'), CODE('t','8','m','k'), 128}, {CODE('i','c','0','4'), 0, 16}, {CODE('i','c','0','5'), 0, 32}, {CODE('i','c','s','b'), 0, 18}};
  s->parts = calloc(64, sizeof *s->parts);
  for (size_t at = 8; at + 8 <= n && s->count < 64;) {
    uint32_t code = big(b + at), size = big(b + at + 4), found[3]; if (size < 8 || size > n - at) break; Part p = {at + 8, size - 8, 0, 0, 0, 0, 0, 0};
    if (mxe_picture_size(b + p.at, p.size, found)) { p.w = found[0]; p.h = found[1]; p.format = found[2]; }
    else for (size_t k = 0; k < sizeof old / sizeof *old; k++) if (old[k].code == code && (old[k].mask || (p.size > 4 && !memcmp(b + p.at, "ARGB", 4)))) {
      p.w = p.h = old[k].size; p.format = old[k].mask ? PACKED_RGB : PACKED_ARGB; if (code == CODE('i','t','3','2') || !old[k].mask) { if (p.size < 4) { p.w = 0; break; } p.at += 4; p.size -= 4; }
      for (size_t m = 8; old[k].mask && m + 8 <= n;) { uint32_t z = big(b + m + 4); if (z < 8 || z > n - m) break; if (big(b + m) == old[k].mask && z - 8 >= p.w * p.h) p.mask = m + 8; m += z; }
    }
    if (p.w) s->parts[s->count++] = p; at += size;
  }
}
// A TIFF file has a list of pictures, often the same in several sizes.
static void pages(CGImageSourceRef s, const uint8_t *b, size_t n) {
  size_t all = mxe_tiff_pages(b, n); uint32_t found[3]; if (!all) return; s->format = FORMAT_TIFF; s->parts = calloc(all, sizeof *s->parts);
  for (size_t i = 0; i < all; i++) if (mxe_tiff_size(b, n, i, found)) s->parts[s->count++] = (Part){0, n, 0, found[0], found[1], FORMAT_TIFF, found[2], (uint32_t)i};
}
CGImageSourceRef CGImageSourceCreateWithData(CFDataRef d, CFDictionaryRef o) {
  if (!d) return NULL; CGImageSourceRef s = CG_NEW(CGImageSource); s->data = CFDataCreateCopy(NULL, d); const uint8_t *b = CFDataGetBytePtr(s->data); size_t n = (size_t)CFDataGetLength(s->data); uint32_t found[3];
  if (n > 16 && !memcmp(b, "icns", 4)) { s->format = FORMAT_ICNS; icons(s, b, n); } else if (n > 8 && (!memcmp(b, "II*\0", 4) || !memcmp(b, "MM\0*", 4))) pages(s, b, n); else if (mxe_picture_size(b, n, found)) { s->format = found[2]; s->count = 1; s->parts = calloc(1, sizeof *s->parts); s->parts[0] = (Part){0, n, 0, found[0], found[1], found[2], 0, 0}; }
  return s;
}
CGImageSourceRef CGImageSourceCreateWithDataProvider(CGDataProviderRef p, CFDictionaryRef o) { CFDataRef d = CGDataProviderCopyData(p); if (!d) return NULL; CGImageSourceRef s = CGImageSourceCreateWithData(d, o); CFRelease(d); return s; }
CGImageSourceRef CGImageSourceCreateWithURL(CFURLRef u, CFDictionaryRef o) { CGDataProviderRef p = CGDataProviderCreateWithURL(u); if (!p) return NULL; CGImageSourceRef s = CGImageSourceCreateWithDataProvider(p, o); CGDataProviderRelease(p); return s; }
static const char *const types[] = {NULL, "com.microsoft.bmp", "public.png", "public.jpeg", "com.compuserve.gif", "com.microsoft.ico", "org.webmproject.webp", "public.tiff", "com.apple.icns"};
CFStringRef CGImageSourceGetType(CGImageSourceRef s) { static const CFStringRef *k; if (!k) { CFStringRef *n = calloc(9, sizeof *n); for (int i = 1; i < 9; i++) n[i] = CFStringCreateWithCString(NULL, types[i], kCFStringEncodingASCII); k = n; } return s && s->format < 9 ? k[s->format] : NULL; }
CFArrayRef CGImageSourceCopyTypeIdentifiers(void) { CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks); for (int i = 1; i < 9; i++) { CFStringRef t = CFStringCreateWithCString(NULL, types[i], kCFStringEncodingASCII); CFArrayAppendValue(a, t); CFRelease(t); } return a; }
size_t CGImageSourceGetCount(CGImageSourceRef s) { return s ? s->count : 0; }
size_t CGImageSourceGetPrimaryImageIndex(CGImageSourceRef s) { size_t best = 0; for (size_t i = 1; s && i < s->count; i++) if (s->parts[i].w > s->parts[best].w) best = i; return best; }
CGImageSourceStatus CGImageSourceGetStatus(CGImageSourceRef s) { return s && s->count ? kCGImageStatusComplete : kCGImageStatusUnknownType; }
CGImageSourceStatus CGImageSourceGetStatusAtIndex(CGImageSourceRef s, size_t i) { return s && i < s->count ? kCGImageStatusComplete : kCGImageStatusUnknownType; }

// Each colour on its own: up to 128 bytes as they are, or one byte up to 130 times.
static bool unpack(const uint8_t *b, size_t n, uint32_t *px, size_t count, const int *shifts, int planes) {
  size_t at = 0; for (int k = 0; k < planes; k++) for (size_t i = 0; i < count;) { if (at >= n) return false; uint8_t c = b[at++]; size_t run = c < 128 ? c + 1u : c - 125u; if (run > count - i || (c < 128 ? run : 1) > n - at) return false; for (size_t j = 0; j < run; j++) px[i++] |= (uint32_t)b[c < 128 ? at + j : at] << shifts[k]; at += c < 128 ? run : 1; } return true;
}
static void release_pixels(void *info, const void *data, size_t n) { free((void *)data); }
CGImageRef CGImageSourceCreateImageAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef o) {
  if (!s || i >= s->count) return NULL; Part p = s->parts[i]; const uint8_t *b = CFDataGetBytePtr(s->data) + p.at; size_t count = (size_t)p.w * p.h; uint32_t *px = calloc(count, 4); if (!px) return NULL; bool good; static const int shifts[] = {24, 16, 8, 0};
  if (p.format == PACKED_ARGB) good = unpack(b, p.size, px, count, shifts, 4);
  else if (p.format == PACKED_RGB) { if (p.size == count * 4) { for (size_t k = 0; k < count; k++) px[k] = big(b + k * 4) & 0xffffff; good = true; } else good = unpack(b, p.size, px, count, shifts + 1, 3); const uint8_t *m = p.mask ? CFDataGetBytePtr(s->data) + p.mask : NULL; for (size_t k = 0; k < count; k++) px[k] |= (uint32_t)(m ? m[k] : 255) << 24; }
  else if (p.format == FORMAT_TIFF) good = mxe_tiff_decode(b, p.size, p.page, px, count);
  else good = mxe_picture_decode(b, p.size, px, count);
  if (!good) { free(px); return NULL; } bool clear = false; for (size_t k = 0; k < count && !clear; k++) clear = px[k] >> 24 != 255;
  CGColorSpaceRef c = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGDataProviderRef d = CGDataProviderCreateWithData(NULL, px, count * 4, release_pixels); CGImageRef r = CGImageCreate(p.w, p.h, 8, 32, (size_t)p.w * 4, c, (clear ? kCGImageAlphaFirst : kCGImageAlphaNoneSkipFirst) | kCGBitmapByteOrder32Little, d, NULL, true, kCGRenderingIntentDefault); CGDataProviderRelease(d); CGColorSpaceRelease(c); return r;
}
CGImageRef CGImageSourceCreateThumbnailAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef o) {
  CGImageRef r = CGImageSourceCreateImageAtIndex(s, i, o); int most = 0; CFNumberRef m = o ? CFDictionaryGetValue(o, kCGImageSourceThumbnailMaxPixelSize) : NULL; if (m) CFNumberGetValue(m, kCFNumberIntType, &most); if (!r) return NULL; size_t w = CGImageGetWidth(r), h = CGImageGetHeight(r), big = MAX2(w, h); if (most < 1 || big <= (size_t)most) return r;
  w = MAX2(1, w * (size_t)most / big); h = MAX2(1, h * (size_t)most / big); CGColorSpaceRef c = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGContextRef x = CGBitmapContextCreate(NULL, w, h, 8, 0, c, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(c); if (!x) return r; CGContextSetInterpolationQuality(x, kCGInterpolationHigh); CGContextDrawImage(x, CGRectMake(0, 0, w, h), r); CGImageRelease(r); r = CGBitmapContextCreateImage(x); CGContextRelease(x); return r;
}
static void put(CFMutableDictionaryRef d, CFStringRef k, int v) { CFNumberRef n = CFNumberCreate(NULL, kCFNumberIntType, &v); CFDictionarySetValue(d, k, n); CFRelease(n); }
CFDictionaryRef CGImageSourceCopyProperties(CGImageSourceRef s, CFDictionaryRef o) { if (!s || !s->count) return NULL; CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); put(d, kCGImagePropertyFileSize, (int)CFDataGetLength(s->data)); return d; }
CFDictionaryRef CGImageSourceCopyPropertiesAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef o) { if (!s || i >= s->count) return NULL; CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); put(d, kCGImagePropertyPixelWidth, (int)s->parts[i].w); put(d, kCGImagePropertyPixelHeight, (int)s->parts[i].h); put(d, kCGImagePropertyDepth, 8); if (s->parts[i].dots) { put(d, kCGImagePropertyDPIWidth, (int)s->parts[i].dots); put(d, kCGImagePropertyDPIHeight, (int)s->parts[i].dots); } CFDictionarySetValue(d, kCGImagePropertyColorModel, CFSTR("RGB")); return d; }

// Declared by CoreGraphics. The pictures keep their own colors and are smooth when drawn larger, whatever is asked for.
static CGImageRef from(CGDataProviderRef p, CFStringRef type) {
    if (!p) return NULL;
    CGImageSourceRef s = CGImageSourceCreateWithDataProvider(p, NULL); if (!s) return NULL;
    CFStringRef is = CGImageSourceGetType(s);
    CGImageRef i = is && CFEqual(is, type) ? CGImageSourceCreateImageAtIndex(s, 0, NULL) : NULL;
    CFRelease(s); return i;
}
CGImageRef CGImageCreateWithJPEGDataProvider(CGDataProviderRef p, const CGFloat *decode, bool smooth, CGColorRenderingIntent intent) { return from(p, CFSTR("public.jpeg")); }
CGImageRef CGImageCreateWithPNGDataProvider(CGDataProviderRef p, const CGFloat *decode, bool smooth, CGColorRenderingIntent intent) { return from(p, CFSTR("public.png")); }
