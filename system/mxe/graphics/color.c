// Colour spaces, colours, patterns, functions and gradients. Drawing happens in
// sRGB; other spaces are converted, without the profiles inside ICC data.
#include "cg.h"

#define NAME(n) const CFStringRef n = CFSTR(#n)
NAME(kCGColorSpaceDCIP3); NAME(kCGColorSpaceDisplayP3_HLG); NAME(kCGColorSpaceDisplayP3_PQ); NAME(kCGColorSpaceGenericXYZ); NAME(kCGColorSpaceITUR_2020_HLG); NAME(kCGColorSpaceITUR_2020_PQ); NAME(kCGColorSpaceGenericGray); NAME(kCGColorSpaceGenericRGB); NAME(kCGColorSpaceGenericCMYK); NAME(kCGColorSpaceGenericRGBLinear); NAME(kCGColorSpaceAdobeRGB1998); NAME(kCGColorSpaceSRGB); NAME(kCGColorSpaceGenericGrayGamma2_2); NAME(kCGColorSpaceDisplayP3); NAME(kCGColorSpaceLinearSRGB); NAME(kCGColorSpaceExtendedSRGB); NAME(kCGColorSpaceExtendedLinearSRGB); NAME(kCGColorSpaceExtendedDisplayP3); NAME(kCGColorSpaceExtendedLinearDisplayP3); NAME(kCGColorSpaceLinearGray); NAME(kCGColorSpaceExtendedGray); NAME(kCGColorSpaceITUR_709); NAME(kCGColorSpaceITUR_2100_PQ); NAME(kCGColorSpaceITUR_2100_HLG); NAME(kCGColorSpaceITUR_2020); NAME(kCGColorSpaceExtendedLinearITUR_2020);
NAME(kCGColorSpaceACESCGLinear); NAME(kCGColorSpaceDisplayP3_PQ_EOTF); NAME(kCGColorSpaceExtendedITUR_2020); NAME(kCGColorSpaceITUR_2020_PQ_EOTF); NAME(kCGColorSpaceITUR_2020_sRGBGamma); NAME(kCGColorSpaceLinearDisplayP3); NAME(kCGColorSpaceLinearITUR_2020);
NAME(kCGColorWhite); NAME(kCGColorBlack); NAME(kCGColorClear);

