// Sources and targets of data, and images.
#include "cg.h"
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

struct CGDataProvider { CFRuntimeBase base; CFDataRef data; void *info; const void *bytes; size_t size; CGDataProviderReleaseDataCallback done; int kind; CGDataProviderSequentialCallbacks s; CGDataProviderDirectCallbacks d; pthread_mutex_t lock; };
static void provider_free(CFTypeRef cf) { CGDataProviderRef p = (CGDataProviderRef)cf; if (p->data) CFRelease(p->data); if (p->kind == 0 && p->done) p->done(p->info, p->bytes, p->size); if (p->kind == 1 && p->s.releaseInfo) p->s.releaseInfo(p->info); if (p->kind == 2 && p->d.releaseInfo) p->d.releaseInfo(p->info); pthread_mutex_destroy(&p->lock); }
CG_CLASS(CGDataProvider, provider_free, NULL, NULL)
CG_COUNT(CGDataProvider, CGDataProviderRef)
static CGDataProviderRef provider(int kind, void *info) { CGDataProviderRef p = CG_NEW(CGDataProvider); p->kind = kind; p->info = info; pthread_mutex_init(&p->lock, NULL); return p; }
CGDataProviderRef CGDataProviderCreateWithData(void *info, const void *data, size_t size, CGDataProviderReleaseDataCallback f) { CGDataProviderRef p = provider(0, info); p->bytes = data; p->size = size; p->done = f; return p; }
CGDataProviderRef CGDataProviderCreateWithCFData(CFDataRef d) { if (!d) return NULL; CGDataProviderRef p = provider(3, NULL); p->data = CFDataCreateCopy(NULL, d); return p; }
CGDataProviderRef CGDataProviderCreateWithFilename(const char *path) {
  int fd = path ? open(path, O_RDONLY) : -1; struct stat st; CGDataProviderRef p = NULL; if (fd < 0) return NULL;
  if (!fstat(fd, &st) && S_ISREG(st.st_mode)) { CFMutableDataRef d = CFDataCreateMutable(NULL, 0); CFDataSetLength(d, st.st_size); size_t at = 0; ssize_t n; while (at < (size_t)st.st_size && (n = read(fd, CFDataGetMutableBytePtr(d) + at, (size_t)st.st_size - at)) > 0) at += (size_t)n; CFDataSetLength(d, (CFIndex)at); p = provider(3, NULL); p->data = d; }
  close(fd); return p;
}
CGDataProviderRef CGDataProviderCreateWithURL(CFURLRef u) { char path[4096]; return u && CFURLGetFileSystemRepresentation(u, true, (UInt8 *)path, sizeof path) ? CGDataProviderCreateWithFilename(path) : NULL; }
CGDataProviderRef CGDataProviderCreateSequential(void *info, const CGDataProviderSequentialCallbacks *f) { if (!f || !f->getBytes) return NULL; CGDataProviderRef p = provider(1, info); p->s = *f; return p; }
CGDataProviderRef CGDataProviderCreateDirect(void *info, off_t size, const CGDataProviderDirectCallbacks *f) { if (!f || size < 0 || (!f->getBytePointer && !f->getBytesAtPosition)) return NULL; CGDataProviderRef p = provider(2, info); p->size = (size_t)size; p->d = *f; return p; }
CFDataRef CGDataProviderCopyData(CGDataProviderRef p) {
  if (!p) return NULL; if (p->kind == 0) return CFDataCreate(NULL, p->bytes, (CFIndex)p->size); pthread_mutex_lock(&p->lock);
  if (!p->data) {
    CFMutableDataRef d = CFDataCreateMutable(NULL, 0);
    if (p->kind == 1) { if (p->s.rewind) p->s.rewind(p->info); UInt8 *b = malloc(65536); size_t n; while ((n = p->s.getBytes(p->info, b, 65536)) && n <= 65536) CFDataAppendBytes(d, b, (CFIndex)n); free(b); }
    else if (p->d.getBytePointer) { const void *b = p->d.getBytePointer(p->info); if (b) CFDataAppendBytes(d, b, (CFIndex)p->size); if (p->d.releaseBytePointer) p->d.releaseBytePointer(p->info, b); }
    else { CFDataSetLength(d, (CFIndex)p->size); size_t n = p->d.getBytesAtPosition(p->info, CFDataGetMutableBytePtr(d), 0, p->size); CFDataSetLength(d, (CFIndex)MIN2(n, p->size)); }
    p->data = d;
  }
  pthread_mutex_unlock(&p->lock); return CFRetain(p->data);
}

