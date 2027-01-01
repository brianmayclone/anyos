// Drawing into bitmaps. All painting ends in `paint`: a source of colours, the
// coverage of a shape, the clip and a blend mode, one row at a time.
#include "letters.h"
#include <CoreGraphics/CGPDFContext.h>

typedef struct { int uses; Box box; uint8_t a[]; } Mask; // the part of a clip that is no rectangle
typedef struct { double fill[3], stroke[3], fill_alpha, stroke_alpha, blend; } Inks;
typedef struct State {
  struct State *under; CGAffineTransform ctm; Box clip; Mask *mask; CGColorRef fill, stroke, shadow; CGColorSpaceRef fill_space, stroke_space;
  double alpha, width, miter, phase, blur; CGSize offset, pattern; CGFloat *dash; size_t dashes; CGLineCap cap; CGLineJoin join; CGBlendMode blend; bool smooth; CGInterpolationQuality quality; CGFontRef font; double size, spacing; CGTextDrawingMode text;
  Inks sent; CGImageRef cut; CGRect cut_in; CGAffineTransform cut_by; // PDF: what the file knows, and the mask of `CGContextClipToMask`
} State;
typedef struct Surface { struct Surface *under; Pixel *px; Box box; State *first; } Surface; // a transparency layer
enum { ARGB, BYTES, GRAY, ALPHA };
struct CGContext {
  CFRuntimeBase base; State *s; Surface *top; CGMutablePathRef path; CGAffineTransform flip, matrix; bool allows;
  uint8_t *data; size_t w, h, bpc, bpp, row; CGColorSpaceRef space; uint32_t info; int format, r, g, b, a; bool own; CGBitmapContextReleaseDataCallback done; void *arg;
  struct Pdf *pdf; // draws into a file, there are no pixels
};
static void pdf_put(CGContextRef c, int code, const double *v, size_t n);
static void pdf_free(CGContextRef c);

static void mask_drop(Mask *m) { if (m && __atomic_sub_fetch(&m->uses, 1, __ATOMIC_ACQ_REL) == 0) free(m); }
static State *state_copy(State *o) {
  State *s = malloc(sizeof *s); *s = *o; s->under = o; if (s->mask) __atomic_add_fetch(&s->mask->uses, 1, __ATOMIC_RELAXED); CGColorRetain(s->fill); CGColorRetain(s->stroke); CGColorRetain(s->shadow); CGFontRetain(s->font); CGImageRetain(s->cut); CGColorSpaceRetain(s->fill_space); CGColorSpaceRetain(s->stroke_space);
  if (s->dash) { s->dash = malloc(s->dashes * sizeof(CGFloat)); memcpy(s->dash, o->dash, s->dashes * sizeof(CGFloat)); } return s;
}
static void state_free(State *s) { mask_drop(s->mask); CGImageRelease(s->cut); CGFontRelease(s->font); CGColorRelease(s->fill); CGColorRelease(s->stroke); CGColorRelease(s->shadow); CGColorSpaceRelease(s->fill_space); CGColorSpaceRelease(s->stroke_space); free(s->dash); free(s); }
static void context_free(CFTypeRef cf) { CGContextRef c = (CGContextRef)cf; if (c->pdf) pdf_free(c); while (c->s) { State *s = c->s; c->s = s->under; state_free(s); } while (c->top) { Surface *t = c->top; c->top = t->under; free(t->px); free(t); } CGPathRelease(c->path); CGColorSpaceRelease(c->space); if (c->own) free(c->data); else if (c->done) c->done(c->arg, c->data); }
CG_CLASS(CGContext, context_free, NULL, NULL)
CG_COUNT(CGContext, CGContextRef)

static void state_first(CGContextRef c) {
  size_t w = c->w, h = c->h; State *t = c->s = calloc(1, sizeof *t); t->ctm = c->matrix = CGAffineTransformIdentity; t->size = 1; t->clip = (Box){0, 0, (int)w, (int)h}; t->alpha = t->width = 1; t->miter = 10; t->smooth = true;
  t->fill_space = CGColorSpaceCreateDeviceGray(); t->stroke_space = CGColorSpaceCreateDeviceGray(); t->fill = CGColorCreate(t->fill_space, (CGFloat[]){0, 1}); t->stroke = CGColorRetain(t->fill);
}
CGContextRef CGBitmapContextCreateWithData(void *data, size_t w, size_t h, size_t bpc, size_t row, CGColorSpaceRef s, uint32_t info, CGBitmapContextReleaseDataCallback done, void *arg) {
  uint32_t a = info & kCGBitmapAlphaInfoMask, order = info & kCGBitmapByteOrderMask; int format; size_t bpp; int r = 0, g = 0, b = 0, al = -1;
  if (!w || !h || w > 65535 || h > 65535 || bpc != 8 || info & kCGBitmapFloatComponents) return NULL;
  if (a == kCGImageAlphaOnly) { format = ALPHA; bpp = 8; } else if (CGColorSpaceGetModel(s) == kCGColorSpaceModelMonochrome && a == kCGImageAlphaNone) { format = GRAY; bpp = 8; }
  else if (CGColorSpaceGetModel(s) == kCGColorSpaceModelRGB && (a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaPremultipliedLast || a == kCGImageAlphaNoneSkipFirst || a == kCGImageAlphaNoneSkipLast) && (order == 0 || order == kCGBitmapByteOrder32Big || order == kCGBitmapByteOrder32Little)) {
    bpp = 32; bool first = a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaNoneSkipFirst; int x = order == kCGBitmapByteOrder32Little ? 3 : 0; r = first ^ x; g = (first + 1) ^ x; b = (first + 2) ^ x; if (a == kCGImageAlphaPremultipliedFirst || a == kCGImageAlphaPremultipliedLast) al = (first ? 0 : 3) ^ x; format = first && x && al >= 0 ? ARGB : BYTES;
  } else return NULL;
  if (!row) row = data ? w * bpp / 8 : (w * bpp / 8 + 15) & ~15ull; if (row < w * bpp / 8) return NULL; bool own = !data; if (own && !(data = calloc(h, row))) return NULL;
  CGContextRef c = CG_NEW(CGContext); c->data = data; c->w = w; c->h = h; c->bpc = bpc; c->bpp = bpp; c->row = row; c->space = format == ALPHA ? NULL : CGColorSpaceRetain(s); c->info = info; c->format = format; c->r = r; c->g = g; c->b = b; c->a = al; c->own = own; c->done = done; c->arg = arg; c->allows = true;
  c->flip = CGAffineTransformMake(1, 0, 0, -1, 0, h); c->path = CGPathCreateMutable(); state_first(c); return c;
}
CGContextRef CGBitmapContextCreate(void *data, size_t w, size_t h, size_t bpc, size_t row, CGColorSpaceRef s, uint32_t info) { return CGBitmapContextCreateWithData(data, w, h, bpc, row, s, info, NULL, NULL); }
void *CGBitmapContextGetData(CGContextRef c) { return c ? c->data : NULL; }
size_t CGBitmapContextGetWidth(CGContextRef c) { return c ? c->w : 0; }
size_t CGBitmapContextGetHeight(CGContextRef c) { return c ? c->h : 0; }
size_t CGBitmapContextGetBitsPerComponent(CGContextRef c) { return c ? c->bpc : 0; }
size_t CGBitmapContextGetBitsPerPixel(CGContextRef c) { return c ? c->bpp : 0; }
size_t CGBitmapContextGetBytesPerRow(CGContextRef c) { return c ? c->row : 0; }
CGColorSpaceRef CGBitmapContextGetColorSpace(CGContextRef c) { return c ? c->space : NULL; }
CGImageAlphaInfo CGBitmapContextGetAlphaInfo(CGContextRef c) { return c ? c->info & kCGBitmapAlphaInfoMask : 0; }
CGBitmapInfo CGBitmapContextGetBitmapInfo(CGContextRef c) { return c ? c->info : 0; }
CGImageRef CGBitmapContextCreateImage(CGContextRef c) { return c ? image_from_pixels(c->data, c->w, c->h, c->bpc, c->bpp, c->row, c->space, c->info) : NULL; }

void CGContextSaveGState(CGContextRef c) { if (!c) return; if (c->pdf) pdf_put(c, 0, NULL, 0); c->s = state_copy(c->s); }
void CGContextRestoreGState(CGContextRef c) { if (!c || !c->s->under || (c->top && c->top->first == c->s)) return; if (c->pdf) pdf_put(c, 1, NULL, 0); State *s = c->s; c->s = s->under; state_free(s); }
void CGContextFlush(CGContextRef c) {}
void CGContextSynchronize(CGContextRef c) {}
void CGContextConcatCTM(CGContextRef c, CGAffineTransform t) { if (c) c->s->ctm = CGAffineTransformConcat(t, c->s->ctm); }
void CGContextSetCTM(CGContextRef c, CGAffineTransform t) { if (c) c->s->ctm = t; }
void CGContextSetBaseCTM(CGContextRef c, CGAffineTransform t) { } // patterns and shadows follow the size of the picture
void CGContextScaleCTM(CGContextRef c, CGFloat x, CGFloat y) { CGContextConcatCTM(c, CGAffineTransformMakeScale(x, y)); }
void CGContextTranslateCTM(CGContextRef c, CGFloat x, CGFloat y) { CGContextConcatCTM(c, CGAffineTransformMakeTranslation(x, y)); }
void CGContextRotateCTM(CGContextRef c, CGFloat a) { CGContextConcatCTM(c, CGAffineTransformMakeRotation(a)); }
CGAffineTransform CGContextGetCTM(CGContextRef c) { return c ? c->s->ctm : CGAffineTransformIdentity; }
CGAffineTransform CGContextGetUserSpaceToDeviceSpaceTransform(CGContextRef c) { return CGContextGetCTM(c); }
#define BACK CGAffineTransformInvert(CGContextGetCTM(c))
CGPoint CGContextConvertPointToDeviceSpace(CGContextRef c, CGPoint p) { return CGPointApplyAffineTransform(p, CGContextGetCTM(c)); }
CGPoint CGContextConvertPointToUserSpace(CGContextRef c, CGPoint p) { return CGPointApplyAffineTransform(p, BACK); }
CGSize CGContextConvertSizeToDeviceSpace(CGContextRef c, CGSize s) { return CGSizeApplyAffineTransform(s, CGContextGetCTM(c)); }
CGSize CGContextConvertSizeToUserSpace(CGContextRef c, CGSize s) { return CGSizeApplyAffineTransform(s, BACK); }
CGRect CGContextConvertRectToDeviceSpace(CGContextRef c, CGRect r) { return CGRectApplyAffineTransform(r, CGContextGetCTM(c)); }
CGRect CGContextConvertRectToUserSpace(CGContextRef c, CGRect r) { return CGRectApplyAffineTransform(r, BACK); }
#define SET(name, type, field) void name(CGContextRef c, type v) { if (c) c->s->field = v; }
SET(CGContextSetLineWidth, CGFloat, width) SET(CGContextSetLineCap, CGLineCap, cap) SET(CGContextSetLineJoin, CGLineJoin, join) SET(CGContextSetMiterLimit, CGFloat, miter) SET(CGContextSetBlendMode, CGBlendMode, blend) SET(CGContextSetInterpolationQuality, CGInterpolationQuality, quality) SET(CGContextSetShouldAntialias, bool, smooth) SET(CGContextSetPatternPhase, CGSize, pattern)
void CGContextSetAlpha(CGContextRef c, CGFloat a) { if (c) c->s->alpha = fmax(0, fmin(1, a)); }
void CGContextSetAllowsAntialiasing(CGContextRef c, bool v) { if (c) c->allows = v; }
void CGContextSetFlatness(CGContextRef c, CGFloat v) {}
void CGContextSetRenderingIntent(CGContextRef c, CGColorRenderingIntent i) {}
CGInterpolationQuality CGContextGetInterpolationQuality(CGContextRef c) { return c ? c->s->quality : 0; }
void CGContextSetLineDash(CGContextRef c, CGFloat phase, const CGFloat *v, size_t n) { if (!c) return; State *s = c->s; free(s->dash); s->dash = NULL; s->dashes = 0; double sum = 0; for (size_t i = 0; v && i < n; i++) sum += v[i]; if (!(sum > 0)) return; s->dash = malloc(n * sizeof *v); memcpy(s->dash, v, n * sizeof *v); s->dashes = n; s->phase = phase; }