static void space_free(CFTypeRef cf) { CGColorSpaceRef s = (CGColorSpaceRef)cf; if (s->name) CFRelease(s->name); if (s->icc) CFRelease(s->icc); if (s->under) CFRelease(s->under); free(s->table); }
static Boolean space_equal(CFTypeRef a, CFTypeRef b) {
  CGColorSpaceRef p = (CGColorSpaceRef)a, q = (CGColorSpaceRef)b; if (p->model != q->model || p->linear != q->linear || p->wide != q->wide || !p->name != !q->name || !p->icc != !q->icc || !p->under != !q->under || p->last != q->last) return false;
  if ((p->name && !CFEqual(p->name, q->name)) || (p->icc && !CFEqual(p->icc, q->icc)) || (p->under && !CFEqual(p->under, q->under))) return false;
  return !memcmp(p->white, q->white, sizeof p->white) && !memcmp(p->range, q->range, sizeof p->range) && (!p->table || !memcmp(p->table, q->table, (p->last + 1) * CGColorSpaceGetNumberOfComponents(p->under)));
}
static CFHashCode space_hash(CFTypeRef cf) { return (CFHashCode)((CGColorSpaceRef)cf)->model + 1; }
CG_CLASS(CGColorSpace, space_free, space_equal, space_hash)
CG_COUNT(CGColorSpace, CGColorSpaceRef)
static CGColorSpaceRef space_new(CGColorSpaceModel m, CFStringRef name) { CGColorSpaceRef s = CG_NEW(CGColorSpace); s->model = m; s->name = name ? CFRetain(name) : NULL; return s; }
static CGColorSpaceRef shared[3]; static pthread_once_t shared_once = PTHREAD_ONCE_INIT;
static void make_shared(void) { shared[0] = space_new(kCGColorSpaceModelMonochrome, CFSTR("kCGColorSpaceDeviceGray")); shared[1] = space_new(kCGColorSpaceModelRGB, CFSTR("kCGColorSpaceDeviceRGB")); shared[2] = space_new(kCGColorSpaceModelCMYK, CFSTR("kCGColorSpaceDeviceCMYK")); }
CGColorSpaceRef space_shared(CGColorSpaceModel m) { pthread_once(&shared_once, make_shared); return shared[m]; }
CGColorSpaceRef CGColorSpaceCreateDeviceGray(void) { return CGColorSpaceRetain(space_shared(kCGColorSpaceModelMonochrome)); }
CGColorSpaceRef CGColorSpaceCreateDeviceRGB(void) { return CGColorSpaceRetain(space_shared(kCGColorSpaceModelRGB)); }
CGColorSpaceRef CGColorSpaceCreateDeviceCMYK(void) { return CGColorSpaceRetain(space_shared(kCGColorSpaceModelCMYK)); }
static bool has(CFStringRef s, CFStringRef part) { return CFStringFind(s, part, 0).location != kCFNotFound; }
CGColorSpaceRef CGColorSpaceCreateWithName(CFStringRef n) {
  if (!n || CFGetTypeID(n) != CFStringGetTypeID() || !CFStringHasPrefix(n, CFSTR("kCGColorSpace"))) return NULL;
  CGColorSpaceModel m = has(n, CFSTR("Gray")) ? kCGColorSpaceModelMonochrome : has(n, CFSTR("CMYK")) ? kCGColorSpaceModelCMYK : has(n, CFSTR("RGB")) || has(n, CFSTR("ACESCG")) || has(n, CFSTR("P3")) || has(n, CFSTR("ITUR")) ? kCGColorSpaceModelRGB : kCGColorSpaceModelUnknown; if (m < 0) return NULL;
  CGColorSpaceRef s = space_new(m, n); s->linear = has(n, CFSTR("Linear")); s->wide = has(n, CFSTR("P3")); return s;
}
// The header of a profile names its model.
CGColorSpaceRef CGColorSpaceCreateWithICCData(CFTypeRef o) {
  CFDataRef d = !o ? NULL : CFGetTypeID(o) == CFDataGetTypeID() ? CFRetain(o) : CFGetTypeID(o) == CGDataProviderGetTypeID() ? CGDataProviderCopyData((CGDataProviderRef)o) : NULL; if (!d) return NULL;
  CGColorSpaceRef s = NULL; const UInt8 *p = CFDataGetBytePtr(d); if (CFDataGetLength(d) >= 128 && !memcmp(p + 36, "acsp", 4)) { int m = !memcmp(p + 16, "RGB ", 4) ? kCGColorSpaceModelRGB : !memcmp(p + 16, "GRAY", 4) ? kCGColorSpaceModelMonochrome : !memcmp(p + 16, "CMYK", 4) ? kCGColorSpaceModelCMYK : -1; if (m >= 0) { s = space_new(m, NULL); s->icc = CFRetain(d); } }
  CFRelease(d); return s;
}
CFDataRef CGColorSpaceCopyICCData(CGColorSpaceRef s) { return !s ? NULL : s->icc ? CFRetain(s->icc) : MXEProfileOf(s->name, s->model == kCGColorSpaceModelMonochrome); }
CFPropertyListRef CGColorSpaceCopyPropertyList(CGColorSpaceRef s) { return !s ? NULL : s->icc ? CFRetain(s->icc) : s->name ? CFRetain(s->name) : NULL; }
CGColorSpaceRef CGColorSpaceCreateWithPropertyList(CFPropertyListRef p) { if (!p) return NULL; if (CFGetTypeID(p) != CFStringGetTypeID()) return CGColorSpaceCreateWithICCData(p); for (int i = 0; i < 3; i++) if (CFEqual(space_shared(i)->name, p)) return CGColorSpaceRetain(shared[i]); return CGColorSpaceCreateWithName(p); }
CGColorSpaceRef CGColorSpaceCreatePattern(CGColorSpaceRef under) { CGColorSpaceRef s = space_new(kCGColorSpaceModelPattern, NULL); s->under = CGColorSpaceRetain(under); return s; }
CGColorSpaceRef CGColorSpaceCreateLab(const CGFloat *w, const CGFloat *b, const CGFloat *r) { if (!w) return NULL; CGColorSpaceRef s = space_new(kCGColorSpaceModelLab, NULL); memcpy(s->white, w, sizeof s->white); static const CGFloat usual[] = {-100, 100, -100, 100}; memcpy(s->range, r ? r : usual, sizeof s->range); return s; }
CGColorSpaceRef CGColorSpaceCreateIndexed(CGColorSpaceRef under, size_t last, const unsigned char *t) { if (!under || last > 255 || !t || under->model >= kCGColorSpaceModelIndexed) return NULL; CGColorSpaceRef s = space_new(kCGColorSpaceModelIndexed, NULL); s->under = CGColorSpaceRetain(under); s->last = last; size_t n = (last + 1) * CGColorSpaceGetNumberOfComponents(under); s->table = malloc(n); memcpy(s->table, t, n); return s; }
CGColorSpaceRef CGColorSpaceGetBaseColorSpace(CGColorSpaceRef s) { return s ? s->under : NULL; }
size_t CGColorSpaceGetNumberOfComponents(CGColorSpaceRef s) { return !s ? 0 : s->model == kCGColorSpaceModelMonochrome || s->model == kCGColorSpaceModelIndexed ? 1 : s->model == kCGColorSpaceModelCMYK ? 4 : s->model == kCGColorSpaceModelPattern ? CGColorSpaceGetNumberOfComponents(s->under) : 3; }
size_t CGColorSpaceGetColorTableCount(CGColorSpaceRef s) { return s && s->table ? s->last + 1 : 0; }
void CGColorSpaceGetColorTable(CGColorSpaceRef s, uint8_t *t) { if (s && s->table) memcpy(t, s->table, (s->last + 1) * CGColorSpaceGetNumberOfComponents(s->under)); }
CGColorSpaceModel CGColorSpaceGetModel(CGColorSpaceRef s) { return s ? s->model : kCGColorSpaceModelUnknown; }
CFStringRef CGColorSpaceGetName(CGColorSpaceRef s) { return s ? s->name : NULL; }
CFStringRef CGColorSpaceCopyName(CGColorSpaceRef s) { return s && s->name ? CFRetain(s->name) : NULL; }
bool CGColorSpaceSupportsOutput(CGColorSpaceRef s) { return s && s->model <= kCGColorSpaceModelCMYK && s->model >= 0; }
static bool ends(CGColorSpaceRef s, CFStringRef with) { return s && s->name && CFStringHasSuffix(s->name, with); } bool CGColorSpaceIsPQBased(CGColorSpaceRef s) { return ends(s, CFSTR("_PQ")); } bool CGColorSpaceIsHLGBased(CGColorSpaceRef s) { return ends(s, CFSTR("_HLG")); }
bool CGColorSpaceIsWideGamutRGB(CGColorSpaceRef s) { return s && s->wide; }