static void consumer_free(CFTypeRef cf) { CGDataConsumerRef c = (CGDataConsumerRef)cf; if (c->f.releaseConsumer) c->f.releaseConsumer(c->info); }
CG_CLASS(CGDataConsumer, consumer_free, NULL, NULL)
CG_COUNT(CGDataConsumer, CGDataConsumerRef)
CGDataConsumerRef CGDataConsumerCreate(void *info, const CGDataConsumerCallbacks *f) { if (!f || !f->putBytes) return NULL; CGDataConsumerRef c = CG_NEW(CGDataConsumer); c->info = info; c->f = *f; return c; }
static size_t to_data(void *d, const void *b, size_t n) { CFDataAppendBytes(d, b, (CFIndex)n); return n; }
static void drop(void *d) { CFRelease(d); }
CGDataConsumerRef CGDataConsumerCreateWithCFData(CFMutableDataRef d) { static const CGDataConsumerCallbacks f = {to_data, drop}; return d ? CGDataConsumerCreate((void *)CFRetain(d), &f) : NULL; }
static size_t to_file(void *f, const void *b, size_t n) { size_t at = 0; ssize_t k; while (at < n && (k = write((int)(intptr_t)f, (const char *)b + at, n - at)) > 0) at += (size_t)k; return at; }
static void close_file(void *f) { close((int)(intptr_t)f); }
CGDataConsumerRef CGDataConsumerCreateWithURL(CFURLRef u) { static const CGDataConsumerCallbacks f = {to_file, close_file}; char path[4096]; int fd = u && CFURLGetFileSystemRepresentation(u, true, (UInt8 *)path, sizeof path) ? open(path, O_WRONLY | O_CREAT | O_TRUNC, 0666) : -1; return fd < 0 ? NULL : CGDataConsumerCreate((void *)(intptr_t)fd, &f); }

// ---- Images