// ---- Colours

static void set_color(CGColorRef *at, CGColorSpaceRef *space, CGColorRef v) { CGColorRef old = *at; *at = CGColorRetain(v); CGColorRelease(old); if (v) { CGColorSpaceRef o = *space; *space = CGColorSpaceRetain(v->space); CGColorSpaceRelease(o); } }
static void own_color(CGColorRef *at, CGColorSpaceRef *space, CGColorRef v) { if (v) set_color(at, space, v); CGColorRelease(v); }
static void set_space(CGColorRef *at, CGColorSpaceRef *space, CGColorSpaceRef s) { if (!s) return; CGFloat v[8] = {0}; size_t n = CGColorSpaceGetNumberOfComponents(s); v[n] = 1; if (s->model == kCGColorSpaceModelCMYK) v[3] = 1; if (s->model == kCGColorSpaceModelPattern) { CGColorSpaceRef o = *space; *space = CGColorSpaceRetain(s); CGColorSpaceRelease(o); return; } own_color(at, space, CGColorCreate(s, v)); }
#define BOTH(Fill, fill, space) \
  void CGContextSet##Fill##ColorWithColor(CGContextRef c, CGColorRef v) { if (c) set_color(&c->s->fill, &c->s->space, v); } \
  void CGContextSet##Fill##ColorSpace(CGContextRef c, CGColorSpaceRef s) { if (c) set_space(&c->s->fill, &c->s->space, s); } \
  void CGContextSet##Fill##Color(CGContextRef c, const CGFloat *v) { if (c) own_color(&c->s->fill, &c->s->space, CGColorCreate(c->s->space, v)); } \
  void CGContextSet##Fill##Pattern(CGContextRef c, CGPatternRef p, const CGFloat *v) { if (c) own_color(&c->s->fill, &c->s->space, CGColorCreateWithPattern(c->s->space, p, v)); } \
  void CGContextSetGray##Fill##Color(CGContextRef c, CGFloat g, CGFloat a) { if (c) own_color(&c->s->fill, &c->s->space, CGColorCreate(space_shared(0), (CGFloat[]){g, a})); } \
  void CGContextSetRGB##Fill##Color(CGContextRef c, CGFloat r, CGFloat g, CGFloat b, CGFloat a) { if (c) own_color(&c->s->fill, &c->s->space, CGColorCreate(space_shared(1), (CGFloat[]){r, g, b, a})); } \
  void CGContextSetCMYK##Fill##Color(CGContextRef x, CGFloat c, CGFloat m, CGFloat y, CGFloat k, CGFloat a) { if (x) own_color(&x->s->fill, &x->s->space, CGColorCreate(space_shared(2), (CGFloat[]){c, m, y, k, a})); }
BOTH(Fill, fill, fill_space)
BOTH(Stroke, stroke, stroke_space)
void CGContextSetShadowWithColor(CGContextRef c, CGSize o, CGFloat blur, CGColorRef v) { if (!c) return; State *s = c->s; CGColorRetain(v); CGColorRelease(s->shadow); s->shadow = v; s->offset = o; s->blur = fmax(0, blur); }
void CGContextSetShadow(CGContextRef c, CGSize o, CGFloat blur) { CGColorRef v = CGColorCreateGenericGray(0, 1.0 / 3); CGContextSetShadowWithColor(c, o, blur, v); CGColorRelease(v); }

// ---- Blending

#define A_(p) ((p) >> 24)
static inline Pixel over(Pixel s, Pixel d) { uint32_t a = 255 - A_(s); return a == 0 ? s : s + pixel_scale(d, a); }
static double lum(const double *c) { return 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]; }
static double sat(const double *c) { return fmax(c[0], fmax(c[1], c[2])) - fmin(c[0], fmin(c[1], c[2])); }
static void set_lum(double *c, double l) { double d = l - lum(c); for (int i = 0; i < 3; i++) c[i] += d; double n = fmin(c[0], fmin(c[1], c[2])), x = fmax(c[0], fmax(c[1], c[2])); if (n < 0) for (int i = 0; i < 3; i++) c[i] = l + (c[i] - l) * l / (l - n); if (x > 1) for (int i = 0; i < 3; i++) c[i] = l + (c[i] - l) * (1 - l) / (x - l); }
static void set_sat(double *c, double s) { double n = fmin(c[0], fmin(c[1], c[2])), x = fmax(c[0], fmax(c[1], c[2])); for (int i = 0; i < 3; i++) c[i] = x > n ? (c[i] - n) * s / (x - n) : 0; }
static double mix(CGBlendMode m, double b, double s) {
  switch (m) {
    case kCGBlendModeMultiply: return b * s; case kCGBlendModeScreen: return b + s - b * s; case kCGBlendModeOverlay: return mix(kCGBlendModeHardLight, s, b); case kCGBlendModeDarken: return fmin(b, s); case kCGBlendModeLighten: return fmax(b, s);
    case kCGBlendModeColorDodge: return b == 0 ? 0 : s >= 1 ? 1 : fmin(1, b / (1 - s)); case kCGBlendModeColorBurn: return b >= 1 ? 1 : s <= 0 ? 0 : 1 - fmin(1, (1 - b) / s); case kCGBlendModeHardLight: return s <= 0.5 ? b * 2 * s : b + (2 * s - 1) - b * (2 * s - 1);
    case kCGBlendModeSoftLight: return s <= 0.5 ? b - (1 - 2 * s) * b * (1 - b) : b + (2 * s - 1) * ((b <= 0.25 ? ((16 * b - 12) * b + 4) * b : sqrt(b)) - b);
    case kCGBlendModeDifference: return fabs(b - s); case kCGBlendModeExclusion: return b + s - 2 * b * s; default: return s;
  }
}
static Pixel blend(CGBlendMode m, Pixel s, Pixel d) {
  uint32_t a = A_(s), b = A_(d);
  switch (m) {
    case kCGBlendModeNormal: return over(s, d); case kCGBlendModeClear: return 0; case kCGBlendModeCopy: return s; case kCGBlendModeSourceIn: return pixel_scale(s, b); case kCGBlendModeSourceOut: return pixel_scale(s, 255 - b); case kCGBlendModeDestinationOver: return over(d, s); case kCGBlendModeDestinationIn: return pixel_scale(d, a); case kCGBlendModeDestinationOut: return pixel_scale(d, 255 - a);
    case kCGBlendModeSourceAtop: return pixel_scale(s, b) + pixel_scale(d, 255 - a); case kCGBlendModeDestinationAtop: return pixel_scale(d, a) + pixel_scale(s, 255 - b); case kCGBlendModeXOR: return pixel_scale(s, 255 - b) + pixel_scale(d, 255 - a);
    case kCGBlendModePlusLighter: { Pixel r = 0; for (int i = 0; i < 32; i += 8) r |= MIN2(255u, (s >> i & 255) + (d >> i & 255)) << i; return r; }
    case kCGBlendModePlusDarker: { uint32_t A = MIN2(255u, a + b); Pixel r = A << 24; for (int i = 0; i < 24; i += 8) { int v = (int)A - (int)(a - (s >> i & 255)) - (int)(b - (d >> i & 255)); r |= (Pixel)MAX2(0, v) << i; } return r; }
    default: break;
  }
  if (!a) return d; if (!b) return s; double S[3], D[3], R[3], sa = a / 255.0, da = b / 255.0; for (int i = 0; i < 3; i++) { S[i] = (s >> (16 - 8 * i) & 255) / (double)a; D[i] = (d >> (16 - 8 * i) & 255) / (double)b; }
  switch (m) {
    case kCGBlendModeHue: memcpy(R, S, sizeof R); set_sat(R, sat(D)); set_lum(R, lum(D)); break; case kCGBlendModeSaturation: memcpy(R, D, sizeof R); set_sat(R, sat(S)); set_lum(R, lum(D)); break;
    case kCGBlendModeColor: memcpy(R, S, sizeof R); set_lum(R, lum(D)); break; case kCGBlendModeLuminosity: memcpy(R, D, sizeof R); set_lum(R, lum(S)); break;
    default: for (int i = 0; i < 3; i++) R[i] = mix(m, D[i], S[i]);
  }
  double A = sa + da - sa * da; for (int i = 0; i < 3; i++) R[i] = ((1 - sa) * da * D[i] + (1 - da) * sa * S[i] + sa * da * R[i]) / A; return pixel_make(R[0], R[1], R[2], A);
}

// ---- Rows of pixels