static double curve(double v) { return v <= 0.0031308 ? v * 12.92 : 1.055 * pow(v, 1 / 2.4) - 0.055; }
static double line(double v) { return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4); }
void space_to_srgb(CGColorSpaceRef s, const CGFloat *c, CGFloat o[3]) {
  switch (s ? s->model : kCGColorSpaceModelRGB) {
    case kCGColorSpaceModelMonochrome: o[0] = o[1] = o[2] = s->linear ? curve(c[0]) : c[0]; return;
    case kCGColorSpaceModelCMYK: for (int i = 0; i < 3; i++) o[i] = (1 - c[i]) * (1 - c[3]); return;
    case kCGColorSpaceModelLab: {
      double y = (c[0] + 16) / 116, f[] = {y + c[1] / 500, y, y - c[2] / 200}, v[3]; for (int i = 0; i < 3; i++) v[i] = s->white[i] * (f[i] > 6.0 / 29 ? f[i] * f[i] * f[i] : 108.0 / 841 * (f[i] - 4.0 / 29));
      // Scaled from the white of the space to that of sRGB.
      static const double d65[] = {0.95047, 1, 1.08883}; for (int i = 0; i < 3; i++) if (s->white[i] > 0) v[i] *= d65[i] / s->white[i];
      o[0] = curve(3.2406 * v[0] - 1.5372 * v[1] - 0.4986 * v[2]); o[1] = curve(-0.9689 * v[0] + 1.8758 * v[1] + 0.0415 * v[2]); o[2] = curve(0.0557 * v[0] - 0.2040 * v[1] + 1.0570 * v[2]); return;
    }
    case kCGColorSpaceModelIndexed: { size_t i = (size_t)fmax(0, fmin(c[0], (double)s->last)), n = CGColorSpaceGetNumberOfComponents(s->under); CGFloat v[4]; for (size_t k = 0; k < n; k++) v[k] = s->table[i * n + k] / 255.0; space_to_srgb(s->under, v, o); return; }
    case kCGColorSpaceModelPattern: if (s->under) space_to_srgb(s->under, c, o); else o[0] = o[1] = o[2] = 0; return;
    default: break;
  }
  if (!s || (!s->linear && !s->wide)) { memcpy(o, c, 3 * sizeof *o); return; }
  double r = s->linear ? c[0] : line(c[0]), g = s->linear ? c[1] : line(c[1]), b = s->linear ? c[2] : line(c[2]);
  if (s->wide) { double R = 1.2249 * r - 0.2247 * g, G = -0.0420 * r + 1.0419 * g, B = -0.0197 * r - 0.0786 * g + 1.0979 * b; r = R; g = G; b = B; }
  o[0] = curve(r); o[1] = curve(g); o[2] = curve(b);
}

