// Colours, paths, gradients and text on top of CoreGraphics and CoreText.
#import "textlines.h"
#import "color.h"
#import "kit.h"
#include <stdarg.h>

NAMED(NSCalibratedRGBColorSpace, "NSCalibratedRGBColorSpace") NAMED(NSDeviceRGBColorSpace, "NSDeviceRGBColorSpace") NAMED(NSCalibratedWhiteColorSpace, "NSCalibratedWhiteColorSpace") NAMED(NSDeviceWhiteColorSpace, "NSDeviceWhiteColorSpace") NAMED(NSPatternColorSpace, "NSPatternColorSpace") NAMED(NSNamedColorSpace, "NSNamedColorSpace")

// ---- Colours

// Colours of the system: their value in the light and in the dark look (ARGB).
static const struct { const char *name; uint32_t light, dark; } table[] = {{"", 0, 0},
#define LOOKS(X) X(unemphasizedSelectedTextBackgroundColor, 0xffdcdcde, 0xff46464a) X(unemphasizedSelectedTextColor, 0xff1d1d1f, 0xffe6e6e6) X(secondarySelectedControlColor, 0xffdcdcde, 0xff46464a) X(alternateSelectedControlColor, 0xff0a64d8, 0xff0a5fcc) X(highlightColor, 0xffffffff, 0xffb4b4b4) X(shadowColor, 0xff000000, 0xff000000) X(controlHighlightColor, 0xffe6e6e8, 0xff505054) X(controlLightHighlightColor, 0xffffffff, 0xff6c6c70) X(controlShadowColor, 0xffa0a0a5, 0xff2c2c2e) X(controlDarkShadowColor, 0xff6e6e73, 0xff1c1c1e) X(findHighlightColor, 0xffffff00, 0xffffff00) X(labelColor, 0xff1d1d1f, 0xffe6e6e6) X(secondaryLabelColor, 0xff6e6e73, 0xff969696) X(tertiaryLabelColor, 0xffa0a0a5, 0xff6c6c70) X(quaternaryLabelColor, 0xffc7c7cc, 0xff48484a) X(linkColor, 0xff0a64d8, 0xff4da3ff) X(placeholderTextColor, 0xffa0a0a5, 0xff6c6c70) X(windowFrameTextColor, 0xff1d1d1f, 0xffe6e6e6) X(selectedMenuItemTextColor, 0xffffffff, 0xffffffff) X(alternateSelectedControlTextColor, 0xffffffff, 0xffffffff) X(headerTextColor, 0xff1d1d1f, 0xffe6e6e6) X(separatorColor, 0xffd1d1d6, 0xff3d3d3d) X(gridColor, 0xffe5e5ea, 0xff333333) X(headerColor, 0xfff5f5f7, 0xff2a2a2c) X(knobColor, 0xffc2c2c6, 0xff5a5a5e) X(selectedKnobColor, 0xffa0a0a5, 0xff7a7a7e) X(scrollBarColor, 0xfff5f5f7, 0xff1e1e1e) X(windowFrameColor, 0xffd1d1d6, 0xff3d3d3d) X(windowBackgroundColor, 0xfff5f5f7, 0xff1e1e1e) X(underPageBackgroundColor, 0xffe5e5ea, 0xff141414) X(controlBackgroundColor, 0xffffffff, 0xff252526) X(selectedContentBackgroundColor, 0xff007aff, 0xff007aff) X(unemphasizedSelectedContentBackgroundColor, 0xffdcdce0, 0xff464646) X(textColor, 0xff1d1d1f, 0xffe6e6e6) X(textBackgroundColor, 0xffffffff, 0xff1e1e1e) X(selectedTextColor, 0xff1d1d1f, 0xffffffff) X(selectedTextBackgroundColor, 0xffb3d7ff, 0xff264f78) X(controlColor, 0xffffffff, 0xff3c3c3c) X(controlTextColor, 0xff1d1d1f, 0xffe6e6e6) X(selectedControlColor, 0xffb3d7ff, 0xff264f78) X(selectedControlTextColor, 0xff1d1d1f, 0xffffffff) X(disabledControlTextColor, 0xffa0a0a5, 0xff5a5a5a) X(keyboardFocusIndicatorColor, 0xff007aff, 0xff007aff) X(controlAccentColor, 0xff007aff, 0xff007aff) \
  X(systemRedColor, 0xffff3b30, 0xffff453a) X(systemGreenColor, 0xff34c759, 0xff30d158) X(systemBlueColor, 0xff007aff, 0xff0a84ff) X(systemOrangeColor, 0xffff9500, 0xffff9f0a) X(systemYellowColor, 0xffffcc00, 0xffffd60a) X(systemBrownColor, 0xffa2845e, 0xffac8e68) X(systemPinkColor, 0xffff2d55, 0xffff375f) X(systemPurpleColor, 0xffaf52de, 0xffbf5af2) X(systemGrayColor, 0xff8e8e93, 0xff98989d) X(systemTealColor, 0xff30b0c7, 0xff40c8e0) X(systemIndigoColor, 0xff5856d6, 0xff5e5ce6)
#define X(n, l, d) {#n, l, d},
  LOOKS(X)
#undef X
};
enum { LOOK_NONE,
#define X(n, l, d) LOOK_##n,
  LOOKS(X)
#undef X
};
static CGFloat unit(CGFloat v) { return v < 0 || v != v ? 0 : v > 1 ? 1 : v; }
@implementation NSColor
static NSColor *made(CGFloat r, CGFloat g, CGFloat b, CGFloat a) { NSColor *c = [[[NSColor alloc] init] autorelease]; c->_v[0] = unit(r); c->_v[1] = unit(g); c->_v[2] = unit(b); c->_v[3] = unit(a); return c; }
static NSColor *look(int i) { static NSColor *all[sizeof table / sizeof *table]; @synchronized([NSColor class]) { if (!all[i]) { all[i] = [[NSColor alloc] init]; all[i]->_system = i; } } return all[i]; }
static void values(NSColor *c, CGFloat v[4]) { if (!c->_system) { memcpy(v, c->_v, sizeof c->_v); return; } uint32_t p = display.dark ? table[c->_system].dark : table[c->_system].light; for (int i = 0; i < 3; i++) v[i] = (p >> (16 - 8 * i) & 255) / 255.; v[3] = (p >> 24) / 255.; }
#define X(n, l, d) + (NSColor *)n { return look(LOOK_##n); }
LOOKS(X)
#undef X
// Keep the dynamic colours themselves so an existing list follows appearance changes.
+ (void)mxeFillSystemList:(NSColorList *)list {
  for (size_t i = 1; i < sizeof table / sizeof *table; ++i)
    [list setColor:look(i) forKey:[NSString stringWithUTF8String:table[i].name]];
}
#define PLAIN(n, r, g, b, a) + (NSColor *)n { static NSColor *c; static dispatch_once_t o; dispatch_once(&o, ^{ c = [made(r, g, b, a) retain]; }); return c; }
PLAIN(blackColor, 0, 0, 0, 1) PLAIN(whiteColor, 1, 1, 1, 1) PLAIN(grayColor, .5, .5, .5, 1) PLAIN(darkGrayColor, 1 / 3., 1 / 3., 1 / 3., 1) PLAIN(lightGrayColor, 2 / 3., 2 / 3., 2 / 3., 1) PLAIN(redColor, 1, 0, 0, 1) PLAIN(greenColor, 0, 1, 0, 1) PLAIN(blueColor, 0, 0, 1, 1) PLAIN(cyanColor, 0, 1, 1, 1) PLAIN(yellowColor, 1, 1, 0, 1) PLAIN(magentaColor, 1, 0, 1, 1) PLAIN(orangeColor, 1, .5, 0, 1) PLAIN(purpleColor, .5, 0, .5, 1) PLAIN(brownColor, .6, .4, .2, 1) PLAIN(clearColor, 0, 0, 0, 0)
// Colours of the desktop are looked up by their name, the others have components.
- (NSInteger)type { return _system ? 2 : 0; } - (NSString *)catalogNameComponent { return _system ? @"System" : nil; } - (NSString *)colorNameComponent { return _system ? [NSString stringWithUTF8String:table[_system].name] : nil; } - (NSString *)localizedColorNameComponent { return [self colorNameComponent]; } - (NSString *)localizedCatalogNameComponent { return [self catalogNameComponent]; }
+ (NSColor *)colorWithSRGBRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a { return made(r, g, b, a); }
+ (NSColor *)colorWithCalibratedRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a { return made(r, g, b, a); }
+ (NSColor *)colorWithDeviceRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a { return made(r, g, b, a); }
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a { return made(r, g, b, a); }
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a { return made(w, w, w, a); }
+ (NSColor *)colorWithCalibratedWhite:(CGFloat)w alpha:(CGFloat)a { return made(w, w, w, a); }
+ (NSColor *)colorWithDeviceWhite:(CGFloat)w alpha:(CGFloat)a { return made(w, w, w, a); }
+ (NSColor *)colorWithCalibratedHue:(CGFloat)h saturation:(CGFloat)s brightness:(CGFloat)b alpha:(CGFloat)a { h = unit(h) * 6; s = unit(s); b = unit(b); CGFloat v[3]; for (int i = 0; i < 3; i++) { CGFloat k = fmod((i == 0 ? 5 : i == 1 ? 3 : 1) + h, 6); v[i] = b - b * s * fmax(0, fmin(fmin(k, 4 - k), 1)); } return made(v[0], v[1], v[2], a); }
+ (NSColor *)colorWithCGColor:(CGColorRef)c { if (!c) return nil; const CGFloat *v = CGColorGetComponents(c); size_t n = CGColorGetNumberOfComponents(c); if (!v) return nil; return n >= 4 ? made(v[0], v[1], v[2], v[3]) : n == 2 ? made(v[0], v[0], v[0], v[1]) : nil; }
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { if (_system) { [c encodeInt:6 forKey:@"NSColorSpace"]; [c encodeObject:@"System" forKey:@"NSCatalogName"]; [c encodeObject:[NSString stringWithUTF8String:table[_system].name] forKey:@"NSColorName"]; return; } NSData *d = [[NSString stringWithFormat:@"%g %g %g %g", _v[0], _v[1], _v[2], _v[3]] dataUsingEncoding:NSASCIIStringEncoding]; [c encodeInt:1 forKey:@"NSColorSpace"]; [c encodeBytes:[d bytes] length:[d length] forKey:@"NSRGB"]; }
// Interface files hold numbers as text. 1 and 2 are RGB, 3 and 4 grey, 6 a name.
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super init])) return nil; int kind = [c decodeIntForKey:@"NSColorSpace"]; _v[3] = 1;
  if (kind == 6) { NSString *n = [c decodeObjectForKey:@"NSColorName"]; for (size_t i = 1; i < sizeof table / sizeof *table; i++) if ([n isEqual:[NSString stringWithUTF8String:table[i].name]]) { _system = (int)i; return self; } NSColor *fallback = [[c decodeObjectForKey:@"NSColor"] retain]; [self release]; return fallback ? fallback : [[NSColor controlTextColor] retain]; }
  NSUInteger n = 0; const void *b = [c decodeBytesForKey:kind == 3 || kind == 4 ? @"NSWhite" : @"NSRGB" returnedLength:&n]; char s[128] = ""; if (b) memcpy(s, b, MIN(n, sizeof s - 1)); char *p = s; double v[4]; int k = 0; while (k < 4) { char *e; v[k] = strtod(p, &e); if (e == p) break; p = e; k++; }
  if (kind == 3 || kind == 4) { if (k > 0) _v[0] = _v[1] = _v[2] = unit(v[0]); if (k > 1) _v[3] = unit(v[1]); } else for (int i = 0; i < k; i++) _v[i] = unit(v[i]); return self;
}
- (void)dealloc { CGColorRelease(_made); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSUInteger)hash { return argb(self); }
- (BOOL)isEqual:(id)o { if (self == o) return YES; if (![o isKindOfClass:[NSColor class]]) return NO; NSColor *c = o; if (_system || c->_system) return _system == c->_system; return !memcmp(_v, c->_v, sizeof _v); }
- (NSString *)description { CGFloat v[4]; values(self, v); return _system ? [NSString stringWithFormat:@"System %s", table[_system].name] : [NSString stringWithFormat:@"NSCalibratedRGBColorSpace %g %g %g %g", v[0], v[1], v[2], v[3]]; }
- (CGColorRef)CGColor { @synchronized(self) { if (!_made || _madeFor != display.dark) { CGColorRef old = _made; CGFloat v[4]; values(self, v); _made = CGColorCreateGenericRGB(v[0], v[1], v[2], v[3]); _madeFor = display.dark; if (old) CFAutorelease(old); } return _made; } }
- (NSColor *)colorWithAlphaComponent:(CGFloat)a { CGFloat v[4]; values(self, v); return made(v[0], v[1], v[2], a); }
- (NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)c { if (!c) return nil; CGFloat a[4], b[4]; values(self, a); values(c, b); f = unit(f); for (int i = 0; i < 4; i++) a[i] += (b[i] - a[i]) * f; return made(a[0], a[1], a[2], a[3]); }
- (NSColorSpaceName)colorSpaceName {
  if (_system) return NSNamedColorSpace;
  return CGColorSpaceGetNumberOfComponents(CGColorGetColorSpace([self CGColor])) == 1 ? NSCalibratedWhiteColorSpace : NSCalibratedRGBColorSpace;
}
- (NSColor *)colorUsingColorSpaceName:(NSColorSpaceName)n { if ([n isEqual:NSPatternColorSpace]) return nil; CGFloat v[4]; values(self, v); return made(v[0], v[1], v[2], v[3]); }
- (void)getRed:(CGFloat *)r green:(CGFloat *)g blue:(CGFloat *)b alpha:(CGFloat *)a { CGFloat v[4]; values(self, v); if (r) *r = v[0]; if (g) *g = v[1]; if (b) *b = v[2]; if (a) *a = v[3]; }
- (void)getHue:(CGFloat *)h saturation:(CGFloat *)s brightness:(CGFloat *)b alpha:(CGFloat *)a { CGFloat v[4]; values(self, v); CGFloat most = fmax(v[0], fmax(v[1], v[2])), least = fmin(v[0], fmin(v[1], v[2])), d = most - least, k = !d ? 0 : most == v[0] ? fmod((v[1] - v[2]) / d + 6, 6) : most == v[1] ? (v[2] - v[0]) / d + 2 : (v[0] - v[1]) / d + 4; if (h) *h = k / 6; if (s) *s = most ? d / most : 0; if (b) *b = most; if (a) *a = v[3]; }
#define PART(name, i) - (CGFloat)name { CGFloat v[4]; values(self, v); return v[i]; }
PART(redComponent, 0) PART(greenComponent, 1) PART(blueComponent, 2) PART(alphaComponent, 3)
- (CGFloat)whiteComponent { CGFloat v[4]; values(self, v); return .299 * v[0] + .587 * v[1] + .114 * v[2]; }
- (CGFloat)hueComponent { CGFloat h; [self getHue:&h saturation:NULL brightness:NULL alpha:NULL]; return h; }
- (CGFloat)saturationComponent { CGFloat s; [self getHue:NULL saturation:&s brightness:NULL alpha:NULL]; return s; }
- (CGFloat)brightnessComponent { CGFloat b; [self getHue:NULL saturation:NULL brightness:&b alpha:NULL]; return b; }
static CGContextRef now(void) { return [[NSGraphicsContext currentContext] CGContext]; }
- (void)setFill { CGContextRef c = now(); if (c) CGContextSetFillColorWithColor(c, [self CGColor]); }
- (void)setStroke { CGContextRef c = now(); if (c) CGContextSetStrokeColorWithColor(c, [self CGColor]); }
- (void)set { [self setFill]; [self setStroke]; }
@end
uint32_t argb(NSColor *c) { CGFloat v[4]; values(c, v); return (uint32_t)lround(v[3] * 255) << 24 | (uint32_t)lround(v[0] * 255) << 16 | (uint32_t)lround(v[1] * 255) << 8 | (uint32_t)lround(v[2] * 255); }