static void load(CGContextRef c, int y, int x, int n, Pixel *o) {
  const uint8_t *p = c->data + (size_t)y * c->row + (size_t)x * c->bpp / 8;
  if (c->format == GRAY) for (int i = 0; i < n; i++) o[i] = 0xFF000000 | p[i] * 0x10101u; else if (c->format == ALPHA) for (int i = 0; i < n; i++) o[i] = (Pixel)p[i] << 24;
  else for (int i = 0; i < n; i++, p += 4) o[i] = (Pixel)(c->a < 0 ? 255 : p[c->a]) << 24 | (Pixel)p[c->r] << 16 | (Pixel)p[c->g] << 8 | p[c->b];
}
static void store(CGContextRef c, int y, int x, int n, const Pixel *o) {
  uint8_t *p = c->data + (size_t)y * c->row + (size_t)x * c->bpp / 8;
  if (c->format == GRAY) for (int i = 0; i < n; i++) p[i] = (uint8_t)(((o[i] >> 16 & 255) * 54 + (o[i] >> 8 & 255) * 183 + (o[i] & 255) * 19) >> 8); else if (c->format == ALPHA) for (int i = 0; i < n; i++) p[i] = (uint8_t)(o[i] >> 24);
  else for (int i = 0; i < n; i++, p += 4) { p[c->r] = (uint8_t)(o[i] >> 16); p[c->g] = (uint8_t)(o[i] >> 8); p[c->b] = (uint8_t)o[i]; if (c->a >= 0) p[c->a] = (uint8_t)(o[i] >> 24); }
}
typedef struct Source { void (*row)(const struct Source *s, int x, int y, int n, Pixel *out); Pixel solid; const Pixel *px; int w, h; bool smooth, tiled; CGAffineTransform back; const Pixel *ramp; bool radial; CGPoint a, b; double ra, rb; uint32_t options; uint32_t alpha; bool recolor; } Source;
typedef struct { CGContextRef c; const Source *src; Pixel *line, *under; CGBlendMode mode; } Paint;
static void paint(void *info, int y, int x0, int x1, const uint8_t *cover) {
  Paint *p = info; CGContextRef c = p->c; State *s = c->s; Surface *t = c->top; int n = x1 - x0; const uint8_t *mask = s->mask ? s->mask->a + (size_t)(y - s->mask->box.y0) * (size_t)(s->mask->box.x1 - s->mask->box.x0) + (x0 - s->mask->box.x0) : NULL;
  Pixel *d = t ? t->px + (size_t)(y - t->box.y0) * (size_t)(t->box.x1 - t->box.x0) + (x0 - t->box.x0) : c->format == ARGB && !((uintptr_t)(c->data + c->row) & 3) ? (Pixel *)(void *)(c->data + (size_t)y * c->row) + x0 : NULL, *to = d; if (!d) { d = p->under; load(c, y, x0, n, d); }
  const Source *src = p->src; if (src->row) src->row(src, x0, y, n, p->line);
  if (p->mode == kCGBlendModeNormal) { mxe_pixels_over(d, (size_t)n, &(PixelsOver){src->row ? p->line : NULL, cover, mask, src->solid, src->alpha}); if (!to) store(c, y, x0, n, d); return; }
  if (src->row) { if (src->alpha < 255) for (int i = 0; i < n; i++) p->line[i] = pixel_scale(p->line[i], src->alpha); }
  for (int i = 0; i < n; i++) {
    uint32_t v = cover ? cover[i] : 255; if (mask) v = mul255(v, mask[i]); if (!v) continue; Pixel q = src->row ? p->line[i] : src->solid;
    Pixel r = blend(p->mode, q, d[i]); d[i] = v == 255 ? r : pixel_scale(r, v) + pixel_scale(d[i], 255 - v);
  }
  if (!to) store(c, y, x0, n, d);
}
static void paint_begin(Paint *p, CGContextRef c, const Source *s) { size_t n = (size_t)(c->s->clip.x1 - c->s->clip.x0) + 1; *p = (Paint){c, s, malloc(n * 8), NULL, c->s->blend}; p->under = p->line + n; }
static void paint_lines(CGContextRef c, const Lines *l, bool eo, const Source *s) { if (c->pdf || box_empty(c->s->clip)) return; Paint p; paint_begin(&p, c, s); raster(l, eo, c->s->smooth && c->allows, c->s->clip, paint, &p); free(p.line); }
static void paint_box(CGContextRef c, Box b, const Source *s) { b = box_and(b, c->s->clip); if (c->pdf || box_empty(b)) return; Paint p; paint_begin(&p, c, s); for (int y = b.y0; y < b.y1; y++) paint(&p, y, b.x0, b.x1, NULL); free(p.line); }

// ---- PDF
//
// Operations go into the file as they are, in the space of the page. What it has no
// words for, patterns and masks, is painted into a picture first.

typedef struct Output Output; typedef struct File File;
extern Output *mxe_pdf_new(void); extern void mxe_pdf_new_page(Output *o, const double media[4]); extern void mxe_pdf_put(Output *o, int code, const double *v, size_t n); extern void mxe_pdf_put_picture(Output *o, size_t w, size_t h, const Pixel *px, int stencil);
extern size_t mxe_pdf_letter(Output *o, const void *font, uint32_t g), mxe_pdf_new_letter(Output *o, const void *font, uint32_t g, const double *v, size_t n); extern void mxe_pdf_place(Output *o, size_t letter, const double m[6]);
extern File *mxe_pdf_finish(Output *o, const char *title, size_t n, const void **data, size_t *size); extern void mxe_pdf_finished(File *f);
enum { DETAIL = 3 }; // pixels per point of what becomes a picture
struct Pdf { Output *out; CGDataConsumerRef to; CGRect media; CFMutableSetRef fonts; char *title; bool page; };

static void pdf_put(CGContextRef c, int code, const double *v, size_t n) { if (c->pdf->out && c->pdf->page) mxe_pdf_put(c->pdf->out, code, v, n); }
static void pdf_matrix(CGContextRef c, CGAffineTransform m) { pdf_put(c, 2, (double[]){m.a, m.b, m.c, m.d, m.tx, m.ty}, 6); }
static void pdf_ink(CGContextRef c, CGColorRef v, bool stroke) {
  CGFloat rgb[3] = {0}; if (v && !v->pattern) space_to_srgb(v->space, v->c, rgb); double a = (v ? CGColorGetAlpha(v) : 1) * c->s->alpha; Inks *k = &c->s->sent; double *old = stroke ? k->stroke : k->fill, *olda = stroke ? &k->stroke_alpha : &k->fill_alpha;
  if (memcmp(old, rgb, sizeof rgb)) { memcpy(old, rgb, sizeof rgb); pdf_put(c, stroke ? 9 : 8, rgb, 3); } if (*olda != a) { *olda = a; pdf_put(c, stroke ? 11 : 10, &a, 1); }
}
static void pdf_alpha(CGContextRef c, double a) { if (c->s->sent.fill_alpha != a) { c->s->sent.fill_alpha = a; pdf_put(c, 10, &a, 1); } }
static void pdf_blend(CGContextRef c) { double m = c->s->blend <= kCGBlendModeLuminosity ? c->s->blend : 0; if (c->s->sent.blend != m) { c->s->sent.blend = m; pdf_put(c, 12, &m, 1); } }
// The first number is for the rule of filling.
static double *pdf_words(CGPathRef p, bool eo, size_t *n) {
  double *w = malloc((p->used * 7 + 1) * sizeof *w); size_t k = 0; w[k++] = eo; const CGPoint *q = p->points; CGPoint last = {0, 0}, start = last;
  for (size_t i = 0; i < p->used; i++) switch (p->ops[i]) {
    case kCGPathElementMoveToPoint: case kCGPathElementAddLineToPoint: w[k++] = p->ops[i] == kCGPathElementAddLineToPoint; w[k++] = q->x; w[k++] = q->y; last = *q++; if (p->ops[i] == kCGPathElementMoveToPoint) start = last; break;
    case kCGPathElementAddQuadCurveToPoint: w[k++] = 2; w[k++] = last.x + (q[0].x - last.x) * 2 / 3; w[k++] = last.y + (q[0].y - last.y) * 2 / 3; w[k++] = q[1].x + (q[0].x - q[1].x) * 2 / 3; w[k++] = q[1].y + (q[0].y - q[1].y) * 2 / 3; w[k++] = q[1].x; w[k++] = q[1].y; last = q[1]; q += 2; break;
    case kCGPathElementAddCurveToPoint: w[k++] = 2; for (int j = 0; j < 3; j++) { w[k++] = q[j].x; w[k++] = q[j].y; } last = q[2]; q += 3; break; default: w[k++] = 3; last = start; }
  *n = k; return w;
}
static void pdf_path(CGContextRef c, int code, CGPathRef p, bool eo) { size_t n; double *w = pdf_words(p, eo, &n); pdf_put(c, code, w, n); free(w); }
static void pdf_picture(CGContextRef c, CGAffineTransform m, size_t w, size_t h, const Pixel *px, bool stencil) { if (!c->pdf->out || !c->pdf->page) return; pdf_put(c, 0, NULL, 0); pdf_matrix(c, m); mxe_pdf_put_picture(c->pdf->out, w, h, px, stencil); pdf_put(c, 1, NULL, 0); }
// A bitmap for `area` of the page with the state of `c`, to be drawn in place of it.
static CGContextRef pdf_paint(CGContextRef c, CGRect area, CGRect *used) {
  Box b = c->s->clip; CGRect all = CGRectApplyAffineTransform(CGRectMake(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0), CGAffineTransformInvert(c->flip)); area = CGRectIntersection(CGRectIntegral(area), all); if (CGRectIsEmpty(area)) return NULL;
  size_t w = (size_t)ceil(area.size.width * DETAIL), h = (size_t)ceil(area.size.height * DETAIL); CGContextRef t = CGBitmapContextCreate(NULL, w, h, 8, w * 4, space_shared(1), kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); if (!t) return NULL;
  state_free(t->s); State *s = t->s = state_copy(c->s); s->under = NULL; mask_drop(s->mask); s->mask = NULL; CGColorRelease(s->shadow); s->shadow = NULL; s->blend = kCGBlendModeNormal; s->clip = (Box){0, 0, (int)w, (int)h};
  t->matrix = c->matrix; t->flip = CGAffineTransformMake(DETAIL, 0, 0, -DETAIL, -area.origin.x * DETAIL, CGRectGetMaxY(area) * DETAIL); *used = area; if (s->cut) { CGAffineTransform m = s->ctm; s->ctm = s->cut_by; CGContextClipToMask(t, s->cut_in, s->cut); s->ctm = m; } return t;
}
static void pdf_painted(CGContextRef c, CGContextRef t, CGRect area) { pdf_blend(c); pdf_alpha(c, 1); pdf_picture(c, CGAffineTransformMake((double)t->w / DETAIL, 0, 0, (double)t->h / DETAIL, area.origin.x, CGRectGetMaxY(area) - (double)t->h / DETAIL), t->w, t->h, (const Pixel *)(const void *)t->data, false); CGContextRelease(t); }
#define PAINTED(area, draw) do { CGRect used_; CGContextRef t = pdf_paint(c, area, &used_); if (t) { draw; pdf_painted(c, t, used_); } } while (0)