// ---- Colours

static void color_free(CFTypeRef cf) { CGColorRef c = (CGColorRef)cf; if (c->space) CFRelease(c->space); if (c->pattern) CFRelease(c->pattern); }
static Boolean color_equal(CFTypeRef a, CFTypeRef b) { CGColorRef p = (CGColorRef)a, q = (CGColorRef)b; return p->count == q->count && p->pattern == q->pattern && CFEqual(p->space, q->space) && !memcmp(p->c, q->c, p->count * sizeof(CGFloat)); }
static CFHashCode color_hash(CFTypeRef cf) { CGColorRef c = (CGColorRef)cf; double v = 0; for (size_t i = 0; i < c->count; i++) v = v * 7 + c->c[i]; return (CFHashCode)(long)(v * 255); }
CG_CLASS(CGColor, color_free, color_equal, color_hash)
CG_COUNT(CGColor, CGColorRef)
static CGColorRef color_new(CGColorSpaceRef s, CGPatternRef p, const CGFloat *v, size_t n) { CGColorRef c = (CGColorRef)_CFRuntimeCreateInstance(NULL, CGColorGetTypeID(), sizeof(struct CGColor) - sizeof(CFRuntimeBase) + n * sizeof(CGFloat), NULL); c->space = CGColorSpaceRetain(s); c->pattern = CGPatternRetain(p); c->count = n; memcpy(c->c, v, n * sizeof(CGFloat)); return c; }
CGColorRef CGColorCreate(CGColorSpaceRef s, const CGFloat *v) { return s && v && s->model != kCGColorSpaceModelPattern ? color_new(s, NULL, v, CGColorSpaceGetNumberOfComponents(s) + 1) : NULL; }
static CGColorRef named(CFStringRef n, const CGFloat *v) { CGColorSpaceRef s = CGColorSpaceCreateWithName(n); CGColorRef c = CGColorCreate(s, v); CGColorSpaceRelease(s); return c; }
CGColorRef CGColorCreateGenericGray(CGFloat g, CGFloat a) { return named(kCGColorSpaceGenericGrayGamma2_2, (CGFloat[]){g, a}); }
CGColorRef CGColorCreateGenericRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a) { return named(kCGColorSpaceGenericRGB, (CGFloat[]){r, g, b, a}); }
CGColorRef CGColorCreateSRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a) { return named(kCGColorSpaceSRGB, (CGFloat[]){r, g, b, a}); }
CGColorRef CGColorCreateGenericCMYK(CGFloat c, CGFloat m, CGFloat y, CGFloat k, CGFloat a) { return named(kCGColorSpaceGenericCMYK, (CGFloat[]){c, m, y, k, a}); }
CGColorRef CGColorCreateCopy(CGColorRef c) { return CGColorRetain(c); }
CGColorRef CGColorCreateCopyWithAlpha(CGColorRef c, CGFloat a) { if (!c) return NULL; CGColorRef n = color_new(c->space, c->pattern, c->c, c->count); n->c[n->count - 1] = a; return n; }
CGColorRef CGColorCreateWithPattern(CGColorSpaceRef s, CGPatternRef p, const CGFloat *v) { return s && p && v && s->model == kCGColorSpaceModelPattern ? color_new(s, p, v, CGColorSpaceGetNumberOfComponents(s) + 1) : NULL; }
CGColorRef CGColorCreateCopyByMatchingToColorSpace(CGColorSpaceRef s, CGColorRenderingIntent i, CGColorRef c, CFDictionaryRef o) {
  if (!c || c->pattern) return NULL; if (!s || CFEqual(s, c->space)) return CGColorRetain(c); CGFloat v[5], a = CGColorGetAlpha(c); space_to_srgb(c->space, c->c, v);
  if (s->model == kCGColorSpaceModelMonochrome) { CGFloat g = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]; return CGColorCreate(s, (CGFloat[]){s->linear ? line(g) : g, a}); }
  if (s->model == kCGColorSpaceModelCMYK) { CGFloat k = 1 - fmax(v[0], fmax(v[1], v[2])), n = k < 1 ? 1 - k : 1; return CGColorCreate(s, (CGFloat[]){(1 - v[0] - k) / n, (1 - v[1] - k) / n, (1 - v[2] - k) / n, k, a}); }
  if (s->model != kCGColorSpaceModelRGB) return NULL;
  if (s->linear || s->wide) { CGFloat r = line(v[0]), g = line(v[1]), b = line(v[2]); if (s->wide) { v[0] = 0.8225 * r + 0.1774 * g; v[1] = 0.0332 * r + 0.9669 * g; v[2] = 0.0171 * r + 0.0724 * g + 0.9108 * b; } else { v[0] = r; v[1] = g; v[2] = b; } if (!s->linear) for (int k = 0; k < 3; k++) v[k] = curve(v[k]); }
  v[3] = a; return CGColorCreate(s, v);
}
static CGColorRef constant[3]; static pthread_once_t constant_once = PTHREAD_ONCE_INIT;
static void make_constants(void) { constant[0] = CGColorCreateGenericGray(1, 1); constant[1] = CGColorCreateGenericGray(0, 1); constant[2] = CGColorCreateGenericGray(0, 0); }
CGColorRef CGColorGetConstantColor(CFStringRef n) { pthread_once(&constant_once, make_constants); return !n ? NULL : CFEqual(n, kCGColorWhite) ? constant[0] : CFEqual(n, kCGColorBlack) ? constant[1] : CFEqual(n, kCGColorClear) ? constant[2] : NULL; }
bool CGColorEqualToColor(CGColorRef a, CGColorRef b) { return a == b || (a && b && color_equal(a, b)); }
size_t CGColorGetNumberOfComponents(CGColorRef c) { return c ? c->count : 0; }
const CGFloat *CGColorGetComponents(CGColorRef c) { return c ? c->c : NULL; }
CGFloat CGColorGetAlpha(CGColorRef c) { return c ? c->c[c->count - 1] : 0; }
CGColorSpaceRef CGColorGetColorSpace(CGColorRef c) { return c ? c->space : NULL; }
CGPatternRef CGColorGetPattern(CGColorRef c) { return c ? c->pattern : NULL; }
Pixel color_pixel(CGColorRef c, double alpha) { if (!c) return 0; CGFloat v[3]; space_to_srgb(c->space, c->c, v); return pixel_make(v[0], v[1], v[2], CGColorGetAlpha(c) * alpha); }

