// The parts of a path, one by one, and paths made from others.
#import "kit.h"

typedef struct { NSInteger count, wanted; NSBezierPathElement kind; NSPoint *points; CGPoint at, start; } Search;
// There are only cubic curves here: both controls lie two thirds of the way.
static void cubic(CGPoint from, const CGPoint *p, CGPoint out[3]) {
  out[0] = CGPointMake((from.x + 2 * p[0].x) / 3, (from.y + 2 * p[0].y) / 3);
  out[1] = CGPointMake((p[1].x + 2 * p[0].x) / 3, (p[1].y + 2 * p[0].y) / 3);
  out[2] = p[1];
}
static void find(void *info, const CGPathElement *e) {
  static const struct { NSBezierPathElement kind; int points; } kinds[] = {{NSBezierPathElementMoveTo, 1}, {NSBezierPathElementLineTo, 1}, {NSBezierPathElementCurveTo, 3}, {NSBezierPathElementCurveTo, 3}, {NSBezierPathElementClosePath, 0}};
  Search *s = info;
  const int n = kinds[e->type].points;
  CGPoint p[3];
  if (e->type == kCGPathElementAddQuadCurveToPoint) cubic(s->at, e->points, p);
  else memcpy(p, e->points, (size_t)n * sizeof *p);
  s->at = n ? p[n - 1] : s->start;
  if (e->type == kCGPathElementMoveToPoint) s->start = s->at;
  if (s->count++ != s->wanted) return;
  s->kind = kinds[e->type].kind;
  if (s->points) memcpy(s->points, p, (size_t)n * sizeof *p);
}

typedef struct { CGMutablePathRef to; CGPoint at, start; CGFloat fine; } Flat;
static void line(Flat *f, CGPoint p) { CGPathAddLineToPoint(f->to, NULL, p.x, p.y); f->at = p; }
static void curve(Flat *f, CGPoint a, CGPoint b, CGPoint c) {
  const CGPoint o = f->at;
  // How far the controls are from the straight line decides about the steps.
  const CGFloat bend = fmax(hypot(o.x - 2 * a.x + b.x, o.y - 2 * a.y + b.y), hypot(a.x - 2 * b.x + c.x, a.y - 2 * b.y + c.y));
  const int n = (int)fmin(200, fmax(1, ceil(sqrt(.75 * bend / fmax(f->fine, .01)))));
  for (int i = 1; i <= n; i++) {
    const CGFloat t = (CGFloat)i / n, u = 1 - t, k = u * u * u, l = 3 * u * u * t, m = 3 * u * t * t, q = t * t * t;
    line(f, i == n ? c : CGPointMake(k * o.x + l * a.x + m * b.x + q * c.x, k * o.y + l * a.y + m * b.y + q * c.y));
  }
}
static void flatten(void *info, const CGPathElement *e) {
  Flat *f = info;
  const CGPoint *p = e->points;
  switch (e->type) {
    case kCGPathElementMoveToPoint: CGPathMoveToPoint(f->to, NULL, p[0].x, p[0].y); f->at = f->start = p[0]; break;
    case kCGPathElementAddLineToPoint: line(f, p[0]); break;
    case kCGPathElementAddCurveToPoint: curve(f, p[0], p[1], p[2]); break;
    case kCGPathElementAddQuadCurveToPoint: { CGPoint q[3]; cubic(f->at, p, q); curve(f, q[0], q[1], q[2]); break; }
    default: CGPathCloseSubpath(f->to); f->at = f->start;
  }
}

static CGFloat usual_flatness = .6;
@implementation NSBezierPath (NSPathElements)
+ (CGFloat)defaultFlatness { return usual_flatness; }
+ (void)setDefaultFlatness:(CGFloat)f { usual_flatness = f; }
- (NSInteger)elementCount { Search s = {0, -1}; CGPathApply([self CGPath], &s, find); return s.count; }
- (NSBezierPathElement)elementAtIndex:(NSInteger)i associatedPoints:(NSPoint *)p {
  Search s = {0, i, NSBezierPathElementMoveTo, p};
  CGPathApply([self CGPath], &s, find);
  if (i < 0 || i >= s.count) [NSException raise:NSRangeException format:@"element %ld of a path with %ld", (long)i, (long)s.count];
  return s.kind;
}
- (NSBezierPathElement)elementAtIndex:(NSInteger)i { return [self elementAtIndex:i associatedPoints:NULL]; }
- (NSBezierPath *)bezierPathByFlatteningPath {
  NSBezierPath *b = [[self copy] autorelease];
  Flat f = {CGPathCreateMutable(), CGPointZero, CGPointZero, [self flatness]};
  CGPathApply([self CGPath], &f, flatten);
  [b setCGPath:f.to]; CGPathRelease(f.to);
  return b;
}
- (void)transformUsingAffineTransform:(NSAffineTransform *)t {
  const NSAffineTransformStruct s = [t transformStruct];
  const CGAffineTransform m = {s.m11, s.m12, s.m21, s.m22, s.tX, s.tY};
  CGPathRef p = CGPathCreateCopyByTransformingPath([self CGPath], &m);
  [self setCGPath:p]; CGPathRelease(p);
}
// From the current point, which goes on behind the last glyph.
- (void)appendBezierPathWithGlyphs:(uint32_t *)g count:(NSInteger)n inFont:(NSFont *)f {
  CGPoint at = [self isEmpty] ? CGPointZero : [self currentPoint];
  CGMutablePathRef all = CGPathCreateMutableCopy([self CGPath]);
  for (NSInteger i = 0; i < n; i++) {
    const CGGlyph one = (CGGlyph)g[i];
    if (g[i] > 0xffff) continue; // a line end
    const CGAffineTransform m = CGAffineTransformMakeTranslation(at.x, at.y);
    CGPathRef p = CTFontCreatePathForGlyph((CTFontRef)f, one, NULL);
    if (p) { CGPathAddPath(all, &m, p); CGPathRelease(p); }
    at.x += CTFontGetAdvancesForGlyphs((CTFontRef)f, 0, &one, NULL, 1);
  }
  CGPathMoveToPoint(all, NULL, at.x, at.y);
  [self setCGPath:all]; CGPathRelease(all);
}
- (void)appendBezierPathWithGlyph:(uint32_t)g inFont:(NSFont *)f { [self appendBezierPathWithGlyphs:&g count:1 inFont:f]; }
@end