static void image_free(CFTypeRef cf) { CGImageRef i = (CGImageRef)cf; if (i->space) CFRelease(i->space); if (i->provider) CFRelease(i->provider); if (i->masked) CFRelease(i->masked); free(i->decode); free(i->hide); if (!i->given) free(i->px); pthread_mutex_destroy(&i->lock); }
CG_CLASS(CGImage, image_free, NULL, NULL)
CG_COUNT(CGImage, CGImageRef)
static size_t parts(CGImageRef i) { return i->mask ? 1 : CGColorSpaceGetNumberOfComponents(i->space); }
static void *copy(const void *p, size_t n) { if (!p) return NULL; void *q = malloc(n); memcpy(q, p, n); return q; }
CGImageRef CGImageCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGColorSpaceRef s, CGBitmapInfo info, CGDataProviderRef p, const CGFloat *decode, bool smooth, CGColorRenderingIntent intent) {
  uint32_t a = info & kCGBitmapAlphaInfoMask; bool fl = info & kCGBitmapFloatComponents; if (a == kCGImageAlphaOnly) s = NULL; else if (!s) return NULL;
  size_t n = CGColorSpaceGetNumberOfComponents(s) + (a != kCGImageAlphaNone); if (!w || !h || !p || w > 1 << 20 || h > 1 << 20 || a > kCGImageAlphaOnly || !(bpc == 1 || bpc == 2 || bpc == 4 || bpc == 8 || bpc == 16 || (bpc == 32 && fl)) || bpp > 256 || bpp < bpc * n || row < (w * bpp + 7) / 8 || row > (1 << 28)) return NULL;
  CGImageRef i = CG_NEW(CGImage); i->w = w; i->h = h; i->bpc = bpc; i->bpp = bpp; i->row = row; i->space = CGColorSpaceRetain(s); i->info = info; i->provider = CGDataProviderRetain(p); i->smooth = smooth; i->intent = intent; pthread_mutex_init(&i->lock, NULL); if (s) i->decode = copy(decode, parts(i) * 2 * sizeof(CGFloat)); return i;
}
CGImageRef CGImageMaskCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGDataProviderRef p, const CGFloat *decode, bool smooth) { CGImageRef i = CGImageCreate(w, h, bpc, bpp, row, space_shared(kCGColorSpaceModelMonochrome), 0, p, decode, smooth, 0); if (i) { i->mask = true; CGColorSpaceRelease(i->space); i->space = NULL; } return i; }
static CGImageRef variant(CGImageRef o, CGColorSpaceRef s) { CGImageRef i = CG_NEW(CGImage); i->w = o->w; i->h = o->h; i->bpc = o->bpc; i->bpp = o->bpp; i->row = o->row; i->space = CGColorSpaceRetain(s); i->info = o->info; i->provider = CGDataProviderRetain(o->provider); i->smooth = o->smooth; i->intent = o->intent; i->mask = o->mask; i->masked = CGImageRetain(o->masked); pthread_mutex_init(&i->lock, NULL); i->decode = copy(o->decode, parts(o) * 2 * sizeof(CGFloat)); i->hide = copy(o->hide, parts(o) * 2 * sizeof(CGFloat)); return i; }
CGImageRef CGImageCreateCopy(CGImageRef i) { return CGImageRetain(i); }
CGImageRef CGImageCreateCopyWithColorSpace(CGImageRef i, CGColorSpaceRef s) { return i && s && i->space && CGColorSpaceGetNumberOfComponents(s) == CGColorSpaceGetNumberOfComponents(i->space) ? variant(i, s) : NULL; }
CGImageRef CGImageCreateWithMask(CGImageRef o, CGImageRef m) { if (!o) return NULL; CGImageRef i = variant(o, o->space); CGImageRelease(i->masked); i->masked = CGImageRetain(m); return i; }
CGImageRef CGImageCreateWithMaskingColors(CGImageRef o, const CGFloat *c) { if (!o || !c || o->mask) return NULL; CGImageRef i = variant(o, o->space); free(i->hide); i->hide = copy(c, parts(i) * 2 * sizeof(CGFloat)); return i; }
CGImageRef image_from_pixels(const void *data, size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGColorSpaceRef s, CGBitmapInfo info) { CFDataRef d = CFDataCreate(NULL, data, (CFIndex)(row * h)); CGDataProviderRef p = CGDataProviderCreateWithCFData(d); CGImageRef i = CGImageCreate(w, h, bpc, bpp, row, s, info, p, NULL, true, 0); CFRelease(d); CGDataProviderRelease(p); return i; }
// Films need a block of the same size for each frame. A few wait for the next one, as
// the system would clear new memory each time.
static struct { pthread_mutex_t lock; size_t size; int count; void *free[3]; } blocks = {PTHREAD_MUTEX_INITIALIZER};
static void *block(size_t n) { void *p = NULL; pthread_mutex_lock(&blocks.lock); if (blocks.count && blocks.size == n) p = blocks.free[--blocks.count]; pthread_mutex_unlock(&blocks.lock); return p ? p : malloc(n); }
static void given(void *info, const void *p, size_t n) {
  void *old[3]; int k = 0; pthread_mutex_lock(&blocks.lock); if (blocks.size != n) { while (blocks.count) old[k++] = blocks.free[--blocks.count]; blocks.size = n; }
  if (blocks.count < 3) { blocks.free[blocks.count++] = (void *)p; p = NULL; } pthread_mutex_unlock(&blocks.lock); while (k) free(old[--k]); free((void *)p);
}
bool _MXEImageShows(CGImageRef i, const Pixel *p, size_t w, size_t h, bool solid) { return i && i->given && i->w == w && i->h == h && solid == ((i->info & kCGBitmapAlphaInfoMask) == kCGImageAlphaNoneSkipFirst) && mxe_pixels_same(i->px, p, w * h, solid ? 0xFF000000 : 0); }
CGImageRef _MXEImageOfPixels(const Pixel *p, size_t w, size_t h, bool solid) {
  Pixel *q = block(w * h * 4); if (!q) return NULL; if (solid) mxe_pixels_read(q, p, w * h, PIXELS_SWAPPED | PIXELS_ALPHA_FIRST); else memcpy(q, p, w * h * 4); CGDataProviderRef d = CGDataProviderCreateWithData(NULL, q, w * h * 4, given);
  CGImageRef i = CGImageCreate(w, h, 8, 32, w * 4, space_shared(kCGColorSpaceModelRGB), (solid ? kCGImageAlphaNoneSkipFirst : kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little, d, NULL, false, 0); CGDataProviderRelease(d); if (i) { i->px = q; i->given = true; } return i;
}
CGImageRef CGImageCreateWithImageInRect(CGImageRef o, CGRect r) {
  if (!o) return NULL; r = CGRectIntersection(CGRectIntegral(r), CGRectMake(0, 0, o->w, o->h)); if (CGRectIsEmpty(r)) return NULL; size_t x = (size_t)r.origin.x, y = (size_t)r.origin.y, w = (size_t)r.size.width, h = (size_t)r.size.height;
  const Pixel *px = image_pixels(o); if (!px) return NULL; Pixel *q = malloc(w * h * 4); for (size_t j = 0; j < h; j++) memcpy(q + j * w, px + (y + j) * o->w + x, w * 4);
  CGImageRef i; if (o->mask) { uint8_t *g = malloc(w * h); for (size_t k = 0; k < w * h; k++) g[k] = (uint8_t)(255 - (q[k] >> 24)); CFDataRef d = CFDataCreate(NULL, g, (CFIndex)(w * h)); CGDataProviderRef p = CGDataProviderCreateWithCFData(d); i = CGImageMaskCreate(w, h, 8, 8, w, p, NULL, o->smooth); CFRelease(d); CGDataProviderRelease(p); free(g); }
  else i = image_from_pixels(q, w, h, 8, 32, w * 4, space_shared(kCGColorSpaceModelRGB), kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
  free(q); return i;
}
bool CGImageIsMask(CGImageRef i) { return i && i->mask; }
bool CGImageGetShouldInterpolate(CGImageRef i) { return i && i->smooth; }
size_t CGImageGetWidth(CGImageRef i) { return i ? i->w : 0; }
size_t CGImageGetHeight(CGImageRef i) { return i ? i->h : 0; }
size_t CGImageGetBitsPerComponent(CGImageRef i) { return i ? i->bpc : 0; }
size_t CGImageGetBitsPerPixel(CGImageRef i) { return i ? i->bpp : 0; }
size_t CGImageGetBytesPerRow(CGImageRef i) { return i ? i->row : 0; }
CGColorSpaceRef CGImageGetColorSpace(CGImageRef i) { return i ? i->space : NULL; }
CGImageAlphaInfo CGImageGetAlphaInfo(CGImageRef i) { return i ? i->info & kCGBitmapAlphaInfoMask : 0; }
CGDataProviderRef CGImageGetDataProvider(CGImageRef i) { return i ? i->provider : NULL; }
const CGFloat *CGImageGetDecode(CGImageRef i) { return i ? i->decode : NULL; }
CGColorRenderingIntent CGImageGetRenderingIntent(CGImageRef i) { return i ? i->intent : 0; }
CGBitmapInfo CGImageGetBitmapInfo(CGImageRef i) { return i ? i->info : 0; }

// One value at a bit position, from 0 to 1. The bytes are in order already.
static double value(const uint8_t *p, size_t bit, size_t bpc, bool fl) {
  p += bit / 8; switch (bpc) {
    case 8: return *p / 255.0;
    case 16: { uint16_t v = (uint16_t)(p[0] << 8 | p[1]); if (!fl) return v / 65535.0; int e = v >> 10 & 31, m = v & 1023; double d = e == 31 ? 1 : e ? ldexp(1024 + m, e - 25) : ldexp(m, -24); return v >> 15 ? -d : d; }
    case 32: { uint32_t v = (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; float f; memcpy(&f, &v, 4); return isfinite(f) ? f : 0; }
    default: return (*p >> (8 - bpc - bit % 8) & ((1 << bpc) - 1)) / (double)((1 << bpc) - 1);
  }
}
const Pixel *image_pixels(CGImageRef i) {
  pthread_mutex_lock(&i->lock); if (i->px) { pthread_mutex_unlock(&i->lock); return i->px; }
  CFDataRef d = CGDataProviderCopyData(i->provider); size_t size = d ? (size_t)CFDataGetLength(d) : 0, n = parts(i), order = i->info & kCGBitmapByteOrderMask; const uint8_t *all = d ? CFDataGetBytePtr(d) : NULL; Pixel *px = calloc(i->w * i->h, 4); uint32_t a = i->info & kCGBitmapAlphaInfoMask;
  bool first = a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaFirst || a == kCGImageAlphaNoneSkipFirst, real = a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaPremultipliedLast || a == kCGImageAlphaFirst || a == kCGImageAlphaLast, pre = a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaPremultipliedLast, fl = i->info & kCGBitmapFloatComponents;
  bool plain = i->space && i->space->model == kCGColorSpaceModelRGB && !i->space->linear && !i->space->wide && i->bpc == 8 && i->bpp == 32 && !i->decode && !i->hide; size_t swap = order == kCGBitmapByteOrder32Little ? 3 : order == kCGBitmapByteOrder16Little ? 1 : 0;
  if (plain && px && swap != 1 && i->w * 4 <= i->row && size >= i->row * (i->h - 1) + i->w * 4) {
    uint32_t kind = (swap ? PIXELS_SWAPPED : 0) | (first ? PIXELS_ALPHA_FIRST : 0) | (real ? PIXELS_HAS_ALPHA : 0) | (pre ? PIXELS_MULTIPLIED : 0); for (size_t y = 0; y < i->h; y++) mxe_pixels_read(px + y * i->w, all + y * i->row, i->w, kind); size = 0;
  }
  bool gray = i->space && i->space->model == kCGColorSpaceModelIndexed; uint8_t *line = malloc(i->row + 8);
  for (size_t y = 0; y < i->h && px; y++) {
    size_t from = y * i->row; if (from >= size) break; memset(line, 0, i->row + 8); size_t have = MIN2(i->row, size - from); if (!swap) memcpy(line, all + from, have); else for (size_t k = 0; k < have; k++) if ((k ^ swap) < i->row + 8) line[k ^ swap] = all[from + k];
    Pixel *o = px + y * i->w;
    if (plain) { for (size_t x = 0; x < i->w; x++) { const uint8_t *p = line + 4 * x; uint32_t A = first ? p[0] : p[3], r = p[first], g = p[first + 1], b = p[first + 2]; if (!real) A = 255; Pixel v = A << 24 | r << 16 | g << 8 | b; o[x] = pre || A == 255 ? v : pixel_scale(v | 0xFF000000, A); if (pre && A < 255) { r = MIN2(r, A); g = MIN2(g, A); b = MIN2(b, A); o[x] = A << 24 | r << 16 | g << 8 | b; } } continue; }
    for (size_t x = 0; x < i->w; x++) {
      size_t bit = x * i->bpp; double alpha = 1; CGFloat v[8], c[3]; if (a == kCGImageAlphaOnly) { o[x] = pixel_make(0, 0, 0, value(line, bit, i->bpc, fl)); continue; }
      if (real) alpha = value(line, first ? bit : bit + n * i->bpc, i->bpc, fl); if (first) bit += i->bpc; bool hidden = i->hide != NULL;
      double most = i->bpc < 32 ? (double)((1ull << i->bpc) - 1) : 1;
      for (size_t k = 0; k < n; k++) { v[k] = value(line, bit + k * i->bpc, i->bpc, fl); if (hidden && (v[k] * most < i->hide[2 * k] - 1e-6 || v[k] * most > i->hide[2 * k + 1] + 1e-6)) hidden = false; if (pre && alpha > 0) v[k] = fmin(1, v[k] / alpha); if (i->decode) v[k] = i->decode[2 * k] + v[k] * (i->decode[2 * k + 1] - i->decode[2 * k]); else if (gray) v[k] = rint(v[k] * most); else if (i->space && i->space->model == kCGColorSpaceModelLab) v[k] = k ? i->space->range[2 * k - 2] + v[k] * (i->space->range[2 * k - 1] - i->space->range[2 * k - 2]) : v[k] * 100; }
      if (i->mask) { o[x] = pixel_make(0, 0, 0, 1 - v[0]); continue; }
      if (hidden) continue; space_to_srgb(i->space, v, c); o[x] = pixel_make(c[0], c[1], c[2], alpha);
    }
  }
  free(line); if (d) CFRelease(d);
  // The mask is stretched over the image. A gray image shows where it is light.
  if (i->masked && px) { CGImageRef m = i->masked; const Pixel *q = image_pixels(m); if (q) for (size_t y = 0; y < i->h; y++) for (size_t x = 0; x < i->w; x++) { Pixel v = q[(y * 2 + 1) * m->h / (2 * i->h) * m->w + (x * 2 + 1) * m->w / (2 * i->w)]; px[y * i->w + x] = pixel_scale(px[y * i->w + x], m->mask || !m->space ? v >> 24 : v >> 8 & 255); } }
  i->px = px; pthread_mutex_unlock(&i->lock); return px;
}
uint32_t CGImageGetByteOrderInfo(CGImageRef i) { return CGImageGetBitmapInfo(i) & 0x7000; } uint32_t CGImageGetPixelFormatInfo(CGImageRef i) { return CGImageGetBitmapInfo(i) & 0xf0000; }