static void draw(CGContextRef c, CGPathRef device, CGPathRef user, CGPathDrawingMode m);
static bool pdf_plain(CGContextRef c) { return !c->s->cut && c->s->blend < kCGBlendModeClear + 2 && c->s->blend != kCGBlendModeClear; }
static void pdf_draw(CGContextRef c, CGPathRef device, CGPathRef user, CGPathDrawingMode m) {
  State *s = c->s; if (box_empty(s->clip) || s->blend == kCGBlendModeClear) return; bool fill = m != kCGPathStroke, line = m >= kCGPathStroke; double reach = line ? s->width * MAX2(1, s->miter) * MAX2(hypot(s->ctm.a, s->ctm.b), hypot(s->ctm.c, s->ctm.d)) : 0;
  if (!pdf_plain(c) || (fill && s->fill && s->fill->pattern) || (line && s->stroke && s->stroke->pattern)) { PAINTED(CGRectInset(CGPathGetBoundingBox(device), -reach, -reach), draw(t, device, user, m)); return; }
  pdf_blend(c); if (fill) { pdf_ink(c, s->fill, false); pdf_path(c, 13, device, m == kCGPathEOFill || m == kCGPathEOFillStroke); } if (!line || s->ctm.a * s->ctm.d - s->ctm.b * s->ctm.c == 0) return;
  pdf_ink(c, s->stroke, true); pdf_put(c, 0, NULL, 0); pdf_matrix(c, s->ctm); pdf_put(c, 3, &s->width, 1); if (s->cap) pdf_put(c, 4, (double[]){s->cap}, 1); if (s->join) pdf_put(c, 5, (double[]){s->join}, 1); if (s->miter != 10) pdf_put(c, 6, &s->miter, 1);
  if (s->dashes) { double *v = malloc((s->dashes + 1) * sizeof *v); v[0] = s->phase; memcpy(v + 1, s->dash, s->dashes * sizeof *v); pdf_put(c, 7, v, s->dashes + 1); free(v); } pdf_path(c, 14, user, false); pdf_put(c, 1, NULL, 0);
}
static void pdf_ramp(CGContextRef c, const Pixel *ramp, bool radial, CGPoint a, double ra, CGPoint b, double rb, uint32_t o) {
  enum { STEPS = 256 }; double v[8 + 3 * STEPS]; size_t n = radial ? 6 : 4; if (radial) memcpy(v, (double[]){a.x, a.y, ra, b.x, b.y, rb}, 6 * sizeof *v); else memcpy(v, (double[]){a.x, a.y, b.x, b.y}, 4 * sizeof *v); v[n++] = (o & kCGGradientDrawsBeforeStartLocation) != 0; v[n++] = (o & kCGGradientDrawsAfterEndLocation) != 0;
  for (int i = 0; i < STEPS; i++) { Pixel p = ramp[i * (RAMP - 1) / (STEPS - 1)]; for (int k = 16; k >= 0; k -= 8) v[n++] = (p >> k & 255) / 255.0; } pdf_blend(c); pdf_alpha(c, c->s->alpha); pdf_put(c, 0, NULL, 0); pdf_matrix(c, c->s->ctm); pdf_put(c, radial ? 18 : 17, v, n); pdf_put(c, 1, NULL, 0);
}
// Letters are kept once for the whole file.
static void pdf_letter(CGContextRef c, CGFontRef f, CGGlyph g, CGPathRef p, CGAffineTransform m) {
  struct Pdf *d = c->pdf; if (!d->out || !d->page) return; size_t k = mxe_pdf_letter(d->out, f, g); if (!k) { CFSetAddValue(d->fonts, f); size_t n; double *w = pdf_words(p, false, &n); k = mxe_pdf_new_letter(d->out, f, g, w + 1, n - 1); free(w); }
  pdf_blend(c); pdf_ink(c, c->s->fill, false); mxe_pdf_place(d->out, k, (double[]){m.a, m.b, m.c, m.d, m.tx, m.ty});
}

static CGRect media_box(CGRect r) { r = CGRectStandardize(r); return CGRectIsNull(r) || !(r.size.width >= 1 && r.size.height >= 1 && r.size.width <= 14400 && r.size.height <= 14400) ? CGRectMake(0, 0, 612, 792) : r; }
static void pdf_begin(CGContextRef c, CGRect r) {
  struct Pdf *d = c->pdf; if (!d->out) return; while (c->top) { Surface *t = c->top; c->top = t->under; free(t); } while (c->s) { State *s = c->s; c->s = s->under; state_free(s); } r = media_box(r); c->w = (size_t)ceil(r.size.width); c->h = (size_t)ceil(r.size.height); c->flip = CGAffineTransformMake(1, 0, 0, -1, -r.origin.x, CGRectGetMaxY(r));
  state_first(c); c->s->sent.fill_alpha = c->s->sent.stroke_alpha = 1; CGContextBeginPath(c); mxe_pdf_new_page(d->out, (double[]){CGRectGetMinX(r), CGRectGetMinY(r), CGRectGetMaxX(r), CGRectGetMaxY(r)}); d->page = true;
}
CGContextRef CGPDFContextCreate(CGDataConsumerRef to, const CGRect *media, CFDictionaryRef info) {
  if (!to) return NULL; CGContextRef c = CG_NEW(CGContext); struct Pdf *d = c->pdf = calloc(1, sizeof *d); d->out = mxe_pdf_new(); d->to = CGDataConsumerRetain(to); d->media = media_box(media ? *media : CGRectNull); d->fonts = CFSetCreateMutable(NULL, 0, &kCFTypeSetCallBacks); c->w = (size_t)ceil(d->media.size.width); c->h = (size_t)ceil(d->media.size.height);
  CFTypeRef t = info ? CFDictionaryGetValue(info, kCGPDFContextTitle) : NULL; if (t && CFGetTypeID(t) == CFStringGetTypeID()) { CFIndex n = CFStringGetMaximumSizeForEncoding(CFStringGetLength(t), kCFStringEncodingUTF8) + 1; d->title = malloc((size_t)n); if (!CFStringGetCString(t, d->title, n, kCFStringEncodingUTF8)) d->title[0] = 0; }
  c->allows = true; c->path = CGPathCreateMutable(); c->flip = CGAffineTransformMake(1, 0, 0, -1, -d->media.origin.x, CGRectGetMaxY(d->media)); state_first(c); return c;
}
CGContextRef CGPDFContextCreateWithURL(CFURLRef u, const CGRect *media, CFDictionaryRef info) { CGDataConsumerRef to = u ? CGDataConsumerCreateWithURL(u) : NULL; CGContextRef c = CGPDFContextCreate(to, media, info); CGDataConsumerRelease(to); return c; }
void CGPDFContextBeginPage(CGContextRef c, CFDictionaryRef info) { if (!c || !c->pdf) return; CGRect r = c->pdf->media; CFTypeRef v = info ? CFDictionaryGetValue(info, kCGPDFContextMediaBox) : NULL; if (v && CFGetTypeID(v) == CFDataGetTypeID() && CFDataGetLength(v) == sizeof r) memcpy(&r, CFDataGetBytePtr(v), sizeof r); pdf_begin(c, r); }
void CGPDFContextEndPage(CGContextRef c) { if (c && c->pdf) c->pdf->page = false; }
void CGContextBeginPage(CGContextRef c, const CGRect *media) { if (c && c->pdf) pdf_begin(c, media ? *media : c->pdf->media); }
void CGContextEndPage(CGContextRef c) { CGPDFContextEndPage(c); }
void CGPDFContextClose(CGContextRef c) {
  if (!c || !c->pdf || !c->pdf->out) return; struct Pdf *d = c->pdf; const void *data; size_t n; d->page = false; File *f = mxe_pdf_finish(d->out, d->title, d->title ? strlen(d->title) : 0, &data, &n); d->out = NULL; if (d->to->f.putBytes) d->to->f.putBytes(d->to->info, data, n); mxe_pdf_finished(f); CGDataConsumerRelease(d->to); d->to = NULL;
}
static void pdf_free(CGContextRef c) { CGPDFContextClose(c); CFRelease(c->pdf->fonts); free(c->pdf->title); free(c->pdf); }
void CGPDFContextSetURLForRect(CGContextRef c, CFURLRef u, CGRect r) {}
void CGPDFContextAddDestinationAtPoint(CGContextRef c, CFStringRef name, CGPoint p) {}
void CGPDFContextSetDestinationForRect(CGContextRef c, CFStringRef name, CGRect r) {}
void CGPDFContextAddDocumentMetadata(CGContextRef c, CFDataRef d) {}
#define KEY(name) const CFStringRef name = CFSTR(#name);
KEY(kCGPDFContextMediaBox) KEY(kCGPDFContextCropBox) KEY(kCGPDFContextBleedBox) KEY(kCGPDFContextTrimBox) KEY(kCGPDFContextArtBox) KEY(kCGPDFContextTitle) KEY(kCGPDFContextAuthor) KEY(kCGPDFContextSubject) KEY(kCGPDFContextKeywords) KEY(kCGPDFContextCreator)
KEY(kCGPDFContextOwnerPassword) KEY(kCGPDFContextUserPassword) KEY(kCGPDFContextEncryptionKeyLength) KEY(kCGPDFContextAllowsPrinting) KEY(kCGPDFContextAllowsCopying) KEY(kCGPDFContextOutputIntent) KEY(kCGPDFContextOutputIntents)

// ---- Layers and shadows

