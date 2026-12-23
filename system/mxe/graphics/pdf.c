// Pages of PDF files. `libpdf` of anyOS reads them, here they are drawn.
#include "cg.h"
#include <CoreGraphics/CGPDFDocument.h>
typedef struct Reader Reader; typedef struct Drawing Drawing;
extern Reader *mxe_pdf_open(const void *data, size_t n); extern void mxe_pdf_close(Reader *r); extern void mxe_pdf_about(const Reader *r, uint64_t out[4]); extern int mxe_pdf_page(const Reader *r, size_t page, double out[21]);
extern Drawing *mxe_pdf_draw(const Reader *r, size_t page, const double **words, size_t *n); extern const uint8_t *mxe_pdf_picture(const Drawing *d, size_t n, size_t out[3]); extern void mxe_pdf_drawn(Drawing *d);

// Pages outlive their document, so both hold the reader.
typedef struct { int count; pthread_mutex_t lock; Reader *r; } Shared;
static void shared_drop(Shared *s) { if (s && !__atomic_sub_fetch(&s->count, 1, __ATOMIC_ACQ_REL)) { mxe_pdf_close(s->r); pthread_mutex_destroy(&s->lock); free(s); } }
struct CGPDFPage { CFRuntimeBase base; Shared *from; CGPDFDocumentRef owner; size_t number; double about[21]; };
struct CGPDFDocument { CFRuntimeBase base; Shared *from; uint64_t about[4]; CFMutableArrayRef pages; };
static void page_free(CFTypeRef o) { shared_drop(((struct CGPDFPage *)o)->from); }
static void document_free(CFTypeRef o) { struct CGPDFDocument *d = (struct CGPDFDocument *)o; if (d->pages) { for (CFIndex i = 0; i < CFArrayGetCount(d->pages); i++) ((struct CGPDFPage *)CFArrayGetValueAtIndex(d->pages, i))->owner = NULL; CFRelease(d->pages); } shared_drop(d->from); }
CG_CLASS(CGPDFPage, page_free, NULL, NULL) CG_CLASS(CGPDFDocument, document_free, NULL, NULL) CG_COUNT(CGPDFDocument, CGPDFDocumentRef) CG_COUNT(CGPDFPage, CGPDFPageRef)

