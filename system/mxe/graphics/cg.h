// Shared by the files of CoreGraphics. The code is written for MXE.
#pragma once
#include <CoreGraphics/CoreGraphics.h>
#include <CFRuntime.h>
#include <math.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#define PRIVATE __attribute__((visibility("hidden")))
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#define MAX2(a, b) ((a) > (b) ? (a) : (b))

// Defines the class of `struct Name`, its CFTypeID, retain and release.
#define CG_CLASS(Name, finalize, equal, hash) \
  static CFTypeID Name##_id; static pthread_once_t Name##_once = PTHREAD_ONCE_INIT; \
  static const CFRuntimeClass Name##_class = {0, #Name, NULL, NULL, finalize, equal, hash, NULL, NULL}; \
  static void Name##_register(void) { Name##_id = _CFRuntimeRegisterClass(&Name##_class); } \
  CFTypeID Name##GetTypeID(void) { pthread_once(&Name##_once, Name##_register); return Name##_id; }
#define CG_NEW(Name) ((struct Name *)_CFRuntimeCreateInstance(kCFAllocatorDefault, Name##GetTypeID(), sizeof(struct Name) - sizeof(CFRuntimeBase), NULL))
#define CG_COUNT(Name, Ref) Ref Name##Retain(Ref o) { if (o) CFRetain(o); return o; } void Name##Release(Ref o) { if (o) CFRelease(o); }

typedef struct { int x0, y0, x1, y1; } Box;
static inline Box box_and(Box a, Box b) { Box r = {MAX2(a.x0, b.x0), MAX2(a.y0, b.y0), MIN2(a.x1, b.x1), MIN2(a.y1, b.y1)}; if (r.x1 < r.x0) r.x1 = r.x0; if (r.y1 < r.y0) r.y1 = r.y0; return r; }
static inline bool box_empty(Box b) { return b.x0 >= b.x1 || b.y0 >= b.y1; }
PRIVATE Box box_around(CGRect r);

struct CGPath { CFRuntimeBase base; uint8_t *ops; CGPoint *points; size_t used, room, count, space; CGPoint start; };

// Lines without curves. `starts` holds the first point of each part, and one more.
typedef struct { CGPoint *p; size_t n, room; size_t *starts; bool *closed; size_t parts, slots; } Lines;
PRIVATE void lines_flatten(Lines *l, CGPathRef p, const CGAffineTransform *m, double tolerance);
PRIVATE void lines_dash(Lines *out, const Lines *in, double phase, const CGFloat *lengths, size_t n);
// Outlines whose union is the stroke, all turning the same way after `m`.
PRIVATE void lines_stroke(Lines *out, const Lines *in, const CGAffineTransform *m, double width, CGLineCap cap, CGLineJoin join, double miter, double tolerance);
PRIVATE void lines_free(Lines *l);

// Calls `row` for each row that is touched, with coverage from 0 to 255. NULL is 255 everywhere.
typedef void (*RowFunction)(void *info, int y, int x0, int x1, const uint8_t *cover);
PRIVATE void raster(const Lines *l, bool even_odd, bool smooth, Box clip, RowFunction row, void *info);

// Pixels are 0xAARRGGBB with premultiplied colours in sRGB.
typedef uint32_t Pixel;
static inline uint32_t mul255(uint32_t a, uint32_t b) { uint32_t t = a * b + 128; return (t + (t >> 8)) >> 8; }
static inline Pixel pixel_scale(Pixel p, uint32_t a) { uint32_t rb = (p & 0xFF00FF) * a + 0x800080, ag = ((p >> 8) & 0xFF00FF) * a + 0x800080; rb = ((rb + ((rb >> 8) & 0xFF00FF)) >> 8) & 0xFF00FF; ag = (ag + ((ag >> 8) & 0xFF00FF)) & 0xFF00FF00; return rb | ag; }
static inline Pixel pixel_make(double r, double g, double b, double a) {
#define UNIT(v) ((v) > 0 ? (v) < 1 ? (v) : 1 : 0)
  a = UNIT(a); return (Pixel)lrint(a * 255) << 24 | (Pixel)lrint(UNIT(r) * a * 255) << 16 | (Pixel)lrint(UNIT(g) * a * 255) << 8 | (Pixel)lrint(UNIT(b) * a * 255);
}