static void layer_begin(CGContextRef c, Box b) {
  if (c->pdf) { pdf_blend(c); pdf_alpha(c, c->s->alpha); pdf_put(c, 20, NULL, 0); } Surface *t = calloc(1, sizeof *t); t->box = b; if (!c->pdf) t->px = calloc(MAX2(1, (size_t)(b.x1 - b.x0) * (size_t)(b.y1 - b.y0)), 4); t->under = c->top; c->top = t; State *s = c->s = state_copy(c->s); mask_drop(s->mask); s->mask = NULL; s->clip = b; s->alpha = 1; s->blend = kCGBlendModeNormal; CGColorRelease(s->shadow); s->shadow = NULL; t->first = s; s->sent.fill_alpha = s->sent.stroke_alpha = 1; s->sent.blend = 0;
}
static void surface_row(const Source *s, int x, int y, int n, Pixel *o) { x -= (int)s->a.x; y -= (int)s->a.y; if (y >= 0 && y < s->h && x >= 0 && x + n <= s->w) { memcpy(o, s->px + (size_t)y * (size_t)s->w + x, (size_t)n * 4); return; } for (int i = 0; i < n; i++) o[i] = x + i >= 0 && x + i < s->w && y >= 0 && y < s->h ? s->px[(size_t)y * (size_t)s->w + (size_t)(x + i)] : 0; }
static int blur_radius(double sigma) { return (int)lrint((sqrt(4 * sigma * sigma + 1) - 1) / 2); }
// The part of a surface that something was painted to, from its corner.
static Box painted(const Surface *t) {
  int w = t->box.x1 - t->box.x0, h = t->box.y1 - t->box.y0; Box b = {w, h, 0, 0};
  for (int y = 0; y < h; y++) {
    const Pixel *p = t->px + (size_t)y * (size_t)w; int a = 0, e = w; uint64_t two;
    while (a + 2 <= w && (memcpy(&two, p + a, 8), !two)) a += 2; while (a < w && !p[a]) a++; if (a == w) continue;
    while (!p[e - 1]) e--; b.x0 = MIN2(b.x0, a); b.x1 = MAX2(b.x1, e); b.y0 = MIN2(b.y0, y); b.y1 = y + 1;
  }
  return b;
}
static void layer_end(CGContextRef c) {
  Surface *t = c->top; if (!t) return; while (c->s != t->first) CGContextRestoreGState(c); c->top = t->under; State *s = c->s; c->s = s->under; state_free(s); s = c->s; if (c->pdf) { pdf_put(c, 21, NULL, 0); free(t); return; } int w = t->box.x1 - t->box.x0, h = t->box.y1 - t->box.y0;
  Source src = {surface_row}; src.px = t->px; src.w = w; src.h = h; src.a = CGPointMake(t->box.x0, t->box.y0); src.alpha = (uint32_t)lrint(s->alpha * 255);
  // Empty places change nothing, unless the way of blending says so.
  Box used = painted(t), all = t->box; bool plain = s->blend == kCGBlendModeNormal; if (plain && !box_empty(used)) all = (Box){all.x0 + used.x0, all.y0 + used.y0, all.x0 + used.x1, all.y0 + used.y1};
  if (s->shadow && !box_empty(used)) {
    int r = MAX2(0, blur_radius(s->blur / 2)), e = 3 * r; if (!plain) used = (Box){0, 0, w, h}; int W = used.x1 - used.x0 + 2 * e, H = used.y1 - used.y0 + 2 * e; size_t n = (size_t)W * (size_t)H; Pixel *px = calloc(n + 1, 4), tint = color_pixel(s->shadow, 1);
    for (int y = used.y0; y < used.y1; y++) { const Pixel *from = t->px + (size_t)y * (size_t)w; Pixel *to = px + (size_t)(y - used.y0 + e) * (size_t)W + e; for (int x = used.x0; x < used.x1; x++) to[x - used.x0] = from[x] & 0xFF000000; }
    if (r) mxe_pixels_blur(px, (size_t)W, (size_t)H, (size_t)r); for (size_t i = 0; i < n; i++) if (px[i]) px[i] = pixel_scale(tint, px[i] >> 24);
    Source z = src; z.px = px; z.w = W; z.h = H; z.a.x += used.x0 - e + rint(s->offset.width); z.a.y += used.y0 - e - rint(s->offset.height); paint_box(c, (Box){(int)z.a.x, (int)z.a.y, (int)z.a.x + W, (int)z.a.y + H}, &z); free(px);
  }
  if (!plain || !box_empty(used)) paint_box(c, all, &src);
  free(t->px); free(t);
}
// What a layer needs around the clip, for shadows of things outside it.
static Box layer_box(CGContextRef c) { State *s = c->s; Box b = s->clip; if (!s->shadow || box_empty(b)) return b; int e = (int)ceil(s->blur * 1.5) + 2, x = (int)rint(s->offset.width), y = -(int)rint(s->offset.height); return (Box){b.x0 - e - MAX2(x, 0), b.y0 - e - MAX2(y, 0), b.x1 + e - MIN2(x, 0), b.y1 + e - MIN2(y, 0)}; }
static bool shaded(CGContextRef c) { State *s = c->s; if (c->pdf || !s->shadow || box_empty(s->clip) || CGColorGetAlpha(s->shadow) <= 0 || (!s->blur && !s->offset.width && !s->offset.height)) return false; double a = s->alpha; layer_begin(c, layer_box(c)); c->s->alpha = a; c->s->under->alpha = 1; return true; }
static void unshade(CGContextRef c, double a) { layer_end(c); c->s->alpha = a; }
#define SHADED(draw) do { double a_ = c->s->alpha; bool on_ = shaded(c); draw; if (on_) unshade(c, a_); } while (0)
void CGContextBeginTransparencyLayer(CGContextRef c, CFDictionaryRef info) { if (c) layer_begin(c, layer_box(c)); }
void CGContextBeginTransparencyLayerWithRect(CGContextRef c, CGRect r, CFDictionaryRef info) { if (!c) return; Box b = layer_box(c); layer_begin(c, box_and(b, box_around(CGRectApplyAffineTransform(r, CGAffineTransformConcat(c->s->ctm, c->flip))))); }
void CGContextEndTransparencyLayer(CGContextRef c) { if (c && c->top) layer_end(c); }

// ---- Paths

#define DEVICE(c) CGAffineTransformConcat((c)->s->ctm, (c)->flip)
// The path keeps the places it had when its points were added.
#define ADD(name, params, ...) void name params { if (c) { CGAffineTransform *m = &c->s->ctm; CGMutablePathRef p = c->path; __VA_ARGS__; } }
void CGContextBeginPath(CGContextRef c) { if (c) { c->path->used = c->path->count = 0; } }
void CGContextClosePath(CGContextRef c) { if (c) CGPathCloseSubpath(c->path); }
ADD(CGContextMoveToPoint, (CGContextRef c, CGFloat x, CGFloat y), CGPathMoveToPoint(p, m, x, y))
ADD(CGContextAddLineToPoint, (CGContextRef c, CGFloat x, CGFloat y), CGPathAddLineToPoint(p, m, x, y))
ADD(CGContextAddCurveToPoint, (CGContextRef c, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat x, CGFloat y), CGPathAddCurveToPoint(p, m, ax, ay, bx, by, x, y))
ADD(CGContextAddQuadCurveToPoint, (CGContextRef c, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y), CGPathAddQuadCurveToPoint(p, m, cx, cy, x, y))
ADD(CGContextAddRect, (CGContextRef c, CGRect r), CGPathAddRect(p, m, r))
ADD(CGContextAddRects, (CGContextRef c, const CGRect *r, size_t n), CGPathAddRects(p, m, r, n))
ADD(CGContextAddLines, (CGContextRef c, const CGPoint *q, size_t n), CGPathAddLines(p, m, q, n))
ADD(CGContextAddEllipseInRect, (CGContextRef c, CGRect r), CGPathAddEllipseInRect(p, m, r))
ADD(CGContextAddArc, (CGContextRef c, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat to, int clockwise), CGPathAddArc(p, m, x, y, r, from, to, clockwise))
ADD(CGContextAddArcToPoint, (CGContextRef c, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat r), CGPathAddArcToPoint(p, m, ax, ay, bx, by, r))
ADD(CGContextAddPath, (CGContextRef c, CGPathRef q), CGPathAddPath(p, m, q))
CGPathRef CGContextCopyPath(CGContextRef c) { if (!c || CGPathIsEmpty(c->path)) return NULL; CGAffineTransform t = BACK; return CGPathCreateCopyByTransformingPath(c->path, &t); }
bool CGContextIsPathEmpty(CGContextRef c) { return !c || CGPathIsEmpty(c->path); }
CGPoint CGContextGetPathCurrentPoint(CGContextRef c) { return CGContextIsPathEmpty(c) ? CGPointZero : CGPointApplyAffineTransform(CGPathGetCurrentPoint(c->path), BACK); }
CGRect CGContextGetPathBoundingBox(CGContextRef c) { CGPathRef p = CGContextCopyPath(c); CGRect r = CGPathGetBoundingBox(p); CGPathRelease(p); return r; }
bool CGContextPathContainsPoint(CGContextRef c, CGPoint q, CGPathDrawingMode m) {
  if (!c) return false; CGPathRef p = CGContextCopyPath(c); bool eo = m == kCGPathEOFill || m == kCGPathEOFillStroke, in = m != kCGPathStroke && CGPathContainsPoint(p, NULL, q, eo);
  if (!in && m >= kCGPathStroke && p) { State *s = c->s; CGPathRef o = CGPathCreateCopyByStrokingPath(p, NULL, s->width, s->cap, s->join, s->miter); in = CGPathContainsPoint(o, NULL, q, false); CGPathRelease(o); } CGPathRelease(p); return in;
}
// The outline of the stroke of a path in user space, in device space.
static void stroke_lines(CGContextRef c, CGPathRef p, Lines *out) {
  State *s = c->s; CGAffineTransform t = DEVICE(c); double scale = sqrt(fabs(t.a * t.d - t.b * t.c)), tolerance = scale > 0 ? 0.02 / scale : 0.02, width = s->width; if (scale > 0 && width * scale < 1 && width >= 0) width = width == 0 ? 0 : fmax(width, 0.05 / scale);
  Lines a; lines_flatten(&a, p, NULL, tolerance); if (s->dashes) { Lines b; lines_dash(&b, &a, s->phase, s->dash, s->dashes); lines_free(&a); a = b; } lines_stroke(out, &a, &t, width, s->cap, s->join, s->miter, tolerance); lines_free(&a);
}
void CGContextReplacePathWithStrokedPath(CGContextRef c) { CGPathRef p = CGContextCopyPath(c); if (!p) return; State *s = c->s; CGPathRef d = s->dashes ? CGPathCreateCopyByDashingPath(p, NULL, s->phase, s->dash, s->dashes) : CGPathRetain(p), o = CGPathCreateCopyByStrokingPath(d, NULL, s->width, s->cap, s->join, s->miter); CGContextBeginPath(c); CGContextAddPath(c, o); CGPathRelease(o); CGPathRelease(d); CGPathRelease(p); }

// ---- Filling

