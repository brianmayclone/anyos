// Points, sizes, rectangles and affine transforms.
#include "cg.h"
#include <float.h>

const CGPoint CGPointZero = {0, 0};
const CGSize CGSizeZero = {0, 0};
const CGRect CGRectZero = {{0, 0}, {0, 0}}, CGRectNull = {{INFINITY, INFINITY}, {0, 0}}, CGRectInfinite = {{-DBL_MAX / 2, -DBL_MAX / 2}, {DBL_MAX, DBL_MAX}};
const CGAffineTransform CGAffineTransformIdentity = {1, 0, 0, 1, 0, 0};

static CGRect std(CGRect r) { if (r.size.width < 0) { r.origin.x += r.size.width; r.size.width = -r.size.width; } if (r.size.height < 0) { r.origin.y += r.size.height; r.size.height = -r.size.height; } return r; }
CGFloat CGRectGetMinX(CGRect r) { return std(r).origin.x; }
CGFloat CGRectGetMinY(CGRect r) { return std(r).origin.y; }
CGFloat CGRectGetMaxX(CGRect r) { r = std(r); return r.origin.x + r.size.width; }
CGFloat CGRectGetMaxY(CGRect r) { r = std(r); return r.origin.y + r.size.height; }
CGFloat CGRectGetMidX(CGRect r) { return r.origin.x + r.size.width / 2; }
CGFloat CGRectGetMidY(CGRect r) { return r.origin.y + r.size.height / 2; }
CGFloat CGRectGetWidth(CGRect r) { return fabs(r.size.width); }
CGFloat CGRectGetHeight(CGRect r) { return fabs(r.size.height); }
bool CGPointEqualToPoint(CGPoint a, CGPoint b) { return a.x == b.x && a.y == b.y; }
bool CGSizeEqualToSize(CGSize a, CGSize b) { return a.width == b.width && a.height == b.height; }
bool CGRectIsNull(CGRect r) { return isinf(r.origin.x) || isinf(r.origin.y); }
bool CGRectIsInfinite(CGRect r) { return CGRectEqualToRect(r, CGRectInfinite); }
bool CGRectIsEmpty(CGRect r) { return CGRectIsNull(r) || r.size.width == 0 || r.size.height == 0; }
bool CGRectEqualToRect(CGRect a, CGRect b) { a = std(a); b = std(b); return CGPointEqualToPoint(a.origin, b.origin) && CGSizeEqualToSize(a.size, b.size); }
CGRect CGRectStandardize(CGRect r) { return CGRectIsNull(r) ? CGRectNull : std(r); }
CGRect CGRectIntegral(CGRect r) { if (CGRectIsNull(r)) return r; r = std(r); CGFloat x = floor(r.origin.x), y = floor(r.origin.y); return CGRectMake(x, y, ceil(r.origin.x + r.size.width) - x, ceil(r.origin.y + r.size.height) - y); }
CGRect CGRectInset(CGRect r, CGFloat dx, CGFloat dy) { if (CGRectIsNull(r)) return r; r = std(r); r.origin.x += dx; r.origin.y += dy; r.size.width -= 2 * dx; r.size.height -= 2 * dy; return r.size.width < 0 || r.size.height < 0 ? CGRectNull : r; }
CGRect CGRectOffset(CGRect r, CGFloat dx, CGFloat dy) { if (CGRectIsNull(r)) return r; r = std(r); r.origin.x += dx; r.origin.y += dy; return r; }
CGRect CGRectUnion(CGRect a, CGRect b) { if (CGRectIsNull(a)) return b; if (CGRectIsNull(b)) return a; a = std(a); b = std(b); CGFloat x = fmin(a.origin.x, b.origin.x), y = fmin(a.origin.y, b.origin.y); return CGRectMake(x, y, fmax(CGRectGetMaxX(a), CGRectGetMaxX(b)) - x, fmax(CGRectGetMaxY(a), CGRectGetMaxY(b)) - y); }
CGRect CGRectIntersection(CGRect a, CGRect b) { if (CGRectIsNull(a) || CGRectIsNull(b)) return CGRectNull; a = std(a); b = std(b); CGFloat x = fmax(a.origin.x, b.origin.x), y = fmax(a.origin.y, b.origin.y), w = fmin(CGRectGetMaxX(a), CGRectGetMaxX(b)) - x, h = fmin(CGRectGetMaxY(a), CGRectGetMaxY(b)) - y; return w < 0 || h < 0 ? CGRectNull : CGRectMake(x, y, w, h); }
bool CGRectContainsPoint(CGRect r, CGPoint p) { if (CGRectIsEmpty(r)) return false; r = std(r); return p.x >= r.origin.x && p.y >= r.origin.y && p.x < r.origin.x + r.size.width && p.y < r.origin.y + r.size.height; }
bool CGRectContainsRect(CGRect a, CGRect b) { return CGRectEqualToRect(CGRectUnion(a, b), a); }
bool CGRectIntersectsRect(CGRect a, CGRect b) { return !CGRectIsEmpty(CGRectIntersection(a, b)); }
void CGRectDivide(CGRect r, CGRect *slice, CGRect *rest, CGFloat n, CGRectEdge edge) {
  CGRect none; if (!slice) slice = &none; if (!rest) rest = &none; r = std(r); CGRect s = r, t = r; n = fmax(n, 0); bool x = edge == CGRectMinXEdge || edge == CGRectMaxXEdge; n = fmin(n, x ? r.size.width : r.size.height);
  if (x) { s.size.width = n; t.size.width -= n; } else { s.size.height = n; t.size.height -= n; }
  switch (edge) { case CGRectMinXEdge: t.origin.x += n; break; case CGRectMinYEdge: t.origin.y += n; break; case CGRectMaxXEdge: s.origin.x += r.size.width - n; break; case CGRectMaxYEdge: s.origin.y += r.size.height - n; break; }
  *slice = s; *rest = t;
}
static CFDictionaryRef numbers(int n, const CFStringRef *keys, const CGFloat *v) { CFNumberRef o[4]; for (int i = 0; i < n; i++) o[i] = CFNumberCreate(NULL, kCFNumberDoubleType, &v[i]); CFDictionaryRef d = CFDictionaryCreate(NULL, (const void **)keys, (const void **)o, n, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); for (int i = 0; i < n; i++) CFRelease(o[i]); return d; }
static bool read_numbers(CFDictionaryRef d, int n, const CFStringRef *keys, CGFloat *v) { if (!d) return false; for (int i = 0; i < n; i++) { CFTypeRef o = CFDictionaryGetValue(d, keys[i]); if (!o || CFGetTypeID(o) != CFNumberGetTypeID() || !CFNumberGetValue(o, kCFNumberDoubleType, &v[i])) return false; } return true; }
#define KEYS const CFStringRef k[] = {CFSTR("X"), CFSTR("Y"), CFSTR("Width"), CFSTR("Height")}
CFDictionaryRef CGPointCreateDictionaryRepresentation(CGPoint p) { KEYS; return numbers(2, k, &p.x); }
CFDictionaryRef CGSizeCreateDictionaryRepresentation(CGSize s) { KEYS; return numbers(2, k + 2, &s.width); }
CFDictionaryRef CGRectCreateDictionaryRepresentation(CGRect r) { KEYS; CGFloat v[] = {r.origin.x, r.origin.y, r.size.width, r.size.height}; return numbers(4, k, v); }
bool CGPointMakeWithDictionaryRepresentation(CFDictionaryRef d, CGPoint *p) { KEYS; CGFloat v[2]; if (!read_numbers(d, 2, k, v)) return false; *p = CGPointMake(v[0], v[1]); return true; }
bool CGSizeMakeWithDictionaryRepresentation(CFDictionaryRef d, CGSize *s) { KEYS; CGFloat v[2]; if (!read_numbers(d, 2, k + 2, v)) return false; *s = CGSizeMake(v[0], v[1]); return true; }
bool CGRectMakeWithDictionaryRepresentation(CFDictionaryRef d, CGRect *r) { KEYS; CGFloat v[4]; if (!read_numbers(d, 4, k, v)) return false; *r = CGRectMake(v[0], v[1], v[2], v[3]); return true; }