// profile.c
CFDataRef MXEProfileOf(CFStringRef name, bool gray);
struct CGColorSpace { CFRuntimeBase base; CGColorSpaceModel model; CFStringRef name; CFDataRef icc; CGColorSpaceRef under; bool linear, wide; size_t last; uint8_t *table; CGFloat white[3], range[4]; };
PRIVATE void space_to_srgb(CGColorSpaceRef s, const CGFloat *c, CGFloat rgb[3]);
PRIVATE CGColorSpaceRef space_shared(CGColorSpaceModel m);
struct CGColor { CFRuntimeBase base; CGColorSpaceRef space; CGPatternRef pattern; size_t count; CGFloat c[]; };
PRIVATE Pixel color_pixel(CGColorRef c, double alpha);
struct CGPattern { CFRuntimeBase base; void *info; CGRect bounds; CGAffineTransform m; CGFloat xstep, ystep; bool colored; CGPatternCallbacks f; };
// Loops over rows of pixels, done by the runtime (`runtime/src/sys/pixels.rs`).
typedef struct { const Pixel *source; const uint8_t *cover, *mask; Pixel solid; uint32_t alpha; } PixelsOver;
extern void mxe_pixels_over(Pixel *d, size_t n, const PixelsOver *o);
typedef struct { const Pixel *px; int32_t w, h, tiled, smooth; double x, y, dx, dy; } PixelsImage;
// The same over a whole block. The steps go from one row to the next.
typedef struct { const uint8_t *cover, *mask; size_t cover_row, mask_row; Pixel solid; } PixelsBlock;
extern void mxe_pixels_block(Pixel *d, size_t row, size_t w, size_t h, const PixelsBlock *b);
// Colours of a ramp of RAMP pixels along a row; bits of `ends`: also before and behind it.
extern void mxe_pixels_ramp(Pixel *o, size_t n, const Pixel *ramp, double t, double step, uint32_t ends);
// Softens the alpha of black pixels: three averages over 2r + 1 along and across.
extern void mxe_pixels_blur(Pixel *px, size_t w, size_t h, size_t r);
extern void mxe_pixels_image(const PixelsImage *i, size_t n, Pixel *o);
extern void mxe_pixels_halve(const Pixel *a, const Pixel *b, size_t w, uint32_t across, Pixel *o, size_t n);
enum { PIXELS_SWAPPED = 1, PIXELS_ALPHA_FIRST = 2, PIXELS_HAS_ALPHA = 4, PIXELS_MULTIPLIED = 8 };
extern void mxe_pixels_read(Pixel *o, const void *p, size_t n, uint32_t kind);
extern bool mxe_pixels_same(const Pixel *shown, const Pixel *p, size_t n, uint32_t extra);
#define RAMP 1024
struct CGGradient { CFRuntimeBase base; Pixel ramp[RAMP]; };
struct CGShading { CFRuntimeBase base; Pixel ramp[RAMP]; bool radial; CGPoint a, b; CGFloat ra, rb; uint32_t options; };

struct CGImage { CFRuntimeBase base; size_t w, h, bpc, bpp, row; CGColorSpaceRef space; CGBitmapInfo info; CGDataProviderRef provider; CGFloat *decode; bool mask, smooth; CGColorRenderingIntent intent; CGImageRef masked; CGFloat *hide; pthread_mutex_t lock; Pixel *px; bool given; /* px belongs to the provider */ };
// The decoded pixels, kept until the image goes. Alpha of a mask is what it paints.
PRIVATE const Pixel *image_pixels(CGImageRef i);
// Finished pixels of a picture, which are copied. `solid`: without their alpha.
CF_EXPORT CGImageRef _MXEImageOfPixels(const Pixel *p, size_t w, size_t h, bool solid);
// Whether such a picture has these pixels.
CF_EXPORT bool _MXEImageShows(CGImageRef i, const Pixel *p, size_t w, size_t h, bool solid);
PRIVATE CGImageRef image_from_pixels(const void *data, size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGColorSpaceRef s, CGBitmapInfo info);

struct CGDataConsumer { CFRuntimeBase base; void *info; CGDataConsumerCallbacks f; };

// A font file. CoreText uses the functions below too, so they are exported.
struct CGFont { CFRuntimeBase base; CFDataRef data; const uint8_t *p; size_t size, tables; uint32_t cmap; int glyphs, units, metrics, ascent, descent, leading, cap, x_height; bool long_loca; uint32_t glyf, glyf_size, loca, loca_size, hmtx, hmtx_size; struct { uint32_t at, size, chars, global, local_font; uint32_t *local; uint8_t *select; int fonts; } cff; CGPathRef *paths; struct Letters *letters; void *shaping; void (*shaping_free)(void *); /* of CoreText */ pthread_mutex_t lock; };
CF_EXPORT CGFontRef _MXEFontCreate(CFDataRef data, int index); // index: the font inside a collection
CF_EXPORT CGGlyph _MXEFontGlyph(CGFontRef f, uint32_t c);
CF_EXPORT int _MXEFontAdvance(CGFontRef f, CGGlyph g);
CF_EXPORT CGPathRef _MXEFontPath(CGFontRef f, CGGlyph g); // in units of the font, kept by it
CF_EXPORT const uint8_t *_MXEFontTable(CGFontRef f, uint32_t tag, size_t *size);
CF_EXPORT CFStringRef _MXEFontCopyName(CGFontRef f, int id);
CF_EXPORT CGFontRef (*_MXEFontNamed)(CFStringRef name); // set by CoreText, which knows the installed fonts
CF_EXPORT void _MXEContextDrawGlyphs(CGContextRef c, CGFontRef f, CGFloat size, CGAffineTransform m, CGFloat bold, const CGGlyph *g, const CGPoint *at, size_t n);