static void image_row(const Source *s, int x, int y, int n, Pixel *o) {
  CGPoint p = CGPointApplyAffineTransform(CGPointMake(x + 0.5, y + 0.5), s->back); if (!isfinite(p.x) || !isfinite(p.y) || fabs(p.x) > 1e8 || fabs(p.y) > 1e8) { memset(o, 0, (size_t)n * 4); return; }
  mxe_pixels_image(&(PixelsImage){s->px, s->w, s->h, s->tiled, s->smooth, p.x, p.y, s->back.a, s->back.b}, (size_t)n, o);
  if (s->recolor) for (int i = 0; i < n; i++) o[i] = pixel_scale(s->solid, o[i] >> 24);
}
static void ramp_row(const Source *s, int x, int y, int n, Pixel *o) {
  double ax = s->a.x, ay = s->a.y, ex = s->b.x - ax, ey = s->b.y - ay, dr = s->rb - s->ra, k = ex * ex + ey * ey, a = k - dr * dr;
  if (!s->radial) { if (k == 0) { memset(o, 0, (size_t)n * 4); return; } CGPoint p = CGPointApplyAffineTransform(CGPointMake(x + 0.5, y + 0.5), s->back); mxe_pixels_ramp(o, (size_t)n, s->ramp, ((p.x - ax) * ex + (p.y - ay) * ey) / k, (s->back.a * ex + s->back.b * ey) / k, s->options); return; }
  for (int i = 0; i < n; i++) {
    CGPoint p = CGPointApplyAffineTransform(CGPointMake(x + i + 0.5, y + 0.5), s->back); double px = p.x - ax, py = p.y - ay, t; o[i] = 0;
    {
      // The largest circle through the point: |p - t e| = ra + t dr.
      double b = px * ex + py * ey + s->ra * dr, c = px * px + py * py - s->ra * s->ra, r[2]; int m = 0;
      if (fabs(a) < 1e-9) { if (b == 0) continue; r[m++] = c / (2 * b); } else { double d = b * b - a * c; if (d < 0) continue; d = sqrt(d); r[0] = (b + d) / a; r[1] = (b - d) / a; if (r[0] < r[1]) { double z = r[0]; r[0] = r[1]; r[1] = z; } m = 2; }
      bool found = false; for (int j = 0; j < m && !found; j++) { t = r[j]; found = s->ra + t * dr >= 0 && (t >= 0 || s->options & 1) && (t <= 1 || s->options & 2); } if (!found) continue;
    }
    if ((t < 0 && !(s->options & 1)) || (t > 1 && !(s->options & 2))) continue; o[i] = s->ramp[(int)lrint(fmax(0, fmin(1, t)) * (RAMP - 1))];
  }
}
// Prepares the source for a colour. A pattern draws one cell first.
static Pixel *color_source(CGContextRef c, CGColorRef v, Source *s) {
  memset(s, 0, sizeof *s); s->alpha = 255; if (!v || !v->pattern) { s->solid = color_pixel(v, c->s->alpha); return NULL; }
  CGPatternRef p = v->pattern; CGAffineTransform base = CGAffineTransformConcat(p->m, c->flip); double sx = hypot(base.a, base.b), sy = hypot(base.c, base.d); int w = (int)fmax(1, fmin(4096, rint(p->xstep * sx))), h = (int)fmax(1, fmin(4096, rint(p->ystep * sy)));
  CGContextRef t = CGBitmapContextCreate(NULL, (size_t)w, (size_t)h, 8, (size_t)w * 4, space_shared(1), kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); if (!t) return NULL; double kx = w / p->xstep, ky = h / p->ystep;
  int nx = (int)fmin(8, ceil(p->bounds.size.width / p->xstep)), ny = (int)fmin(8, ceil(p->bounds.size.height / p->ystep)); // cells that reach into the next ones
  for (int j = 0; j < MAX2(1, ny); j++) for (int i = 0; i < MAX2(1, nx); i++) { CGContextSaveGState(t); CGContextScaleCTM(t, kx, ky); CGContextTranslateCTM(t, -p->bounds.origin.x - i * p->xstep, -p->bounds.origin.y - j * p->ystep); CGContextClipToRect(t, p->bounds); if (!p->colored) { CGFloat o[3]; space_to_srgb(v->space, v->c, o); CGContextSetRGBFillColor(t, o[0], o[1], o[2], CGColorGetAlpha(v)); CGContextSetRGBStrokeColor(t, o[0], o[1], o[2], CGColorGetAlpha(v)); } p->f.drawPattern(p->info, t); CGContextRestoreGState(t); }
  Pixel *px = malloc((size_t)w * (size_t)h * 4); memcpy(px, t->data, (size_t)w * (size_t)h * 4); CGContextRelease(t);
  CGAffineTransform cell = {1 / kx, 0, 0, -1 / ky, p->bounds.origin.x, p->bounds.origin.y + p->ystep}; base.tx += c->s->pattern.width; base.ty -= c->s->pattern.height; s->row = image_row; s->px = px; s->w = w; s->h = h; s->tiled = s->smooth = true; s->back = CGAffineTransformInvert(CGAffineTransformConcat(cell, base)); s->alpha = (uint32_t)lrint(c->s->alpha * (p->colored ? CGColorGetAlpha(v) : 1) * 255); return px;
}
static void fill_lines(CGContextRef c, const Lines *l, bool eo, CGColorRef v) { Source s; Pixel *px = color_source(c, v, &s); paint_lines(c, l, eo, &s); free(px); }
static void draw(CGContextRef c, CGPathRef device, CGPathRef user, CGPathDrawingMode m) {
  if (c->pdf) { pdf_draw(c, device, user, m); return; }
  if (m != kCGPathStroke) { Lines l; lines_flatten(&l, device, &c->flip, 0.02); fill_lines(c, &l, m == kCGPathEOFill || m == kCGPathEOFillStroke, c->s->fill); lines_free(&l); }
  if (m >= kCGPathStroke) { Lines l; stroke_lines(c, user, &l); fill_lines(c, &l, false, c->s->stroke); lines_free(&l); }
}
void CGContextDrawPath(CGContextRef c, CGPathDrawingMode m) { if (CGContextIsPathEmpty(c)) return; CGPathRef user = m >= kCGPathStroke ? CGContextCopyPath(c) : NULL; SHADED(draw(c, c->path, user, m)); CGPathRelease(user); CGContextBeginPath(c); }
void CGContextFillPath(CGContextRef c) { CGContextDrawPath(c, kCGPathFill); }
void CGContextEOFillPath(CGContextRef c) { CGContextDrawPath(c, kCGPathEOFill); }
void CGContextStrokePath(CGContextRef c) { CGContextDrawPath(c, kCGPathStroke); }
static void draw_user(CGContextRef c, CGPathRef p, CGPathDrawingMode m) { CGPathRef d = CGPathCreateCopyByTransformingPath(p, &c->s->ctm); SHADED(draw(c, d, p, m)); CGPathRelease(d); }
#define SHAPE(add, mode) do { if (!c) return; CGMutablePathRef p = CGPathCreateMutable(); add; draw_user(c, p, mode); CGPathRelease(p); } while (0)
void CGContextFillRects(CGContextRef c, const CGRect *r, size_t n) { SHAPE(for (size_t i = 0; i < n; i++) CGPathAddRect(p, NULL, CGRectStandardize(r[i])), kCGPathFill); }
void CGContextFillRect(CGContextRef c, CGRect r) { if (CGRectIsInfinite(r)) r = CGContextGetClipBoundingBox(c); CGContextFillRects(c, &r, 1); }
void CGContextStrokeRect(CGContextRef c, CGRect r) { SHAPE(CGPathAddRect(p, NULL, r), kCGPathStroke); }
void CGContextStrokeRectWithWidth(CGContextRef c, CGRect r, CGFloat w) { if (!c) return; CGContextSaveGState(c); c->s->width = w; CGContextStrokeRect(c, r); CGContextRestoreGState(c); }
void CGContextFillEllipseInRect(CGContextRef c, CGRect r) { SHAPE(CGPathAddEllipseInRect(p, NULL, r), kCGPathFill); }
void CGContextStrokeEllipseInRect(CGContextRef c, CGRect r) { SHAPE(CGPathAddEllipseInRect(p, NULL, r), kCGPathStroke); }
void CGContextStrokeLineSegments(CGContextRef c, const CGPoint *q, size_t n) { SHAPE(for (size_t i = 0; i + 1 < n; i += 2) CGPathAddLines(p, NULL, q + i, 2), kCGPathStroke); }
void CGContextClearRect(CGContextRef c, CGRect r) { if (!c) return; CGPathRef p = CGPathCreateWithRect(r, NULL); Lines l; CGAffineTransform t = DEVICE(c); lines_flatten(&l, p, &t, 0.02); Source s = {0}; s.alpha = 255; s.solid = 0; CGBlendMode m = c->s->blend; c->s->blend = kCGBlendModeCopy; paint_lines(c, &l, false, &s); c->s->blend = m; lines_free(&l); CGPathRelease(p); }

// ---- Clipping

static void clip_row(void *info, int y, int x0, int x1, const uint8_t *cover) { Mask *m = info; uint8_t *to = m->a + (size_t)(y - m->box.y0) * (size_t)(m->box.x1 - m->box.x0) + (x0 - m->box.x0); if (cover) memcpy(to, cover, (size_t)(x1 - x0)); else memset(to, 255, (size_t)(x1 - x0)); }
static Mask *mask_new(Box b) { Mask *m = calloc(1, sizeof *m + (size_t)(b.x1 - b.x0) * (size_t)(b.y1 - b.y0) + 1); m->uses = 1; m->box = b; return m; }
static void clip_with(State *s, Mask *m) { Mask *o = s->mask; if (o) for (int y = m->box.y0; y < m->box.y1; y++) { uint8_t *a = m->a + (size_t)(y - m->box.y0) * (size_t)(m->box.x1 - m->box.x0); const uint8_t *b = o->a + (size_t)(y - o->box.y0) * (size_t)(o->box.x1 - o->box.x0) + (m->box.x0 - o->box.x0); for (int x = 0; x < m->box.x1 - m->box.x0; x++) a[x] = (uint8_t)mul255(a[x], b[x]); } mask_drop(o); s->mask = m; s->clip = m->box; }
static bool near(double v) { return fabs(v - rint(v)) < 1.0 / 512; }
static void clip_path(CGContextRef c, CGPathRef device, bool eo) {
  State *s = c->s; CGRect r; if (c->pdf) { pdf_path(c, 16, device, eo); s->clip = box_and(s->clip, box_around(CGRectApplyAffineTransform(CGPathGetBoundingBox(device), c->flip))); return; }
  if (CGPathIsRect(device, &r)) { r = CGRectApplyAffineTransform(r, c->flip); if (!(s->smooth && c->allows) || (near(r.origin.x) && near(r.origin.y) && near(CGRectGetMaxX(r)) && near(CGRectGetMaxY(r)))) { s->clip = box_and(s->clip, (Box){(int)fmax(-1e9, fmin(1e9, rint(r.origin.x))), (int)fmax(-1e9, fmin(1e9, rint(r.origin.y))), (int)fmax(-1e9, fmin(1e9, rint(CGRectGetMaxX(r)))), (int)fmax(-1e9, fmin(1e9, rint(CGRectGetMaxY(r))))}); return; } }
  Lines l; lines_flatten(&l, device, &c->flip, 0.02); Mask *m = mask_new(box_and(s->clip, box_around(CGRectApplyAffineTransform(CGPathGetBoundingBox(device), c->flip)))); raster(&l, eo, s->smooth && c->allows, m->box, clip_row, m); lines_free(&l); clip_with(s, m);
}
void CGContextClip(CGContextRef c) { if (!c) return; clip_path(c, c->path, false); CGContextBeginPath(c); }
void CGContextEOClip(CGContextRef c) { if (!c) return; clip_path(c, c->path, true); CGContextBeginPath(c); }
void CGContextClipToRects(CGContextRef c, const CGRect *r, size_t n) { if (!c) return; CGMutablePathRef p = CGPathCreateMutable(); for (size_t i = 0; i < n; i++) CGPathAddRect(p, &c->s->ctm, CGRectStandardize(r[i])); clip_path(c, p, false); CGPathRelease(p); }
void CGContextClipToRect(CGContextRef c, CGRect r) { if (!CGRectIsInfinite(r)) CGContextClipToRects(c, &r, 1); }
void CGContextResetClip(CGContextRef c) { if (!c || c->pdf) return; mask_drop(c->s->mask); c->s->mask = NULL; c->s->clip = c->top ? c->top->box : (Box){0, 0, (int)c->w, (int)c->h}; }
CGRect CGContextGetClipBoundingBox(CGContextRef c) { if (!c || box_empty(c->s->clip)) return c ? CGRectZero : CGRectNull; Box b = c->s->clip; return CGRectApplyAffineTransform(CGRectMake(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0), CGAffineTransformInvert(DEVICE(c))); }