// ---- Context

@implementation NSGraphicsContext { CGContextRef _c; CGAffineTransform _start; BOOL _flipped, _antialias; NSCompositingOperation _operation; }
static _Thread_local NSGraphicsContext *current; static _Thread_local NSMutableArray *kept;
+ (NSGraphicsContext *)currentContext { return current; }
+ (void)setCurrentContext:(NSGraphicsContext *)c { [c retain]; [current release]; current = c; }
+ (NSGraphicsContext *)graphicsContextWithCGContext:(CGContextRef)c flipped:(BOOL)f { NSGraphicsContext *g = [[[self alloc] init] autorelease]; g->_c = CGContextRetain(c); g->_start = CGContextGetCTM(c); g->_flipped = f; g->_antialias = YES; g->_operation = NSCompositingOperationSourceOver; return g; }
+ (NSGraphicsContext *)graphicsContextWithGraphicsPort:(void *)c flipped:(BOOL)f { return [self graphicsContextWithCGContext:c flipped:f]; }
- (void)dealloc { CGContextRelease(_c); [super dealloc]; }
// The saved state includes which context is the current one.
+ (void)saveGraphicsState { if (!kept) kept = [[NSMutableArray alloc] init]; [kept addObject:current ? (id)current : (id)[NSNull null]]; [current saveGraphicsState]; }
+ (void)restoreGraphicsState { id c = [[[kept lastObject] retain] autorelease]; if (!c) return; [kept removeLastObject]; [self setCurrentContext:c == [NSNull null] ? nil : c]; [current restoreGraphicsState]; }
- (void)saveGraphicsState { CGContextSaveGState(_c); }
- (void)restoreGraphicsState { CGContextRestoreGState(_c); }
- (void)flushGraphics { }
- (CGContextRef)CGContext { return _c; }
// Instead of all transformations since the context was made.
- (void)_transform:(CGAffineTransform)t { CGContextConcatCTM(_c, CGAffineTransformInvert(CGContextGetCTM(_c))); CGContextConcatCTM(_c, _start); CGContextConcatCTM(_c, t); }
- (void *)graphicsPort { return _c; }
- (BOOL)isFlipped { return _flipped; }
- (BOOL)shouldAntialias { return _antialias; }
- (void)setShouldAntialias:(BOOL)a { _antialias = a; CGContextSetShouldAntialias(_c, a); }
static CGBlendMode mode(NSCompositingOperation o) { static const CGBlendMode m[] = {kCGBlendModeClear, kCGBlendModeCopy, kCGBlendModeNormal, kCGBlendModeSourceIn, kCGBlendModeSourceOut, kCGBlendModeSourceAtop, kCGBlendModeDestinationOver, kCGBlendModeDestinationIn, kCGBlendModeDestinationOut, kCGBlendModeDestinationAtop, kCGBlendModeXOR}; return o <= NSCompositingOperationXOR ? m[o] : kCGBlendModeNormal; }
- (NSCompositingOperation)compositingOperation { return _operation; }
- (void)setCompositingOperation:(NSCompositingOperation)o { _operation = o; CGContextSetBlendMode(_c, mode(o)); }
@end
void NSRectFillUsingOperation(NSRect r, NSCompositingOperation o) { CGContextRef c = now(); if (!c) return; CGContextSaveGState(c); CGContextSetBlendMode(c, mode(o)); CGContextFillRect(c, r); CGContextRestoreGState(c); }
void NSRectFill(NSRect r) { NSRectFillUsingOperation(r, NSCompositingOperationCopy); }
void NSRectFillList(const NSRect *r, NSInteger n) { for (NSInteger i = 0; i < n; i++) NSRectFill(r[i]); }
void NSRectFillListUsingOperation(const NSRect *r, NSInteger n, NSCompositingOperation o) { for (NSInteger i = 0; i < n; i++) NSRectFillUsingOperation(r[i], o); }
void NSRectFillListWithColors(const NSRect *r, NSColor *const *k, NSInteger n) { CGContextRef c = now(); if (!c) return; CGContextSaveGState(c); for (NSInteger i = 0; i < n; i++) { [k[i] setFill]; NSRectFill(r[i]); } CGContextRestoreGState(c); }
void NSFrameRectWithWidth(NSRect r, CGFloat w) { NSRect e[4] = {{r.origin, {r.size.width, w}}, {{r.origin.x, NSMaxY(r) - w}, {r.size.width, w}}, {{r.origin.x, r.origin.y + w}, {w, r.size.height - 2 * w}}, {{NSMaxX(r) - w, r.origin.y + w}, {w, r.size.height - 2 * w}}}; NSRectFillList(e, 4); }
void NSFrameRect(NSRect r) { NSFrameRectWithWidth(r, 1); }
void NSRectClip(NSRect r) { CGContextRef c = now(); if (c) CGContextClipToRect(c, r); }
void NSEraseRect(NSRect r) { CGContextRef c = now(); if (!c) return; CGContextSaveGState(c); [[NSColor whiteColor] setFill]; NSRectFill(r); CGContextRestoreGState(c); }