CGAffineTransform CGAffineTransformMake(CGFloat a, CGFloat b, CGFloat c, CGFloat d, CGFloat x, CGFloat y) { return (CGAffineTransform){a, b, c, d, x, y}; }
CGAffineTransform CGAffineTransformMakeTranslation(CGFloat x, CGFloat y) { return (CGAffineTransform){1, 0, 0, 1, x, y}; }
CGAffineTransform CGAffineTransformMakeScale(CGFloat x, CGFloat y) { return (CGAffineTransform){x, 0, 0, y, 0, 0}; }
CGAffineTransform CGAffineTransformMakeRotation(CGFloat r) { CGFloat s = sin(r), c = cos(r); return (CGAffineTransform){c, s, -s, c, 0, 0}; }
CGAffineTransform CGAffineTransformConcat(CGAffineTransform p, CGAffineTransform q) { return (CGAffineTransform){p.a * q.a + p.b * q.c, p.a * q.b + p.b * q.d, p.c * q.a + p.d * q.c, p.c * q.b + p.d * q.d, p.tx * q.a + p.ty * q.c + q.tx, p.tx * q.b + p.ty * q.d + q.ty}; }
CGAffineTransform CGAffineTransformTranslate(CGAffineTransform t, CGFloat x, CGFloat y) { return CGAffineTransformConcat(CGAffineTransformMakeTranslation(x, y), t); }
CGAffineTransform CGAffineTransformScale(CGAffineTransform t, CGFloat x, CGFloat y) { return CGAffineTransformConcat(CGAffineTransformMakeScale(x, y), t); }
CGAffineTransform CGAffineTransformRotate(CGAffineTransform t, CGFloat r) { return CGAffineTransformConcat(CGAffineTransformMakeRotation(r), t); }
CGAffineTransform CGAffineTransformInvert(CGAffineTransform t) { CGFloat d = t.a * t.d - t.b * t.c; if (d == 0 || !isfinite(d)) return t; return (CGAffineTransform){t.d / d, -t.b / d, -t.c / d, t.a / d, (t.c * t.ty - t.d * t.tx) / d, (t.b * t.tx - t.a * t.ty) / d}; }
bool CGAffineTransformEqualToTransform(CGAffineTransform p, CGAffineTransform q) { return p.a == q.a && p.b == q.b && p.c == q.c && p.d == q.d && p.tx == q.tx && p.ty == q.ty; }
bool CGAffineTransformIsIdentity(CGAffineTransform t) { return CGAffineTransformEqualToTransform(t, CGAffineTransformIdentity); }
CGPoint CGPointApplyAffineTransform(CGPoint p, CGAffineTransform t) { return CGPointMake(p.x * t.a + p.y * t.c + t.tx, p.x * t.b + p.y * t.d + t.ty); }
CGSize CGSizeApplyAffineTransform(CGSize s, CGAffineTransform t) { return CGSizeMake(s.width * t.a + s.height * t.c, s.width * t.b + s.height * t.d); }
CGRect CGRectApplyAffineTransform(CGRect r, CGAffineTransform t) {
  if (CGRectIsNull(r) || CGRectIsInfinite(r)) return r; r = std(r); double x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY;
  for (int i = 0; i < 4; i++) { CGPoint p = CGPointApplyAffineTransform(CGPointMake(r.origin.x + (i & 1 ? r.size.width : 0), r.origin.y + (i & 2 ? r.size.height : 0)), t); x0 = fmin(x0, p.x); y0 = fmin(y0, p.y); x1 = fmax(x1, p.x); y1 = fmax(y1, p.y); }
  return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}
static int whole(double v) { return v > -1e9 ? v < 1e9 ? (int)v : 1000000000 : -1000000000; }
Box box_around(CGRect r) { if (CGRectIsNull(r)) return (Box){0, 0, 0, 0}; r = std(r); return (Box){whole(floor(r.origin.x + 1e-6)), whole(floor(r.origin.y + 1e-6)), whole(ceil(r.origin.x + r.size.width - 1e-6)), whole(ceil(r.origin.y + r.size.height - 1e-6))}; }