// ---- Images

// Halves an image until one step in the target is less than two pixels.
static const Pixel *reduced(const Pixel *px, int *w, int *h, double sx, double sy, Pixel **own) {
  *own = NULL; while ((sx >= 2 && *w > 1) || (sy >= 2 && *h > 1)) {
    int fx = sx >= 2 && *w > 1 ? 2 : 1, fy = sy >= 2 && *h > 1 ? 2 : 1, W = (*w + fx - 1) / fx, H = (*h + fy - 1) / fy; Pixel *q = malloc((size_t)W * (size_t)H * 4);
    for (int y = 0; y < H; y++) mxe_pixels_halve(px + (size_t)(y * fy) * (size_t)*w, fy == 2 ? px + (size_t)MIN2(y * fy + 1, *h - 1) * (size_t)*w : NULL, (size_t)*w, (uint32_t)fx, q + (size_t)y * (size_t)W, (size_t)W);
    free(*own); *own = q; px = q; *w = W; *h = H; sx /= fx; sy /= fy;
  } return px;
}
static bool image_source(CGContextRef c, CGRect r, CGImageRef i, Source *s, Pixel **own) {
  *own = NULL; if (!i || r.size.width == 0 || r.size.height == 0) return false; const Pixel *px = image_pixels(i); if (!px) return false; CGAffineTransform d = DEVICE(c); int w = (int)i->w, h = (int)i->h; memset(s, 0, sizeof *s); s->smooth = c->s->quality != kCGInterpolationNone && i->smooth;
  if (s->smooth) px = reduced(px, &w, &h, i->w / fmax(1e-9, fabs(r.size.width) * hypot(d.a, d.b)), i->h / fmax(1e-9, fabs(r.size.height) * hypot(d.c, d.d)), own);
  // The first row of an image is at the top.
  CGAffineTransform t = {r.size.width / w, 0, 0, -r.size.height / h, r.origin.x, r.origin.y + r.size.height}; t = CGAffineTransformConcat(t, d); if (t.a * t.d - t.b * t.c == 0) { free(*own); return false; }
  s->row = image_row; s->px = px; s->w = w; s->h = h; s->back = CGAffineTransformInvert(t); s->alpha = 255; if (i->mask) { s->recolor = true; s->solid = color_pixel(c->s->fill, c->s->alpha); } else s->alpha = (uint32_t)lrint(c->s->alpha * 255);
  if (fabs(s->back.a - 1) < 1e-6 && fabs(s->back.b) < 1e-9) { s->back.a = 1; s->back.b = 0; } return true;
}
static void pdf_image(CGContextRef c, CGRect r, CGImageRef i, bool tiled) {
  State *s = c->s; CGRect at = CGRectApplyAffineTransform(r, s->ctm); if (tiled || !pdf_plain(c) || (i->mask && s->fill && s->fill->pattern)) { PAINTED(tiled ? CGRectApplyAffineTransform(CGContextGetClipBoundingBox(c), s->ctm) : at, if (tiled) CGContextDrawTiledImage(t, r, i); else CGContextDrawImage(t, r, i)); return; }
  const Pixel *px = image_pixels(i); if (!px || CGRectIsEmpty(at) || box_empty(box_and(s->clip, box_around(CGRectApplyAffineTransform(at, c->flip))))) return; int w = (int)i->w, h = (int)i->h; Pixel *own; double k = 300 / 72.0; // more than 300 pixels per inch only make the file larger
  px = reduced(px, &w, &h, i->w / fmax(1e-9, r.size.width * hypot(s->ctm.a, s->ctm.b) * k), i->h / fmax(1e-9, r.size.height * hypot(s->ctm.c, s->ctm.d) * k), &own); pdf_blend(c); if (i->mask) pdf_ink(c, s->fill, false); else pdf_alpha(c, s->alpha);
  pdf_picture(c, CGAffineTransformConcat(CGAffineTransformMake(r.size.width, 0, 0, r.size.height, r.origin.x, r.origin.y), s->ctm), (size_t)w, (size_t)h, px, i->mask); free(own);
}
static void draw_image(CGContextRef c, CGRect r, CGImageRef i, bool tiled) { if (c->pdf) { pdf_image(c, r, i, tiled); return; } Source s; Pixel *own; if (!image_source(c, r, i, &s, &own)) return; s.tiled = tiled; if (tiled) paint_box(c, c->s->clip, &s); else { Lines l; CGPathRef p = CGPathCreateWithRect(r, NULL); CGAffineTransform t = DEVICE(c); lines_flatten(&l, p, &t, 0.02); paint_lines(c, &l, false, &s); lines_free(&l); CGPathRelease(p); } free(own); }
void CGContextDrawImage(CGContextRef c, CGRect r, CGImageRef i) { if (!c || !i || CGRectIsNull(r)) return; r = CGRectStandardize(r); SHADED(draw_image(c, r, i, false)); }
void CGContextDrawTiledImage(CGContextRef c, CGRect r, CGImageRef i) { if (!c || !i || CGRectIsEmpty(r)) return; SHADED(draw_image(c, CGRectStandardize(r), i, true)); }
void CGContextClipToMask(CGContextRef c, CGRect r, CGImageRef i) {
  if (!c || !i) return; r = CGRectStandardize(r); State *s = c->s; if (c->pdf) { CGContextClipToRect(c, r); CGImageRetain(i); CGImageRelease(s->cut); s->cut = i; s->cut_in = r; s->cut_by = s->ctm; return; }
  Source z; Pixel *own; double alpha = s->alpha; s->alpha = 1; bool ok = image_source(c, r, i, &z, &own); s->alpha = alpha; if (!ok) return; z.recolor = false; z.alpha = 255;
  CGMutablePathRef p = CGPathCreateMutable(); CGPathAddRect(p, &s->ctm, r); clip_path(c, p, false); CGPathRelease(p); Mask *m = mask_new(s->clip); int w = m->box.x1 - m->box.x0; Pixel *line = malloc((size_t)w * 4 + 4); bool light = !i->mask && i->space;
  for (int y = m->box.y0; y < m->box.y1; y++) { image_row(&z, m->box.x0, y, w, line); uint8_t *a = m->a + (size_t)(y - m->box.y0) * (size_t)w; for (int x = 0; x < w; x++) a[x] = (uint8_t)(light ? line[x] >> 8 : line[x] >> 24); } free(line); free(own); clip_with(s, m);
}
static void draw_ramp(CGContextRef c, const Pixel *ramp, bool radial, CGPoint a, double ra, CGPoint b, double rb, uint32_t o) { CGAffineTransform d = DEVICE(c); if (d.a * d.d - d.b * d.c == 0) return;
  if (c->pdf) { bool solid = pdf_plain(c); for (int i = 0; solid && i < RAMP; i++) solid = A_(ramp[i]) == 255; if (solid) pdf_ramp(c, ramp, radial, a, ra, b, rb, o); else PAINTED(CGRectApplyAffineTransform(CGContextGetClipBoundingBox(c), c->s->ctm), draw_ramp(t, ramp, radial, a, ra, b, rb, o)); return; }
  Source s = {ramp_row}; s.ramp = ramp; s.radial = radial; s.a = a; s.b = b; s.ra = ra; s.rb = rb; s.options = o; s.back = CGAffineTransformInvert(d); s.alpha = (uint32_t)lrint(c->s->alpha * 255); SHADED(paint_box(c, c->s->clip, &s)); }
void CGContextDrawLinearGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGPoint b, CGGradientDrawingOptions o) { if (c && g) draw_ramp(c, g->ramp, false, a, 0, b, 0, o); }
void CGContextDrawRadialGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGFloat ra, CGPoint b, CGFloat rb, CGGradientDrawingOptions o) { if (c && g) draw_ramp(c, g->ramp, true, a, ra, b, rb, o); }
void CGContextDrawShading(CGContextRef c, CGShadingRef h) { if (c && h) draw_ramp(c, h->ramp, h->radial, h->a, h->ra, h->b, h->rb, h->options); }

// ---- Text