CGPDFDocumentRef CGPDFDocumentCreateWithProvider(CGDataProviderRef p) {
  CFDataRef data = p ? CGDataProviderCopyData(p) : NULL; Reader *r = data ? mxe_pdf_open(CFDataGetBytePtr(data), (size_t)CFDataGetLength(data)) : NULL; if (data) CFRelease(data); if (!r) return NULL;
  Shared *s = calloc(1, sizeof *s); s->count = 1; s->r = r; pthread_mutex_init(&s->lock, NULL); struct CGPDFDocument *d = CG_NEW(CGPDFDocument); d->from = s; mxe_pdf_about(r, d->about); d->pages = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  for (size_t i = 0; i < d->about[0]; i++) { struct CGPDFPage *g = CG_NEW(CGPDFPage); g->from = s; __atomic_add_fetch(&s->count, 1, __ATOMIC_RELAXED); g->owner = d; g->number = i + 1; mxe_pdf_page(r, i, g->about); CFArrayAppendValue(d->pages, g); CFRelease(g); }
  return d;
}
CGPDFDocumentRef CGPDFDocumentCreateWithURL(CFURLRef u) { CGDataProviderRef p = u ? CGDataProviderCreateWithURL(u) : NULL; CGPDFDocumentRef d = CGPDFDocumentCreateWithProvider(p); CGDataProviderRelease(p); return d; }
size_t CGPDFDocumentGetNumberOfPages(CGPDFDocumentRef d) { return d ? d->about[0] : 0; }
CGPDFPageRef CGPDFDocumentGetPage(CGPDFDocumentRef d, size_t n) { return n && n <= CGPDFDocumentGetNumberOfPages(d) ? (CGPDFPageRef)CFArrayGetValueAtIndex(d->pages, (CFIndex)n - 1) : NULL; }
bool CGPDFDocumentIsEncrypted(CGPDFDocumentRef d) { return d && d->about[1]; } bool CGPDFDocumentIsUnlocked(CGPDFDocumentRef d) { return d && !d->about[1]; } bool CGPDFDocumentUnlockWithPassword(CGPDFDocumentRef d, const char *w) { return CGPDFDocumentIsUnlocked(d); }
bool CGPDFDocumentAllowsPrinting(CGPDFDocumentRef d) { return CGPDFDocumentIsUnlocked(d); } bool CGPDFDocumentAllowsCopying(CGPDFDocumentRef d) { return CGPDFDocumentIsUnlocked(d); }
void CGPDFDocumentGetVersion(CGPDFDocumentRef d, int *major, int *minor) { if (major) *major = d ? (int)d->about[2] : 0; if (minor) *minor = d ? (int)d->about[3] : 0; }
CGPDFDocumentRef CGPDFPageGetDocument(CGPDFPageRef p) { return p ? p->owner : NULL; } size_t CGPDFPageGetPageNumber(CGPDFPageRef p) { return p ? p->number : 0; } int CGPDFPageGetRotationAngle(CGPDFPageRef p) { return p ? (int)p->about[20] : 0; }
CGRect CGPDFPageGetBoxRect(CGPDFPageRef p, CGPDFBox b) { if (!p || b < kCGPDFMediaBox || b > kCGPDFArtBox) return CGRectZero; const double *r = p->about + 4 * b; return CGRectMake(r[0], r[1], r[2] - r[0], r[3] - r[1]); }
CGAffineTransform CGPDFPageGetDrawingTransform(CGPDFPageRef p, CGPDFBox b, CGRect r, int turn, bool keep) {
  CGRect s = CGPDFPageGetBoxRect(p, b); if (CGRectIsEmpty(s)) return CGAffineTransformIdentity; int a = ((CGPDFPageGetRotationAngle(p) + turn) % 360 + 360) % 360; CGFloat w = a % 180 ? s.size.height : s.size.width, h = a % 180 ? s.size.width : s.size.height, x = r.size.width / w, y = r.size.height / h; if (keep) { x = y = MIN2(x, y); if (x > 1) x = y = 1; }
  CGAffineTransform m = CGAffineTransformMakeTranslation(-CGRectGetMidX(s), -CGRectGetMidY(s)); m = CGAffineTransformConcat(m, a == 90 ? CGAffineTransformMake(0, -1, 1, 0, 0, 0) : a == 180 ? CGAffineTransformMake(-1, 0, 0, -1, 0, 0) : a == 270 ? CGAffineTransformMake(0, 1, -1, 0, 0, 0) : CGAffineTransformIdentity);
  return CGAffineTransformConcat(CGAffineTransformConcat(m, CGAffineTransformMakeScale(x, y)), CGAffineTransformMakeTranslation(CGRectGetMidX(r), CGRectGetMidY(r)));
}