// ---- Paths

static CGFloat usual_width = 1;
@implementation NSBezierPath { CGMutablePathRef _p; CGFloat _dash[8], _phase; size_t _dashes; }
@synthesize lineWidth = _lineWidth, miterLimit = _miterLimit, flatness = _flatness, lineCapStyle = _cap, lineJoinStyle = _join, windingRule = _rule;
+ (CGFloat)defaultLineWidth { return usual_width; }
+ (void)setDefaultLineWidth:(CGFloat)w { usual_width = w; }
- (id)init { if ((self = [super init])) { _p = CGPathCreateMutable(); _lineWidth = usual_width; _miterLimit = 10; _flatness = .6; } return self; }
- (void)dealloc { CGPathRelease(_p); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSBezierPath *b = [[[self class] alloc] init]; CGPathRelease(b->_p); b->_p = CGPathCreateMutableCopy(_p); b->_lineWidth = _lineWidth; b->_miterLimit = _miterLimit; b->_flatness = _flatness; b->_cap = _cap; b->_join = _join; b->_rule = _rule; b->_dashes = _dashes; b->_phase = _phase; memcpy(b->_dash, _dash, sizeof _dash); return b; }
+ (NSBezierPath *)bezierPath { return [[[self alloc] init] autorelease]; }
+ (NSBezierPath *)bezierPathWithRect:(NSRect)r { NSBezierPath *b = [self bezierPath]; [b appendBezierPathWithRect:r]; return b; }
+ (NSBezierPath *)bezierPathWithOvalInRect:(NSRect)r { NSBezierPath *b = [self bezierPath]; [b appendBezierPathWithOvalInRect:r]; return b; }
+ (NSBezierPath *)bezierPathWithRoundedRect:(NSRect)r xRadius:(CGFloat)x yRadius:(CGFloat)y { NSBezierPath *b = [self bezierPath]; [b appendBezierPathWithRoundedRect:r xRadius:x yRadius:y]; return b; }
+ (void)fillRect:(NSRect)r { CGContextRef c = now(); if (c) CGContextFillRect(c, r); }
+ (void)strokeRect:(NSRect)r { [[self bezierPathWithRect:r] stroke]; }
+ (void)strokeLineFromPoint:(NSPoint)a toPoint:(NSPoint)b { NSBezierPath *p = [self bezierPath]; [p moveToPoint:a]; [p lineToPoint:b]; [p stroke]; }
+ (void)clipRect:(NSRect)r { NSRectClip(r); }
- (CGPathRef)CGPath { return _p; } - (void)setCGPath:(CGPathRef)p { CGMutablePathRef n = p ? CGPathCreateMutableCopy(p) : CGPathCreateMutable(); CGPathRelease(_p); _p = n; }
- (void)moveToPoint:(NSPoint)p { CGPathMoveToPoint(_p, NULL, p.x, p.y); }
- (void)lineToPoint:(NSPoint)p { if (CGPathIsEmpty(_p)) [NSException raise:NSGenericException format:@"*** -[NSBezierPath lineToPoint:]: no current point"]; CGPathAddLineToPoint(_p, NULL, p.x, p.y); }
- (void)curveToPoint:(NSPoint)p controlPoint1:(NSPoint)a controlPoint2:(NSPoint)b { if (CGPathIsEmpty(_p)) [NSException raise:NSGenericException format:@"*** -[NSBezierPath curveToPoint:]: no current point"]; CGPathAddCurveToPoint(_p, NULL, a.x, a.y, b.x, b.y, p.x, p.y); }
- (void)relativeMoveToPoint:(NSPoint)p { NSPoint c = [self currentPoint]; [self moveToPoint:NSMakePoint(c.x + p.x, c.y + p.y)]; }
- (void)relativeLineToPoint:(NSPoint)p { NSPoint c = [self currentPoint]; [self lineToPoint:NSMakePoint(c.x + p.x, c.y + p.y)]; }
- (void)closePath { if (!CGPathIsEmpty(_p)) CGPathCloseSubpath(_p); }
- (void)removeAllPoints { CGPathRelease(_p); _p = CGPathCreateMutable(); }
- (void)appendBezierPath:(NSBezierPath *)b { if (b) CGPathAddPath(_p, NULL, b->_p); }
- (void)appendBezierPathWithRect:(NSRect)r { CGPathAddRect(_p, NULL, r); }
- (void)appendBezierPathWithOvalInRect:(NSRect)r { CGPathAddEllipseInRect(_p, NULL, r); }
- (void)appendBezierPathWithRoundedRect:(NSRect)r xRadius:(CGFloat)x yRadius:(CGFloat)y { r = CGRectStandardize(r); CGPathAddRoundedRect(_p, NULL, r, fmax(0, fmin(x, r.size.width / 2)), fmax(0, fmin(y, r.size.height / 2))); }
- (void)appendBezierPathWithArcFromPoint:(NSPoint)a toPoint:(NSPoint)b radius:(CGFloat)r { CGPathAddArcToPoint(_p, NULL, a.x, a.y, b.x, b.y, r); }
- (void)appendBezierPathWithArcWithCenter:(NSPoint)c radius:(CGFloat)r startAngle:(CGFloat)a endAngle:(CGFloat)b clockwise:(BOOL)cw { CGPathAddArc(_p, NULL, c.x, c.y, r, a * M_PI / 180, b * M_PI / 180, cw); }
- (void)appendBezierPathWithArcWithCenter:(NSPoint)c radius:(CGFloat)r startAngle:(CGFloat)a endAngle:(CGFloat)b { [self appendBezierPathWithArcWithCenter:c radius:r startAngle:a endAngle:b clockwise:NO]; }
- (void)setLineDash:(const CGFloat *)d count:(NSInteger)n phase:(CGFloat)p { _dashes = d ? (size_t)MAX(0, MIN(n, 8)) : 0; if (_dashes) memcpy(_dash, d, _dashes * sizeof *d); _phase = p; }
- (void)stroke { CGContextRef c = now(); if (!c) return; CGContextSaveGState(c); CGContextSetLineWidth(c, _lineWidth); CGContextSetLineCap(c, (CGLineCap)_cap); CGContextSetLineJoin(c, (CGLineJoin)_join); CGContextSetMiterLimit(c, _miterLimit); if (_dashes) CGContextSetLineDash(c, _phase, _dash, _dashes); CGContextBeginPath(c); CGContextAddPath(c, _p); CGContextStrokePath(c); CGContextRestoreGState(c); }
- (void)fill { CGContextRef c = now(); if (!c) return; CGContextBeginPath(c); CGContextAddPath(c, _p); if (_rule == NSWindingRuleEvenOdd) CGContextEOFillPath(c); else CGContextFillPath(c); }
- (void)addClip { CGContextRef c = now(); if (!c) return; if (CGPathIsEmpty(_p)) { CGContextClipToRect(c, CGRectZero); return; } CGContextBeginPath(c); CGContextAddPath(c, _p); if (_rule == NSWindingRuleEvenOdd) CGContextEOClip(c); else CGContextClip(c); }
- (void)setClip { [self addClip]; }
- (BOOL)containsPoint:(NSPoint)p { return CGPathContainsPoint(_p, NULL, p, _rule == NSWindingRuleEvenOdd); }
- (BOOL)isEmpty { return CGPathIsEmpty(_p); }
- (NSPoint)currentPoint { if (CGPathIsEmpty(_p)) [NSException raise:NSGenericException format:@"*** -[NSBezierPath currentPoint]: no current point"]; return CGPathGetCurrentPoint(_p); }
- (NSRect)bounds { NSRect r = CGPathGetPathBoundingBox(_p); return CGRectIsNull(r) ? NSZeroRect : r; }
- (NSRect)controlPointBounds { NSRect r = CGPathGetBoundingBox(_p); return CGRectIsNull(r) ? NSZeroRect : r; }
@end