SET(CGContextSetFontSize, CGFloat, size) SET(CGContextSetCharacterSpacing, CGFloat, spacing) SET(CGContextSetTextDrawingMode, CGTextDrawingMode, text)
CGFontRef CGContextGetFont(CGContextRef c) { return c ? c->s->font : NULL; }
void CGContextSetFont(CGContextRef c, CGFontRef f) { if (!c) return; CGFontRetain(f); CGFontRelease(c->s->font); c->s->font = f; }
void CGContextSetTextMatrix(CGContextRef c, CGAffineTransform t) { if (c) c->matrix = t; }
CGAffineTransform CGContextGetTextMatrix(CGContextRef c) { return c ? c->matrix : CGAffineTransformIdentity; }
void CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y) { if (c) { c->matrix.tx = x; c->matrix.ty = y; } }
CGPoint CGContextGetTextPosition(CGContextRef c) { return c ? CGPointMake(c->matrix.tx, c->matrix.ty) : CGPointZero; }
void CGContextSetShouldSmoothFonts(CGContextRef c, bool v) {}
void CGContextSetAllowsFontSmoothing(CGContextRef c, bool v) {}
void CGContextSetShouldSubpixelPositionFonts(CGContextRef c, bool v) {}
void CGContextSetAllowsFontSubpixelPositioning(CGContextRef c, bool v) {}
void CGContextSetShouldSubpixelQuantizeFonts(CGContextRef c, bool v) {}
void CGContextSetAllowsFontSubpixelQuantization(CGContextRef c, bool v) {}
void CGContextSetFontSmoothingStyle(CGContextRef c, int v) {}
int CGContextGetFontSmoothingStyle(CGContextRef c) { return 0; }
static CGAffineTransform glyph_place(CGContextRef c, CGPoint at) { double k = c->s->size / CGFontGetUnitsPerEm(c->s->font); CGAffineTransform t = {k, 0, 0, k, at.x, at.y}; return CGAffineTransformConcat(t, c->matrix); }
// Paints a finished letter. `b` lies within the clip.
static void paint_letter(Paint *p, Box b, const uint8_t *cover, size_t step) {
  CGContextRef c = p->c; const Mask *m = c->s->mask; const Surface *t = c->top; Pixel *d = NULL; size_t row = 0;
  if (p->mode == kCGBlendModeNormal && !p->src->row) {
    if (t) { row = (size_t)(t->box.x1 - t->box.x0); d = t->px + (size_t)(b.y0 - t->box.y0) * row + (b.x0 - t->box.x0); }
    else if (c->format == ARGB && !(((uintptr_t)c->data | c->row) & 3)) { row = c->row / 4; d = (Pixel *)(void *)c->data + (size_t)b.y0 * row + b.x0; }
  }
  if (!d) { for (int y = b.y0; y < b.y1; y++, cover += step) paint(p, y, b.x0, b.x1, cover); return; }
  size_t mask_row = m ? (size_t)(m->box.x1 - m->box.x0) : 0;
  mxe_pixels_block(d, row, (size_t)(b.x1 - b.x0), (size_t)(b.y1 - b.y0), &(PixelsBlock){cover, m ? m->a + (size_t)(b.y0 - m->box.y0) * mask_row + (b.x0 - m->box.x0) : NULL, step, mask_row, p->src->solid});
}
static CGPathRef device_letter(CGContextRef c, CGGlyph g, CGPoint at) { CGAffineTransform d = CGAffineTransformConcat(glyph_place(c, at), c->s->ctm); return CGPathCreateCopyByTransformingPath(_MXEFontPath(c->s->font, g), &d); }
static void show_kept(CGContextRef c, const CGGlyph *g, const CGPoint *at, size_t n) {
  State *s = c->s; if (box_empty(s->clip)) return; CGAffineTransform place = CGAffineTransformConcat(c->matrix, CGAffineTransformConcat(s->ctm, c->flip)), m = CGAffineTransformConcat(glyph_place(c, CGPointZero), CGAffineTransformConcat(s->ctm, c->flip));
  Source src; Pixel *px = color_source(c, s->fill, &src); Paint p; paint_begin(&p, c, &src); Letters *l = letters_take(s->font);
  for (size_t i = 0; i < n; i++) {
    CGPoint q = CGPointApplyAffineTransform(at[i], place); if (!(fabs(q.x) < 1e6 && fabs(q.y) < 1e6)) continue;
    int x = (int)floor(q.x * 4 + 0.5), y = (int)floor(q.y * 4 + 0.5); const Letter *e = letters_find(l, s->font, &(LetterKey){m.a, m.b, m.c, m.d, g[i], x & 3, y & 3});
    if (!e) { CGPathRef o = device_letter(c, g[i], at[i]); draw(c, o, NULL, kCGPathFill); CGPathRelease(o); continue; }
    x >>= 2; y >>= 2; Box full = {e->box.x0 + x, e->box.y0 + y, e->box.x1 + x, e->box.y1 + y}, b = box_and(full, s->clip); if (box_empty(b)) continue;
    size_t step = (size_t)(full.x1 - full.x0); paint_letter(&p, b, e->cover + (size_t)(b.y0 - full.y0) * step + (b.x0 - full.x0), step);
  }
  letters_give(l); free(p.line); free(px);
}
static void show(CGContextRef c, const CGGlyph *g, const CGPoint *at, size_t n) {
  State *s = c->s; int mode = s->text & 3; Box b = s->clip; if (mode == kCGTextFill && !c->pdf && s->smooth && c->allows) { show_kept(c, g, at, n); return; }
  for (size_t i = 0; i < n; i++) {
    CGPathRef p = _MXEFontPath(s->font, g[i]); if (CGPathIsEmpty(p)) continue; CGAffineTransform t = glyph_place(c, at[i]), d = CGAffineTransformConcat(t, s->ctm); CGRect r = CGRectApplyAffineTransform(CGPathGetBoundingBox(p), CGAffineTransformConcat(d, c->flip)); if (mode == kCGTextFill && box_empty(box_and(b, box_around(r)))) continue; if (c->pdf && mode == kCGTextFill && pdf_plain(c) && !(s->fill && s->fill->pattern)) { pdf_letter(c, s->font, g[i], p, d); continue; }
    CGPathRef o = CGPathCreateCopyByTransformingPath(p, &d), u = mode ? CGPathCreateCopyByTransformingPath(p, &t) : NULL; draw(c, o, u, mode == kCGTextFill ? kCGPathFill : mode == kCGTextStroke ? kCGPathStroke : kCGPathFillStroke); CGPathRelease(o); CGPathRelease(u);
  }
}
void CGContextShowGlyphsAtPositions(CGContextRef c, const CGGlyph *g, const CGPoint *at, size_t n) {
  if (!c || !c->s->font || !n) return; if (c->s->text != kCGTextInvisible && c->s->text != kCGTextClip) SHADED(show(c, g, at, n));
  if (c->s->text >= kCGTextFillClip) { CGMutablePathRef p = CGPathCreateMutable(); for (size_t i = 0; i < n; i++) { CGAffineTransform t = CGAffineTransformConcat(glyph_place(c, at[i]), c->s->ctm); CGPathAddPath(p, &t, _MXEFontPath(c->s->font, g[i])); } clip_path(c, p, false); CGPathRelease(p); }
}
// The advances are along the line, before the text matrix.
static void show_advanced(CGContextRef c, const CGGlyph *g, const CGSize *a, size_t n) { if (!c || !n) return; CGPoint *p = malloc(n * sizeof *p), at = {0, 0}; for (size_t i = 0; i < n; i++) { p[i] = at; at.x += a[i].width + c->s->spacing; at.y += a[i].height; } CGContextShowGlyphsAtPositions(c, g, p, n); free(p); at = CGPointApplyAffineTransform(at, c->matrix); c->matrix.tx = at.x; c->matrix.ty = at.y; }
// The advances of the caller are in user space, so turned text needs turned ones.
void CGContextShowGlyphsWithAdvances(CGContextRef c, const CGGlyph *g, const CGSize *a, size_t n) {
  if (!c || !n) return;
  const CGAffineTransform back = CGAffineTransformInvert(c->matrix);
  CGSize *own = malloc(n * sizeof *own);
  if (!own) return;
  for (size_t i = 0; i < n; i++) own[i] = CGSizeApplyAffineTransform(a[i], back);
  show_advanced(c, g, own, n);
  free(own);
}
void CGContextShowGlyphsAtPoint(CGContextRef c, CGFloat x, CGFloat y, const CGGlyph *g, size_t n) { if (!c || !c->s->font || !n) return; CGContextSetTextPosition(c, x, y); CGSize *a = malloc(n * sizeof *a); for (size_t i = 0; i < n; i++) a[i] = CGSizeMake(_MXEFontAdvance(c->s->font, g[i]) * c->s->size / CGFontGetUnitsPerEm(c->s->font), 0); show_advanced(c, g, a, n); free(a); }

// For CoreText: `m` shapes each glyph but not the places, `bold` is the width of an extra outline.
void _MXEContextDrawGlyphs(CGContextRef c, CGFontRef f, CGFloat size, CGAffineTransform m, CGFloat bold, const CGGlyph *g, const CGPoint *at, size_t n) {
  if (!c || !f || !n) return; CGAffineTransform old = c->matrix; CGPoint *p = malloc(n * sizeof *p); m.tx = m.ty = 0; bool plain = CGAffineTransformIsIdentity(m); if (!plain && m.a * m.d - m.b * m.c == 0) { free(p); return; }
  CGAffineTransform back = CGAffineTransformInvert(m); for (size_t i = 0; i < n; i++) p[i] = plain ? at[i] : CGPointApplyAffineTransform(at[i], back);
  CGContextSaveGState(c); CGContextSetFont(c, f); c->s->size = size; c->matrix = CGAffineTransformConcat(m, old);
  if (bold > 0 && c->s->text == kCGTextFill) { CGColorRetain(c->s->fill); CGColorRelease(c->s->stroke); c->s->stroke = c->s->fill; c->s->width = bold * sqrt(fabs(old.a * old.d - old.b * old.c)); c->s->dashes = 0; c->s->join = kCGLineJoinRound; c->s->text = kCGTextFillStroke; }
  CGContextShowGlyphsAtPositions(c, g, p, n); CGContextRestoreGState(c); c->matrix = old; free(p);
}

struct CGLayer { CFRuntimeBase base; CGSize size; CGContextRef c; };
static void cglayer_free(CFTypeRef cf) { CGContextRelease(((CGLayerRef)cf)->c); }
CG_CLASS(CGLayer, cglayer_free, NULL, NULL)
CG_COUNT(CGLayer, CGLayerRef)
CGLayerRef CGLayerCreateWithContext(CGContextRef c, CGSize s, CFDictionaryRef info) { CGAffineTransform t = CGContextGetCTM(c); if (c && c->pdf) t = CGAffineTransformScale(t, DETAIL, DETAIL); double kx = fmax(1, hypot(t.a, t.b)), ky = fmax(1, hypot(t.c, t.d)); CGContextRef b = CGBitmapContextCreate(NULL, (size_t)fmax(0, ceil(s.width * kx)), (size_t)fmax(0, ceil(s.height * ky)), 8, 0, space_shared(1), kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); if (!b) return NULL; CGContextScaleCTM(b, kx, ky); CGLayerRef l = CG_NEW(CGLayer); l->size = s; l->c = b; return l; }
CGSize CGLayerGetSize(CGLayerRef l) { return l ? l->size : CGSizeZero; }
CGContextRef CGLayerGetContext(CGLayerRef l) { return l ? l->c : NULL; }
void CGContextDrawLayerInRect(CGContextRef c, CGRect r, CGLayerRef l) { if (!l) return; CGImageRef i = CGBitmapContextCreateImage(l->c); CGContextDrawImage(c, r, i); CGImageRelease(i); }
void CGContextDrawLayerAtPoint(CGContextRef c, CGPoint p, CGLayerRef l) { if (l) CGContextDrawLayerInRect(c, CGRectMake(p.x, p.y, l->size.width, l->size.height), l); }