typedef struct { double fill[4], stroke[4]; } Inks; // red, green, blue, alpha
static void outline(CGContextRef c, const double *v, const double *end) {
  CGContextBeginPath(c); while (v < end) switch ((int)*v++) {
    case 0: CGContextMoveToPoint(c, v[0], v[1]); v += 2; break; case 1: CGContextAddLineToPoint(c, v[0], v[1]); v += 2; break;
    case 2: CGContextAddCurveToPoint(c, v[0], v[1], v[2], v[3], v[4], v[5]); v += 6; break; default: CGContextClosePath(c); }
}
static void gradient(CGContextRef c, const double *v, size_t n, size_t points) {
  size_t stops = (n - points - 2) / 3; const double *rgb = v + points + 2; CGFloat *k = malloc(stops * 5 * sizeof *k), *at = k + stops * 4; for (size_t i = 0; i < stops; i++) { memcpy(k + 4 * i, rgb + 3 * i, 3 * sizeof *k); k[4 * i + 3] = 1; at[i] = stops > 1 ? (double)i / (double)(stops - 1) : 0; }
  CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB); CGGradientRef g = CGGradientCreateWithColorComponents(s, k, at, stops); CGGradientDrawingOptions o = (v[points] ? kCGGradientDrawsBeforeStartLocation : 0) | (v[points + 1] ? kCGGradientDrawsAfterEndLocation : 0);
  if (points == 4) CGContextDrawLinearGradient(c, g, CGPointMake(v[0], v[1]), CGPointMake(v[2], v[3]), o); else CGContextDrawRadialGradient(c, g, CGPointMake(v[0], v[1]), v[2], CGPointMake(v[3], v[4]), v[5], o); CGGradientRelease(g); CGColorSpaceRelease(s); free(k);
}
static void picture(CGContextRef c, const Drawing *d, size_t n) {
  size_t about[3]; const uint8_t *px = mxe_pdf_picture(d, n, about); if (!px) return; size_t w = about[0], h = about[1]; CFDataRef data = CFDataCreate(NULL, px, (CFIndex)(w * h * 4)); CGDataProviderRef p = CGDataProviderCreateWithCFData(data); CFRelease(data); CGColorSpaceRef s = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
  CGImageRef i = CGImageCreate(w, h, 8, 32, w * 4, s, kCGImageAlphaLast, p, NULL, true, kCGRenderingIntentDefault); CGColorSpaceRelease(s); CGDataProviderRelease(p); CGRect unit = CGRectMake(0, 0, 1, 1); if (!i) return;
  if (about[2]) { CGContextSaveGState(c); CGContextClipToMask(c, unit, i); CGContextFillRect(c, unit); CGContextRestoreGState(c); } else CGContextDrawImage(c, unit, i); CGImageRelease(i);
}
void CGContextDrawPDFPage(CGContextRef c, CGPDFPageRef g) {
  if (!c || !g) return; const double *w; size_t n; pthread_mutex_lock(&g->from->lock); Drawing *d = mxe_pdf_draw(g->from->r, g->number - 1, &w, &n); pthread_mutex_unlock(&g->from->lock); if (!d) return;
  size_t level = 0, room = 64; Inks *k = malloc(room * sizeof *k); k[0] = (Inks){{0, 0, 0, 1}, {0, 0, 0, 1}}; CGContextSaveGState(c); CGContextSetLineWidth(c, 1); CGContextSetRGBFillColor(c, 0, 0, 0, 1); CGContextSetRGBStrokeColor(c, 0, 0, 0, 1);
#define FILL CGContextSetRGBFillColor(c, k[level].fill[0], k[level].fill[1], k[level].fill[2], k[level].fill[3])
#define STROKE CGContextSetRGBStrokeColor(c, k[level].stroke[0], k[level].stroke[1], k[level].stroke[2], k[level].stroke[3])
// Gradients, pictures and groups take the opacity of fills.
#define FADED(draw) do { CGContextSaveGState(c); CGContextSetAlpha(c, k[level].fill[3]); draw; CGContextRestoreGState(c); } while (0)
  for (const double *end = w + n; w < end;) {
    int code = (int)w[0]; size_t m = (size_t)w[1]; const double *v = w += 2; w += m;
    switch (code) {
      case 0: if (++level == room) k = realloc(k, (room *= 2) * sizeof *k); k[level] = k[level - 1]; CGContextSaveGState(c); break; case 1: level--; CGContextRestoreGState(c); break;
      case 2: CGContextConcatCTM(c, CGAffineTransformMake(v[0], v[1], v[2], v[3], v[4], v[5])); break; case 3: CGContextSetLineWidth(c, v[0]); break; case 4: CGContextSetLineCap(c, (CGLineCap)v[0]); break; case 5: CGContextSetLineJoin(c, (CGLineJoin)v[0]); break; case 6: CGContextSetMiterLimit(c, v[0]); break; case 7: CGContextSetLineDash(c, v[0], m > 1 ? v + 1 : NULL, m - 1); break;
      case 8: memcpy(k[level].fill, v, 3 * sizeof *v); FILL; break; case 9: memcpy(k[level].stroke, v, 3 * sizeof *v); STROKE; break; case 10: k[level].fill[3] = v[0]; FILL; break; case 11: k[level].stroke[3] = v[0]; STROKE; break; case 12: CGContextSetBlendMode(c, (CGBlendMode)v[0]); break;
      case 13: outline(c, v + 1, w); CGContextDrawPath(c, v[0] ? kCGPathEOFill : kCGPathFill); break; case 14: outline(c, v + 1, w); CGContextStrokePath(c); break; case 15: outline(c, v + 1, w); CGContextDrawPath(c, v[0] ? kCGPathEOFillStroke : kCGPathFillStroke); break; case 16: outline(c, v + 1, w); if (v[0]) CGContextEOClip(c); else CGContextClip(c); break;
      case 17: FADED(gradient(c, v, m, 4)); break; case 18: FADED(gradient(c, v, m, 6)); break; case 19: FADED(picture(c, d, (size_t)v[0])); break;
      case 20: CGContextSaveGState(c); CGContextSetAlpha(c, k[level].fill[3]); CGContextBeginTransparencyLayer(c, NULL); if (++level == room) k = realloc(k, (room *= 2) * sizeof *k); k[level] = k[level - 1]; k[level].fill[3] = k[level].stroke[3] = 1; FILL; STROKE; break;
      case 21: level--; CGContextEndTransparencyLayer(c); CGContextRestoreGState(c); break;
    }
  }
  CGContextRestoreGState(c); free(k); mxe_pdf_drawn(d);
}