@implementation NSShadow
@synthesize shadowOffset = _offset, shadowBlurRadius = _blur, shadowColor = _colour;
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { if ((self = [super init])) _colour = [[NSColor colorWithWhite:0 alpha:1 / 3.] retain]; return self; }
- (void)dealloc { [_colour release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSShadow *s = [[[self class] alloc] init]; s.shadowOffset = _offset; s.shadowBlurRadius = _blur; s.shadowColor = _colour; return s; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeDouble:_offset.width forKey:@"NSShadowHoriz"]; [c encodeDouble:_offset.height forKey:@"NSShadowVert"]; [c encodeDouble:_blur forKey:@"NSShadowBlurRadius"]; [c encodeObject:_colour forKey:@"NSShadowColor"]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _offset = NSMakeSize([c decodeDoubleForKey:@"NSShadowHoriz"], [c decodeDoubleForKey:@"NSShadowVert"]); _blur = [c decodeDoubleForKey:@"NSShadowBlurRadius"]; _colour = [[c decodeObjectForKey:@"NSShadowColor"] retain]; } return self; }
- (void)set { CGContextRef c = now(); if (c) CGContextSetShadowWithColor(c, _offset, _blur, [_colour CGColor]); }
@end

@implementation NSGradient { CGGradientRef _g; }
- (id)_colours:(NSArray *)k at:(const CGFloat *)at { if (!(self = [super init])) return nil; if ([k count] < 1) { [self release]; return nil; } NSMutableArray *a = [NSMutableArray array]; for (NSColor *c in k) [a addObject:(id)[c CGColor]]; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); _g = CGGradientCreateWithColors(s, (CFArrayRef)a, at); CGColorSpaceRelease(s); return self; }
- (id)initWithStartingColor:(NSColor *)a endingColor:(NSColor *)b { return [self _colours:[NSArray arrayWithObjects:a, b, nil] at:NULL]; }
- (id)initWithColors:(NSArray *)c { return [self _colours:c at:NULL]; }
- (id)initWithColors:(NSArray *)c atLocations:(const CGFloat *)l colorSpace:(id)s { return [self _colours:c at:l]; }
- (id)initWithColorsAndLocations:(NSColor *)c, ... { NSMutableArray *k = [NSMutableArray array]; CGFloat at[32]; va_list v; va_start(v, c); while (c && [k count] < 32) { at[[k count]] = va_arg(v, double); [k addObject:c]; c = va_arg(v, NSColor *); } va_end(v); return [self _colours:k at:at]; }
- (void)dealloc { CGGradientRelease(_g); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)drawFromPoint:(NSPoint)a toPoint:(NSPoint)b options:(NSUInteger)o { CGContextRef c = now(); if (c) CGContextDrawLinearGradient(c, _g, a, b, (CGGradientDrawingOptions)(o & 3)); }
- (void)drawInRect:(NSRect)r angle:(CGFloat)a { CGContextRef c = now(); if (!c || NSIsEmptyRect(r)) return; double t = a * M_PI / 180, dx = cos(t), dy = sin(t), k = (fabs(dx) * r.size.width + fabs(dy) * r.size.height) / 2; NSPoint m = NSMakePoint(NSMidX(r), NSMidY(r)); CGContextSaveGState(c); CGContextClipToRect(c, r); CGContextDrawLinearGradient(c, _g, CGPointMake(m.x - dx * k, m.y - dy * k), CGPointMake(m.x + dx * k, m.y + dy * k), 3); CGContextRestoreGState(c); }
- (void)drawInBezierPath:(NSBezierPath *)p angle:(CGFloat)a { CGContextRef c = now(); if (!c) return; CGContextSaveGState(c); [p addClip]; [self drawInRect:[p bounds] angle:a]; CGContextRestoreGState(c); }
@end