// ---- Patterns, functions, gradients

static void pattern_free(CFTypeRef cf) { CGPatternRef p = (CGPatternRef)cf; if (p->f.releaseInfo) p->f.releaseInfo(p->info); }
CG_CLASS(CGPattern, pattern_free, NULL, NULL)
CG_COUNT(CGPattern, CGPatternRef)
CGPatternRef CGPatternCreate(void *info, CGRect r, CGAffineTransform m, CGFloat x, CGFloat y, CGPatternTiling t, bool colored, const CGPatternCallbacks *f) { if (!f || !f->drawPattern || x == 0 || y == 0) return NULL; CGPatternRef p = CG_NEW(CGPattern); p->info = info; p->bounds = CGRectStandardize(r); p->m = m; p->xstep = fabs(x); p->ystep = fabs(y); p->colored = colored; p->f = *f; return p; }

struct CGFunction { CFRuntimeBase base; void *info; size_t in, out; CGFloat domain[2], *range; CGFunctionCallbacks f; };
static void function_free(CFTypeRef cf) { CGFunctionRef f = (CGFunctionRef)cf; if (f->f.releaseInfo) f->f.releaseInfo(f->info); free(f->range); }
CG_CLASS(CGFunction, function_free, NULL, NULL)
CG_COUNT(CGFunction, CGFunctionRef)
CGFunctionRef CGFunctionCreate(void *info, size_t in, const CGFloat *domain, size_t out, const CGFloat *range, const CGFunctionCallbacks *f) { if (!f || !f->evaluate) return NULL; CGFunctionRef n = CG_NEW(CGFunction); n->info = info; n->in = in; n->out = out; n->f = *f; n->domain[0] = domain ? domain[0] : 0; n->domain[1] = domain ? domain[1] : 1; if (range) { n->range = malloc(out * 2 * sizeof(CGFloat)); memcpy(n->range, range, out * 2 * sizeof(CGFloat)); } return n; }