// ---- Fonts and paragraphs: the classes are in CoreText

const NSFontWeight NSFontWeightUltraLight = -.8, NSFontWeightThin = -.6, NSFontWeightLight = -.4, NSFontWeightRegular = 0, NSFontWeightMedium = .23, NSFontWeightSemibold = .3, NSFontWeightBold = .4, NSFontWeightHeavy = .56, NSFontWeightBlack = .62;
#define F ((CTFontRef)self)
static NSFont *family(NSString *n, CGFloat s, NSFontWeight w) { NSDictionary *d = [NSDictionary dictionaryWithObjectsAndKeys:n, (id)kCTFontFamilyNameAttribute, [NSDictionary dictionaryWithObject:[NSNumber numberWithDouble:w] forKey:(id)kCTFontWeightTrait], (id)kCTFontTraitsAttribute, nil]; CTFontDescriptorRef f = CTFontDescriptorCreateWithAttributes((CFDictionaryRef)d); CTFontRef r = CTFontCreateWithFontDescriptor(f, s > 0 ? s : 13, NULL); CFRelease(f); return [(id)r autorelease]; }
@implementation NSFont (AppKit)
+ (NSFont *)fontWithName:(NSString *)n size:(CGFloat)s { return n ? [(id)CTFontCreateWithName((CFStringRef)n, s > 0 ? s : 12, NULL) autorelease] : nil; }
+ (NSFont *)fontWithDescriptor:(NSFontDescriptor *)d size:(CGFloat)s { return d ? [(id)CTFontCreateWithFontDescriptor((CTFontDescriptorRef)d, s, NULL) autorelease] : nil; }
+ (NSFont *)systemFontOfSize:(CGFloat)s weight:(NSFontWeight)w {
  if ((s == 0 || s == [NSFont systemFontSize]) && (w == NSFontWeightRegular || w == NSFontWeightBold)) {
    CTFontUIFontType type = w == NSFontWeightBold ? kCTFontUIFontEmphasizedSystem : kCTFontUIFontSystem;
    return [(id)CTFontCreateUIFontForLanguage(type, s, NULL) autorelease];
  }
  return family(@"Inter", s, w);
}
+ (NSFont *)systemFontOfSize:(CGFloat)s { return [self systemFontOfSize:s weight:NSFontWeightRegular]; }
+ (NSFont *)boldSystemFontOfSize:(CGFloat)s { return [self systemFontOfSize:s weight:NSFontWeightBold]; }
+ (NSFont *)monospacedSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w { return family(@"JetBrains Mono", s, w); }
+ (NSFont *)monospacedDigitSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w { return family(@"Inter", s, w); }
+ (NSFont *)userFontOfSize:(CGFloat)s { return family(@"Inter", s > 0 ? s : 12, 0); }
+ (NSFont *)userFixedPitchFontOfSize:(CGFloat)s { return family(@"JetBrains Mono", s > 0 ? s : 11, 0); }
#define SAME(name, size) + (NSFont *)name:(CGFloat)s { return family(@"Inter", s > 0 ? s : size, 0); }
SAME(labelFontOfSize, 10) SAME(menuFontOfSize, 13) SAME(menuBarFontOfSize, 13) SAME(messageFontOfSize, 13) SAME(titleBarFontOfSize, 13) SAME(toolTipsFontOfSize, 11) SAME(controlContentFontOfSize, 12)
+ (CGFloat)systemFontSize { return 13; } + (CGFloat)smallSystemFontSize { return 11; } + (CGFloat)labelFontSize { return 10; }
+ (CGFloat)systemFontSizeForControlSize:(NSUInteger)k { return k == 1 ? 11 : k == 2 ? 9 : 13; }
- (NSString *)fontName { return [(id)CTFontCopyPostScriptName(F) autorelease]; }
- (NSString *)familyName { return [(id)CTFontCopyFamilyName(F) autorelease]; }
- (NSString *)displayName { return [(id)CTFontCopyDisplayName(F) autorelease]; }
- (CGFloat)pointSize { return CTFontGetSize(F); } - (CGFloat)ascender { return CTFontGetAscent(F); } - (CGFloat)descender { return -CTFontGetDescent(F); } - (CGFloat)leading { return CTFontGetLeading(F); }
- (CGFloat)capHeight { return CTFontGetCapHeight(F); } - (CGFloat)xHeight { return CTFontGetXHeight(F); } - (CGFloat)underlinePosition { return CTFontGetUnderlinePosition(F); } - (CGFloat)underlineThickness { return CTFontGetUnderlineThickness(F); } - (CGFloat)italicAngle { return CTFontGetSlantAngle(F); }
- (NSFontDescriptor *)fontDescriptor { return [(id)CTFontCopyFontDescriptor(F) autorelease]; }
- (NSRect)boundingRectForFont { return CTFontGetBoundingBox(F); }
- (NSSize)advancementForCGGlyph:(CGGlyph)glyph {
  if (glyph >= CTFontGetGlyphCount(F)) return NSZeroSize;
  CGSize advance = CGSizeZero;
  CTFontGetAdvancesForGlyphs(F, kCTFontOrientationHorizontal, &glyph, &advance, 1);
  return advance;
}
- (NSSize)advancementForGlyph:(NSGlyph)glyph {
  // Check legacy glyphs before narrowing to the 16-bit Core Graphics type.
  if (glyph == NSNullGlyph || glyph > UINT16_MAX) return NSZeroSize;
  return [self advancementForCGGlyph:(CGGlyph)glyph];
}
- (NSSize)maximumAdvancement { CGGlyph g = 0; UniChar w = 'W'; CTFontGetGlyphsForCharacters(F, &w, &g, 1); CGSize a; CTFontGetAdvancesForGlyphs(F, 0, &g, &a, 1); return [self isFixedPitch] ? NSMakeSize(a.width, 0) : NSMakeSize(CTFontGetBoundingBox(F).size.width, 0); }
- (BOOL)isFixedPitch { return (CTFontGetSymbolicTraits(F) & kCTFontTraitMonoSpace) != 0; }
- (void)set { [self setInContext:[NSGraphicsContext currentContext]]; }
- (void)setInContext:(NSGraphicsContext *)context {
  CGContextRef c = [context CGContext];
  if (!c) return;
  CGFontRef font = CTFontCopyGraphicsFont(F, NULL);
  if (!font) return;
  CGContextSetFont(c, font);
  CGContextSetFontSize(c, CTFontGetSize(F));
  CGFontRelease(font);
}
// The same font serves for the screen and for paper.
- (NSFont *)screenFont { return self; }
- (NSFont *)printerFont { return self; }
// CoreText uses scalable screen fonts with fractional advances. Fall back
// to this face for legacy integer requests without changing shared metrics.
- (NSFontRenderingMode)renderingMode { return NSFontAntialiasedRenderingMode; }
- (NSFont *)screenFontWithRenderingMode:(NSFontRenderingMode)mode {
  if (mode > NSFontAntialiasedIntegerAdvancementsRenderingMode) return nil;
  return mode == NSFontAntialiasedRenderingMode ? self.printerFont : self.screenFont;
}
- (NSFont *)fontWithSize:(CGFloat)s { return [(id)CTFontCreateCopyWithAttributes(F, s, NULL, NULL) autorelease]; }
- (NSCharacterSet *)coveredCharacterSet { return [(id)CTFontCopyCharacterSet(F) autorelease]; }
@end

CTTextAlignment NSTextAlignmentToCTTextAlignment(NSTextAlignment a) { return a == NSTextAlignmentRight ? kCTTextAlignmentRight : a == NSTextAlignmentCenter ? kCTTextAlignmentCenter : (CTTextAlignment)a; }
NSTextAlignment NSTextAlignmentFromCTTextAlignment(CTTextAlignment a) { return a == kCTTextAlignmentRight ? NSTextAlignmentRight : a == kCTTextAlignmentCenter ? NSTextAlignmentCenter : (NSTextAlignment)a; }
@implementation NSParagraphStyle (AppKit)
+ (NSParagraphStyle *)defaultParagraphStyle { static NSParagraphStyle *p; static dispatch_once_t o; dispatch_once(&o, ^{ p = [[NSParagraphStyle alloc] init]; }); return p; }
// AppKit counts like CoreText, only the types have other sizes.
#define GET(type, inner, getter, Spec) - (type)getter { inner v = 0; CTParagraphStyleGetValueForSpecifier((CTParagraphStyleRef)self, kCTParagraphStyleSpecifier##Spec, sizeof v, &v); return (type)v; }
#define EACH(X) X(CGFloat, CGFloat, lineSpacing, setLineSpacing, LineSpacing) X(CGFloat, CGFloat, paragraphSpacing, setParagraphSpacing, ParagraphSpacing) X(CGFloat, CGFloat, headIndent, setHeadIndent, HeadIndent) X(CGFloat, CGFloat, tailIndent, setTailIndent, TailIndent) X(CGFloat, CGFloat, firstLineHeadIndent, setFirstLineHeadIndent, FirstLineHeadIndent) X(CGFloat, CGFloat, minimumLineHeight, setMinimumLineHeight, MinimumLineHeight) X(CGFloat, CGFloat, maximumLineHeight, setMaximumLineHeight, MaximumLineHeight) X(CGFloat, CGFloat, lineHeightMultiple, setLineHeightMultiple, LineHeightMultiple) X(CGFloat, CGFloat, paragraphSpacingBefore, setParagraphSpacingBefore, ParagraphSpacingBefore) X(CGFloat, CGFloat, defaultTabInterval, setDefaultTabInterval, DefaultTabInterval) X(NSLineBreakMode, CTLineBreakMode, lineBreakMode, setLineBreakMode, LineBreakMode) X(NSWritingDirection, CTWritingDirection, baseWritingDirection, setBaseWritingDirection, BaseWritingDirection)
#define X(t, i, g, s, S) GET(t, i, g, S)
EACH(X)
#undef X
- (NSTextAlignment)alignment { CTTextAlignment v = 0; CTParagraphStyleGetValueForSpecifier((CTParagraphStyleRef)self, kCTParagraphStyleSpecifierAlignment, sizeof v, &v); return NSTextAlignmentFromCTTextAlignment(v); }
@end
// In CoreText: changes one value of a paragraph style that is still being made.
extern void _MXEParagraphSet(CTParagraphStyleRef p, CTParagraphStyleSpecifier s, const void *v);
@implementation NSMutableParagraphStyle (AppKit)
@dynamic alignment, lineBreakMode, lineSpacing, paragraphSpacing, headIndent, tailIndent, firstLineHeadIndent, minimumLineHeight, maximumLineHeight, lineHeightMultiple, paragraphSpacingBefore, defaultTabInterval, baseWritingDirection;
#define X(t, i, g, s, S) - (void)s:(t)value { i v = (i)value; _MXEParagraphSet((CTParagraphStyleRef)self, kCTParagraphStyleSpecifier##S, &v); }
EACH(X)
#undef X
- (void)setAlignment:(NSTextAlignment)a { CTTextAlignment v = NSTextAlignmentToCTTextAlignment(a); _MXEParagraphSet((CTParagraphStyleRef)self, kCTParagraphStyleSpecifierAlignment, &v); }
- (void)setParagraphStyle:(NSParagraphStyle *)p {
#define X(t, i, g, s, S) [self s:[p g]];
  EACH(X)
#undef X
}
@end