CG_CLASS(CGGradient, NULL, NULL, NULL)
CG_COUNT(CGGradient, CGGradientRef)
// Colours between two places are mixed before they are multiplied with alpha.
static CGGradientRef gradient(size_t n, CGFloat (*v)[4], const CGFloat *at) {
  CGGradientRef g = CG_NEW(CGGradient); size_t k = 0;
  for (int i = 0; i < RAMP; i++) { double t = (double)i / (RAMP - 1), p, q; while (k + 1 < n && (at ? at[k + 1] : (double)(k + 1) / (n - 1)) < t) k++; p = at ? at[k] : n > 1 ? (double)k / (n - 1) : 0; size_t j = MIN2(k + 1, n - 1); q = at ? at[j] : n > 1 ? (double)j / (n - 1) : 1; double m = t <= p || q <= p ? t > p : fmin(1, (t - p) / (q - p)); CGFloat c[4]; for (int e = 0; e < 4; e++) c[e] = v[k][e] + (v[j][e] - v[k][e]) * m; g->ramp[i] = pixel_make(c[0], c[1], c[2], c[3]); }
  return g;
}
CGGradientRef CGGradientCreateWithColorComponents(CGColorSpaceRef s, const CGFloat *c, const CGFloat *at, size_t n) { if (!n || !c) return NULL; if (!s) s = space_shared(kCGColorSpaceModelRGB); size_t k = CGColorSpaceGetNumberOfComponents(s) + 1; CGFloat (*v)[4] = malloc(n * sizeof *v); for (size_t i = 0; i < n; i++) { space_to_srgb(s, c + i * k, v[i]); v[i][3] = c[i * k + k - 1]; } CGGradientRef g = gradient(n, v, at); free(v); return g; }
CGGradientRef CGGradientCreateWithColors(CGColorSpaceRef s, CFArrayRef a, const CGFloat *at) { CFIndex n = a ? CFArrayGetCount(a) : 0; if (!n) return NULL; CGFloat (*v)[4] = malloc((size_t)n * sizeof *v); for (CFIndex i = 0; i < n; i++) { CGColorRef c = (CGColorRef)CFArrayGetValueAtIndex(a, i); space_to_srgb(c->space, c->c, v[i]); v[i][3] = CGColorGetAlpha(c); } CGGradientRef g = gradient((size_t)n, v, at); free(v); return g; }

CG_CLASS(CGShading, NULL, NULL, NULL)
CG_COUNT(CGShading, CGShadingRef)
CGShadingRef CGShadingCreateRadial(CGColorSpaceRef s, CGPoint a, CGFloat ra, CGPoint b, CGFloat rb, CGFunctionRef f, bool before, bool after) {
  size_t k = CGColorSpaceGetNumberOfComponents(s); if (!s || !f || f->in != 1 || f->out < k || f->out > 16) return NULL; CGShadingRef h = CG_NEW(CGShading); h->radial = true; h->a = a; h->b = b; h->ra = ra; h->rb = rb; h->options = (before ? 1 : 0) | (after ? 2 : 0);
  for (int i = 0; i < RAMP; i++) { CGFloat in = f->domain[0] + (f->domain[1] - f->domain[0]) * i / (RAMP - 1), v[16] = {0}, o[3]; f->f.evaluate(f->info, &in, v); if (f->range) for (size_t j = 0; j < f->out; j++) v[j] = fmin(fmax(v[j], f->range[2 * j]), f->range[2 * j + 1]); space_to_srgb(s, v, o); h->ramp[i] = pixel_make(o[0], o[1], o[2], f->out > k ? v[k] : 1); }
  return h;
}
CGShadingRef CGShadingCreateAxial(CGColorSpaceRef s, CGPoint a, CGPoint b, CGFunctionRef f, bool before, bool after) { CGShadingRef h = CGShadingCreateRadial(s, a, 0, b, 0, f, before, after); if (h) h->radial = false; return h; }
CGColorSpaceRef CGColorSpaceCreateICCBased(size_t n, const CGFloat *range, CGDataProviderRef p, CGColorSpaceRef other) { if (other) return CGColorSpaceRetain(other); return n == 1 ? CGColorSpaceCreateDeviceGray() : n == 4 ? CGColorSpaceCreateDeviceCMYK() : n == 3 ? CGColorSpaceCreateDeviceRGB() : NULL; }