// ---- Text

NAMED(NSBackgroundColorAttributeName, "NSBackgroundColor") NAMED(NSForegroundColorAttributeName, "NSColor") NAMED(NSFontAttributeName, "NSFont") NAMED(NSParagraphStyleAttributeName, "NSParagraphStyle") NAMED(NSLigatureAttributeName, "NSLigature") NAMED(NSKernAttributeName, "NSKern") NAMED(NSStrikethroughStyleAttributeName, "NSStrikethrough") NAMED(NSUnderlineStyleAttributeName, "NSUnderline") NAMED(NSStrokeColorAttributeName, "NSStrokeColor") NAMED(NSStrokeWidthAttributeName, "NSStrokeWidth") NAMED(NSShadowAttributeName, "NSShadow") NAMED(NSAttachmentAttributeName, "NSAttachment") NAMED(NSLinkAttributeName, "NSLink") NAMED(NSBaselineOffsetAttributeName, "NSBaselineOffset") NAMED(NSUnderlineColorAttributeName, "NSUnderlineColor") NAMED(NSStrikethroughColorAttributeName, "NSStrikethroughColor") NAMED(NSToolTipAttributeName, "NSToolTip") NAMED(NSCursorAttributeName, "NSCursor")

NSAttributedString *for_core_text(NSAttributedString *s) {
  NSMutableAttributedString *m = [[[NSMutableAttributedString alloc] initWithAttributedString:s] autorelease]; NSUInteger n = [m length]; struct { NSString *from; CFStringRef to; } names[] = {{NSForegroundColorAttributeName, kCTForegroundColorAttributeName}, {NSBackgroundColorAttributeName, kCTBackgroundColorAttributeName}, {NSUnderlineColorAttributeName, kCTUnderlineColorAttributeName}, {NSStrokeColorAttributeName, kCTStrokeColorAttributeName}};
  for (NSUInteger i = 0; i < n;) { NSRange r; NSDictionary *a = [s attributesAtIndex:i effectiveRange:&r]; if (![a objectForKey:NSFontAttributeName]) [m addAttribute:NSFontAttributeName value:[NSFont fontWithName:@"Helvetica" size:12] range:r]; for (int k = 0; k < 4; k++) { id c = [a objectForKey:names[k].from]; if ([c isKindOfClass:[NSColor class]]) [m addAttribute:(id)names[k].to value:(id)[c CGColor] range:r]; } i = NSMaxRange(r); } return m;
}
static CTFrameRef laid_out(NSAttributedString *s, NSSize size, CGSize *used) {
  CTFramesetterRef f = CTFramesetterCreateWithAttributedString((CFAttributedStringRef)for_core_text(s)); CGSize most = CGSizeMake(size.width > 0 ? size.width : CGFLOAT_MAX, size.height > 0 ? size.height : CGFLOAT_MAX); CGSize u = CTFramesetterSuggestFrameSizeWithConstraints(f, CFRangeMake(0, 0), NULL, most, NULL); if (used) *used = CGSizeMake(ceil(u.width), ceil(u.height));
  CGPathRef p = CGPathCreateWithRect(CGRectMake(0, 0, size.width > 0 && size.width < 1e6 ? size.width : ceil(u.width) + 1, ceil(u.height) + 1), NULL); CTFrameRef r = CTFramesetterCreateFrame(f, CFRangeMake(0, 0), p, NULL); CGPathRelease(p); CFRelease(f); return (CTFrameRef)CFAutorelease(r);
}
static void strike(CTRunRef r, CGPoint at, CGContextRef c) {
  NSDictionary *a = (NSDictionary *)CTRunGetAttributes(r); if (![[a objectForKey:NSStrikethroughStyleAttributeName] intValue] || !CTRunGetGlyphCount(r)) return;
  NSFont *f = [a objectForKey:NSFontAttributeName]; NSColor *k = [a objectForKey:NSStrikethroughColorAttributeName]; if (!k) k = [a objectForKey:NSForegroundColorAttributeName];
  CGContextSetFillColorWithColor(c, [k ? k : [NSColor blackColor] CGColor]); CGContextFillRect(c, CGRectMake(at.x + CTRunGetPositionsPtr(r)[0].x, at.y + [f xHeight] / 2, CTRunGetTypographicBounds(r, CFRangeMake(0, 0), NULL, NULL, NULL), fmax(1, [f underlineThickness])));
}
void draw_line(CTLineRef l, CGPoint at, CGContextRef c) {
  for (id r in (NSArray *)CTLineGetGlyphRuns(l)) {
    NSShadow *s = [(NSDictionary *)CTRunGetAttributes((CTRunRef)r) objectForKey:NSShadowAttributeName]; CGContextSaveGState(c); if ([s isKindOfClass:[NSShadow class]]) CGContextSetShadowWithColor(c, s.shadowOffset, s.shadowBlurRadius, [s.shadowColor CGColor]);
    CGContextSetTextPosition(c, at.x, at.y); CTRunDraw((CTRunRef)r, c, CFRangeMake(0, 0)); strike((CTRunRef)r, at, c); CGContextRestoreGState(c);
  }
}
// Lines run downwards from the upper edge, in both kinds of views.
static void show(CTFrameRef f, CGContextRef c, CGFloat x, CGFloat top, BOOL flipped) {
  NSArray *lines = (NSArray *)CTFrameGetLines(f); NSUInteger n = [lines count], i = 0; if (!n) return; CGPoint *o = malloc(n * sizeof *o); CTFrameGetLineOrigins(f, CFRangeMake(0, 0), o); CGFloat h = CGPathGetBoundingBox(CTFrameGetPath(f)).size.height; CGContextSaveGState(c); CGContextTranslateCTM(c, x, top); if (flipped) CGContextScaleCTM(c, 1, -1); CGContextSetTextMatrix(c, CGAffineTransformIdentity);
  for (id l in lines) { draw_line((CTLineRef)l, CGPointMake(o[i].x, o[i].y - h), c); i++; }
  CGContextRestoreGState(c); free(o);
}
@implementation NSAttributedString (NSStringDrawing)
- (NSSize)size { CGSize u; laid_out(self, NSZeroSize, &u); return u; }
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o { CGSize u; if (!(o & NSStringDrawingUsesLineFragmentOrigin)) s = NSZeroSize; laid_out(self, NSMakeSize(s.width, 0), &u); return NSMakeRect(0, 0, u.width, s.height > 0 ? fmin(s.height, u.height) : u.height); }
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o context:(id)c { return [self boundingRectWithSize:s options:o]; }
- (void)drawAtPoint:(NSPoint)p { NSGraphicsContext *g = [NSGraphicsContext currentContext]; if (!g || ![self length]) return; CGSize u; CTFrameRef f = laid_out(self, NSZeroSize, &u); show(f, [g CGContext], p.x, [g isFlipped] ? p.y : p.y + u.height, [g isFlipped]); }
- (void)drawInRect:(NSRect)r { NSGraphicsContext *g = [NSGraphicsContext currentContext]; if (!g || ![self length] || NSIsEmptyRect(r)) return; CTFrameRef f = laid_out(self, r.size, NULL); CGContextSaveGState([g CGContext]); CGContextClipToRect([g CGContext], r); show(f, [g CGContext], r.origin.x, [g isFlipped] ? r.origin.y : NSMaxY(r), [g isFlipped]); CGContextRestoreGState([g CGContext]); }
- (void)drawWithRect:(NSRect)r options:(NSStringDrawingOptions)o { if (o & NSStringDrawingUsesLineFragmentOrigin) [self drawInRect:r]; else [self drawAtPoint:r.origin]; }
- (void)drawWithRect:(NSRect)r options:(NSStringDrawingOptions)o context:(id)c { [self drawWithRect:r options:o]; }
@end
static NSAttributedString *with(NSString *s, NSDictionary *a) { return [[[NSAttributedString alloc] initWithString:s attributes:a] autorelease]; }
@implementation NSString (NSStringDrawing)
- (NSSize)sizeWithAttributes:(NSDictionary *)a { return [with(self, a) size]; }
- (void)drawAtPoint:(NSPoint)p withAttributes:(NSDictionary *)a { [with(self, a) drawAtPoint:p]; }
- (void)drawInRect:(NSRect)r withAttributes:(NSDictionary *)a { [with(self, a) drawInRect:r]; }
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o attributes:(NSDictionary *)a { return [with(self, a) boundingRectWithSize:s options:o]; }
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o attributes:(NSDictionary *)a context:(id)c { return [with(self, a) boundingRectWithSize:s options:o]; }
@end
