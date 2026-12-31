// Layers: pictures, colours and shapes in a tree. AppKit draws them into the
// canvas of the view that has them.
#import "layer.h"
#include "film.h"
#include <os/lock.h>
#include <pthread.h>
#include <IOSurface/IOSurface.h>
#include <math.h>
#include <objc/runtime.h>

// Any thread may change the tree while the main thread draws it. The lock is held for single
// changes and for drawing, never while methods of the program run: those may wait for each other.
static pthread_mutex_t *tree(void) {
  static pthread_mutex_t m; static dispatch_once_t once;
  dispatch_once(&once, ^{ pthread_mutexattr_t a; pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, PTHREAD_MUTEX_RECURSIVE); pthread_mutex_init(&m, &a); });
  return &m;
}
static pthread_mutex_t *hold(void) { pthread_mutex_lock(tree()); return tree(); }
static void leave(pthread_mutex_t **m) { pthread_mutex_unlock(*m); }
#define TREE __attribute__((cleanup(leave), unused)) pthread_mutex_t *held = hold();

#define NAME(k, v) NSString *const k = @v;
NAME(kCAGravityCenter, "center") NAME(kCAGravityTop, "top") NAME(kCAGravityBottom, "bottom") NAME(kCAGravityLeft, "left") NAME(kCAGravityRight, "right") NAME(kCAGravityTopLeft, "topLeft") NAME(kCAGravityTopRight, "topRight") NAME(kCAGravityBottomLeft, "bottomLeft") NAME(kCAGravityBottomRight, "bottomRight") NAME(kCAGravityResize, "resize") NAME(kCAGravityResizeAspect, "resizeAspect") NAME(kCAGravityResizeAspectFill, "resizeAspectFill")
NAME(kCAFillRuleNonZero, "non-zero") NAME(kCAFillRuleEvenOdd, "even-odd") NAME(kCAFilterLinear, "linear") NAME(kCAFilterNearest, "nearest") NAME(kCAFilterTrilinear, "trilinear") NAME(kCALineCapButt, "butt") NAME(kCALineCapRound, "round") NAME(kCALineCapSquare, "square") NAME(kCALineJoinMiter, "miter") NAME(kCALineJoinRound, "round") NAME(kCALineJoinBevel, "bevel") NAME(kCAGradientLayerAxial, "axial")
NAME(CADynamicRangeAutomatic, "automatic") NAME(CADynamicRangeStandard, "standard") NAME(CADynamicRangeConstrainedHigh, "constrainedHigh") NAME(CADynamicRangeHigh, "high") NAME(kCAContentsFormatRGBA8Uint, "RGBA8") NAME(kCAContentsFormatRGBA16Float, "RGBAh")

// ---- Transforms
const CATransform3D CATransform3DIdentity = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1};
CATransform3D CATransform3DMakeAffineTransform(CGAffineTransform t) { CATransform3D m = CATransform3DIdentity; m.m11 = t.a; m.m12 = t.b; m.m21 = t.c; m.m22 = t.d; m.m41 = t.tx; m.m42 = t.ty; return m; }
CGAffineTransform CATransform3DGetAffineTransform(CATransform3D t) { return CGAffineTransformMake(t.m11, t.m12, t.m21, t.m22, t.m41, t.m42); }
CATransform3D CATransform3DMakeTranslation(CGFloat x, CGFloat y, CGFloat z) { CATransform3D m = CATransform3DIdentity; m.m41 = x; m.m42 = y; m.m43 = z; return m; }
CATransform3D CATransform3DMakeScale(CGFloat x, CGFloat y, CGFloat z) { CATransform3D m = CATransform3DIdentity; m.m11 = x; m.m22 = y; m.m33 = z; return m; }
CATransform3D CATransform3DMakeRotation(CGFloat a, CGFloat x, CGFloat y, CGFloat z) {
  CATransform3D m = CATransform3DIdentity; CGFloat l = sqrt(x * x + y * y + z * z); if (l == 0) return m; x /= l; y /= l; z /= l; CGFloat c = cos(a), s = sin(a), k = 1 - c;
  m.m11 = c + x * x * k; m.m12 = x * y * k + z * s; m.m13 = x * z * k - y * s; m.m21 = x * y * k - z * s; m.m22 = c + y * y * k; m.m23 = y * z * k + x * s; m.m31 = x * z * k + y * s; m.m32 = y * z * k - x * s; m.m33 = c + z * z * k; return m;
}
CATransform3D CATransform3DConcat(CATransform3D a, CATransform3D b) { CATransform3D m; const CGFloat *x = (const CGFloat *)&a, *y = (const CGFloat *)&b; CGFloat *o = (CGFloat *)&m; for (int i = 0; i < 4; i++) for (int j = 0; j < 4; j++) { CGFloat s = 0; for (int k = 0; k < 4; k++) s += x[i * 4 + k] * y[k * 4 + j]; o[i * 4 + j] = s; } return m; }
CATransform3D CATransform3DTranslate(CATransform3D t, CGFloat x, CGFloat y, CGFloat z) { return CATransform3DConcat(CATransform3DMakeTranslation(x, y, z), t); }
CATransform3D CATransform3DScale(CATransform3D t, CGFloat x, CGFloat y, CGFloat z) { return CATransform3DConcat(CATransform3DMakeScale(x, y, z), t); }
CATransform3D CATransform3DRotate(CATransform3D t, CGFloat a, CGFloat x, CGFloat y, CGFloat z) { return CATransform3DConcat(CATransform3DMakeRotation(a, x, y, z), t); }
bool CATransform3DEqualToTransform(CATransform3D a, CATransform3D b) { const CGFloat *x = (const CGFloat *)&a, *y = (const CGFloat *)&b; for (int i = 0; i < 16; i++) if (x[i] != y[i]) return false; return true; }
bool CATransform3DIsIdentity(CATransform3D t) { return CATransform3DEqualToTransform(t, CATransform3DIdentity); }
bool CATransform3DIsAffine(CATransform3D t) { return t.m13 == 0 && t.m14 == 0 && t.m23 == 0 && t.m24 == 0 && t.m31 == 0 && t.m32 == 0 && t.m33 == 1 && t.m34 == 0 && t.m43 == 0 && t.m44 == 1; }

// ---- The layer
@implementation CALayer {
  CGRect _bounds, _part, _center; CGPoint _position, _anchor; CATransform3D _transform, _below; CGFloat _z, _scale, _radius, _line, _blur; float _opacity, _shade; CGColorRef _back, _edge, _dark; id _contents, _delegate, _host; IOSurfaceRef _onScreen; NSMutableArray *_layers; CALayer *_super, *_mask; NSMutableDictionary *_extra, *_moves;
  BOOL _hidden, _flipped, _clips, _dirty, _unplaced, _again, _drawn;
}
@dynamic frame, sublayers, superlayer, contents, delegate, mask, backgroundColor, borderColor, shadowColor, shadowPath;
@synthesize contentsFormat, drawsAsynchronously, shouldRasterize, doubleSided, allowsEdgeAntialiasing, edgeAntialiasingMask, contentsOpaque, allowsGroupOpacity, autoresizingMask, maskedCorners, contentsGravity = _gravity, minificationFilter, magnificationFilter, name, filters, backgroundFilters, compositingFilter, layoutManager, actions, style, shadowOffset, rasterizationScale, opaque, needsDisplayOnBoundsChange = _again;
+ (id)layer { return [[[self alloc] init] autorelease]; } + (id)defaultValueForKey:(NSString *)k { return nil; } + (BOOL)needsDisplayForKey:(NSString *)k { return NO; } + (id)defaultActionForKey:(NSString *)k { return nil; }
- (id)init { if ((self = [super init])) { _anchor = CGPointMake(.5, .5); _transform = _below = CATransform3DIdentity; _part = _center = CGRectMake(0, 0, 1, 1); _scale = _opacity = 1; _blur = 3; _gravity = [kCAGravityResize retain]; self.maskedCorners = 15; self.doubleSided = YES; _layers = [[NSMutableArray alloc] init]; } return self; }
- (id)initWithLayer:(CALayer *)l { if ((self = [self init]) && [l isKindOfClass:[CALayer class]]) { _bounds = l->_bounds; _position = l->_position; _anchor = l->_anchor; _transform = l->_transform; _opacity = l->_opacity; } return self; }
- (id)initWithCoder:(NSCoder *)c { return [self init]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (void)dealloc { for (CALayer *l in _layers) l->_super = nil; [_layers release]; [_mask release]; objc_storeWeak(&_delegate, nil); [_contents release]; [self _shown:nil]; CGColorRelease(_back); CGColorRelease(_edge); CGColorRelease(_dark); [_extra release]; [_moves release]; [_gravity release]; [minificationFilter release]; [magnificationFilter release]; [name release]; [filters release]; [backgroundFilters release]; [compositingFilter release]; [layoutManager release]; [actions release]; [style release]; [super dealloc]; }
- (id)valueForUndefinedKey:(NSString *)k { return [_extra objectForKey:k]; } - (void)setValue:(id)v forUndefinedKey:(NSString *)k { if (!_extra) _extra = [[NSMutableDictionary alloc] init]; if (v) [_extra setObject:v forKey:k]; else [_extra removeObjectForKey:k]; }
- (void)_setHost:(id)h { _host = h; }
- (void)_changed { if (![NSThread isMainThread]) { [self performSelectorOnMainThread:@selector(_changed) withObject:nil waitUntilDone:NO]; return; } CALayer *l = self; { TREE while (l->_super) l = l->_super; } [l->_host _layerChanged]; }
#define FIELD(type, get, set, ivar, same) - (type)get { return ivar; } - (void)set:(type)v { if (same) return; ivar = v; [self _changed]; }
FIELD(CGPoint, position, setPosition, _position, CGPointEqualToPoint(v, _position)) FIELD(CGPoint, anchorPoint, setAnchorPoint, _anchor, CGPointEqualToPoint(v, _anchor)) FIELD(CATransform3D, transform, setTransform, _transform, CATransform3DEqualToTransform(v, _transform)) FIELD(CATransform3D, sublayerTransform, setSublayerTransform, _below, CATransform3DEqualToTransform(v, _below)) FIELD(CGFloat, zPosition, setZPosition, _z, v == _z)
FIELD(CGFloat, contentsScale, setContentsScale, _scale, v == _scale) FIELD(CGFloat, cornerRadius, setCornerRadius, _radius, v == _radius) FIELD(CGFloat, borderWidth, setBorderWidth, _line, v == _line) FIELD(CGFloat, shadowRadius, setShadowRadius, _blur, v == _blur) FIELD(float, opacity, setOpacity, _opacity, v == _opacity) FIELD(float, shadowOpacity, setShadowOpacity, _shade, v == _shade)
FIELD(BOOL, isHidden, setHidden, _hidden, v == _hidden) FIELD(BOOL, isGeometryFlipped, setGeometryFlipped, _flipped, v == _flipped) FIELD(BOOL, masksToBounds, setMasksToBounds, _clips, v == _clips) FIELD(CGRect, contentsRect, setContentsRect, _part, CGRectEqualToRect(v, _part)) FIELD(CGRect, contentsCenter, setContentsCenter, _center, CGRectEqualToRect(v, _center))
#define COLOR(get, set, ivar) - (CGColorRef)get { return ivar; } - (void)set:(CGColorRef)v { TREE CGColorRetain(v); CGColorRelease(ivar); ivar = v; [self _changed]; }
COLOR(backgroundColor, setBackgroundColor, _back) COLOR(borderColor, setBorderColor, _edge) COLOR(shadowColor, setShadowColor, _dark) - (CGPathRef)shadowPath { return NULL; } - (void)setShadowPath:(CGPathRef)p { }
- (CGRect)bounds { return _bounds; }
- (void)setBounds:(CGRect)r { if (CGRectEqualToRect(r, _bounds)) return; CGSize old = _bounds.size; _bounds = r; if (!CGSizeEqualToSize(old, r.size)) { [self setNeedsLayout]; if (_again) [self setNeedsDisplay]; for (CALayer *l in [self sublayers]) [l resizeWithOldSuperlayerSize:old]; } [self _changed]; }
- (CGAffineTransform)_toSuper { CGAffineTransform t = CGAffineTransformMakeTranslation(-_bounds.origin.x - _anchor.x * _bounds.size.width, -_bounds.origin.y - _anchor.y * _bounds.size.height); if (_flipped) t = CGAffineTransformConcat(CGAffineTransformMake(1, 0, 0, -1, 0, 2 * _bounds.origin.y + _bounds.size.height), t); t = CGAffineTransformConcat(t, CATransform3DGetAffineTransform(_transform)); return CGAffineTransformConcat(t, CGAffineTransformMakeTranslation(_position.x, _position.y)); }
- (CGRect)frame { return CGRectApplyAffineTransform(_bounds, [self _toSuper]); }
- (void)setFrame:(CGRect)r { CGSize s = CGSizeApplyAffineTransform(r.size, CGAffineTransformInvert(CATransform3DGetAffineTransform(_transform))); [self setPosition:CGPointMake(r.origin.x + _anchor.x * r.size.width, r.origin.y + _anchor.y * r.size.height)]; [self setBounds:(CGRect){_bounds.origin, {fabs(s.width), fabs(s.height)}}]; }
- (void)resizeSublayersWithOldSize:(CGSize)s { for (CALayer *l in [self sublayers]) [l resizeWithOldSuperlayerSize:s]; }
static void stretch(CGFloat *at, CGFloat *size, CGFloat old, CGFloat now, unsigned m) { int n = !!(m & 1) + !!(m & 2) + !!(m & 4); if (!n) return; CGFloat d = (now - old) / n; if (m & 1) *at += d; if (m & 2) *size += d; }
- (void)resizeWithOldSuperlayerSize:(CGSize)s { unsigned m = self.autoresizingMask; if (!m || !_super) return; CGRect r = [self frame]; stretch(&r.origin.x, &r.size.width, s.width, _super->_bounds.size.width, m & 7); stretch(&r.origin.y, &r.size.height, s.height, _super->_bounds.size.height, m >> 3); [self setFrame:r]; }
- (CGAffineTransform)affineTransform { return CATransform3DGetAffineTransform(_transform); } - (void)setAffineTransform:(CGAffineTransform)t { [self setTransform:CATransform3DMakeAffineTransform(t)]; }
// Any thread may give a layer new contents while the main thread draws the old ones.
static os_unfair_lock content_lock = OS_UNFAIR_LOCK_INIT;
- (id)contents { os_unfair_lock_lock(&content_lock); id c = [_contents retain]; os_unfair_lock_unlock(&content_lock); return [c autorelease]; } // Without an autorelease: threads that draw films often have no pool.
- (BOOL)_holds:(id)c { os_unfair_lock_lock(&content_lock); BOOL y = _contents == c; os_unfair_lock_unlock(&content_lock); return y; }
- (void)_take:(id)c { os_unfair_lock_lock(&content_lock); id old = _contents; _contents = c; os_unfair_lock_unlock(&content_lock); [old release]; }
- (void)setContents:(id)c { [self _take:[c retain]]; _drawn = NO; [self _changed]; } // the same memory may show something new
// Chromium drew into the picture that the layer already shows.
- (void)setContentsChanged { if (_contents) [self setContents:_contents]; }
- (id)delegate { return objc_loadWeak(&_delegate); } - (void)setDelegate:(id)d { objc_storeWeak(&_delegate, d); }
- (BOOL)contentsAreFlipped { BOOL f = NO; for (CALayer *l = self; l; l = l->_super) f ^= l->_flipped; return f; } - (BOOL)wantsExtendedDynamicRangeContent { return NO; } - (void)setWantsExtendedDynamicRangeContent:(BOOL)y { }
// The screen shows the usual range of brightness.
- (NSString *)preferredDynamicRange { return @"standard"; } - (void)setPreferredDynamicRange:(NSString *)r { } - (CGFloat)contentsHeadroom { return 0; } - (void)setContentsHeadroom:(CGFloat)h { }

// Tree
- (CALayer *)superlayer { return _super; } - (NSArray *)sublayers { TREE return [_layers count] ? [[_layers copy] autorelease] : nil; }
- (void)setSublayers:(NSArray *)a { TREE for (CALayer *l in [[_layers copy] autorelease]) if (![a containsObject:l]) [l removeFromSuperlayer]; for (CALayer *l in a) [self addSublayer:l]; }
- (void)insertSublayer:(CALayer *)l atIndex:(unsigned)i { TREE if (!l || l == self) return; for (CALayer *p = _super; p; p = p->_super) if (p == l) [NSException raise:NSInvalidArgumentException format:@"a layer cannot be inside itself"]; [l retain]; [l removeFromSuperlayer]; [_layers insertObject:l atIndex:MIN((NSUInteger)i, [_layers count])]; l->_super = self; [l release]; [self setNeedsLayout]; [self _changed]; }
- (void)addSublayer:(CALayer *)l { [self insertSublayer:l atIndex:UINT_MAX]; }
- (void)insertSublayer:(CALayer *)l below:(CALayer *)o { TREE if (l == o) return; [[l retain] autorelease]; if (l->_super == self) [l removeFromSuperlayer]; NSUInteger i = o ? [_layers indexOfObjectIdenticalTo:o] : 0; [self insertSublayer:l atIndex:i == NSNotFound ? 0 : (unsigned)i]; }
- (void)insertSublayer:(CALayer *)l above:(CALayer *)o { TREE if (l == o) return; [[l retain] autorelease]; if (l->_super == self) [l removeFromSuperlayer]; NSUInteger i = o ? [_layers indexOfObjectIdenticalTo:o] : NSNotFound; [self insertSublayer:l atIndex:i == NSNotFound ? UINT_MAX : (unsigned)i + 1]; }
- (void)replaceSublayer:(CALayer *)l with:(CALayer *)o { TREE if (!l || l == o || l->_super != self) return; [self insertSublayer:o above:l]; [l removeFromSuperlayer]; }
- (void)removeFromSuperlayer { TREE CALayer *p = _super; if (!p) return; [self retain]; _super = nil; [p->_layers removeObjectIdenticalTo:self]; [p setNeedsLayout]; [p _changed]; [self autorelease]; }
- (CALayer *)mask { return _mask; } - (void)setMask:(CALayer *)m { TREE if (m == _mask) return; [m retain]; [_mask release]; _mask = m; [self _changed]; }
static CGAffineTransform up(CALayer *l) { CGAffineTransform t = CGAffineTransformIdentity; for (; l; l = l->_super) t = CGAffineTransformConcat(t, [l _toSuper]); return t; }
static CGAffineTransform between(CALayer *a, CALayer *b) { return a == b ? CGAffineTransformIdentity : CGAffineTransformConcat(up(a), CGAffineTransformInvert(up(b))); }
- (CGPoint)convertPoint:(CGPoint)p fromLayer:(CALayer *)l { return CGPointApplyAffineTransform(p, between(l, self)); } - (CGPoint)convertPoint:(CGPoint)p toLayer:(CALayer *)l { return CGPointApplyAffineTransform(p, between(self, l)); }
- (CGRect)convertRect:(CGRect)r fromLayer:(CALayer *)l { return CGRectApplyAffineTransform(r, between(l, self)); } - (CGRect)convertRect:(CGRect)r toLayer:(CALayer *)l { return CGRectApplyAffineTransform(r, between(self, l)); } - (CFTimeInterval)convertTime:(CFTimeInterval)t fromLayer:(CALayer *)l { return t; } - (CFTimeInterval)convertTime:(CFTimeInterval)t toLayer:(CALayer *)l { return t; }
- (BOOL)containsPoint:(CGPoint)p { return CGRectContainsPoint(_bounds, p); }
- (CALayer *)hitTest:(CGPoint)p { if (_hidden || _opacity <= 0) return nil; p = CGPointApplyAffineTransform(p, CGAffineTransformInvert([self _toSuper])); BOOL in = [self containsPoint:p]; if (_clips && !in) return nil; for (CALayer *l in [_layers reverseObjectEnumerator]) { CALayer *h = [l hitTest:p]; if (h) return h; } return in ? self : nil; }
// Changes show at once, so an animation has ended when it begins.
- (void)addAnimation:(id)a forKey:(NSString *)k { if (!a) return; id d = [a respondsToSelector:@selector(delegate)] ? [a delegate] : nil; dispatch_async(dispatch_get_main_queue(), ^{ if ([d respondsToSelector:@selector(animationDidStart:)]) [d animationDidStart:a]; if ([d respondsToSelector:@selector(animationDidStop:finished:)]) [d animationDidStop:a finished:YES]; }); }
- (void)animationDidStart:(id)a { } - (void)animationDidStop:(id)a finished:(BOOL)y { }
- (void)removeAnimationForKey:(NSString *)k { } - (void)removeAllAnimations { } - (NSArray *)animationKeys { return nil; } - (id)animationForKey:(NSString *)k { return nil; } - (id)actionForKey:(NSString *)k { return nil; } - (id)presentationLayer { return self; } - (id)modelLayer { return self; }

// Contents
// Subclasses may call either one from the other.
- (void)setNeedsDisplay { _dirty = YES; [self _changed]; } - (void)setNeedsDisplayInRect:(CGRect)r { _dirty = YES; [self _changed]; } - (BOOL)needsDisplay { return _dirty; } - (void)displayIfNeeded { if (_dirty) [self display]; }
- (void)setNeedsLayout { _unplaced = YES; [self _changed]; } - (BOOL)needsLayout { return _unplaced; } - (void)layoutIfNeeded { if (_unplaced) { _unplaced = NO; [self layoutSublayers]; } for (CALayer *l in [self sublayers]) [l layoutIfNeeded]; }
- (void)layoutSublayers { id d = [self delegate]; if ([d respondsToSelector:@selector(layoutSublayersOfLayer:)]) [d layoutSublayersOfLayer:self]; }
- (void)drawInContext:(CGContextRef)c { id d = [self delegate]; if ([d respondsToSelector:@selector(drawLayer:inContext:)]) [d drawLayer:self inContext:c]; }
// What layers around this one leave of it.
- (CGRect)visibleRect { CGRect r = _bounds; for (CALayer *l = [self superlayer]; l; l = [l superlayer]) if ([l masksToBounds] || ![l superlayer]) r = CGRectIntersection(r, [self convertRect:[l bounds] fromLayer:l]); return CGRectIsNull(r) ? CGRectZero : r; }
- (void)_displayed { _dirty = NO; }
- (void)display {
  _dirty = NO; id d = [self delegate]; if ([d respondsToSelector:@selector(displayLayer:)]) { [d displayLayer:self]; return; }
  if (![d respondsToSelector:@selector(drawLayer:inContext:)] && [self methodForSelector:@selector(drawInContext:)] == [CALayer instanceMethodForSelector:@selector(drawInContext:)]) return; if ([d respondsToSelector:@selector(layerWillDraw:)]) [d layerWillDraw:self];
  size_t w = (size_t)ceil(fmin(16384, _bounds.size.width * _scale)), h = (size_t)ceil(fmin(16384, _bounds.size.height * _scale)); if (!w || !h) return; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(NULL, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(s); if (!c) return;
  if ([self contentsAreFlipped]) { CGContextTranslateCTM(c, 0, h); CGContextScaleCTM(c, 1, -1); } CGContextScaleCTM(c, _scale, _scale); CGContextTranslateCTM(c, -_bounds.origin.x, -_bounds.origin.y); [self drawInContext:c]; CGImageRef i = CGBitmapContextCreateImage(c); CGContextRelease(c); [self _take:(id)i]; _drawn = YES;
}
- (void)_prepare { [self layoutIfNeeded]; [self _display]; } - (void)_display { [self displayIfNeeded]; for (CALayer *l in [self sublayers]) if (!l->_hidden) [l _display]; }

// Drawing
- (BOOL)_shows { return NO; } // what a subclass draws
- (BOOL)_empty { TREE if (_contents || _back || (_line > 0) || [self _shows]) return NO; for (CALayer *l in _layers) if (!l->_hidden && ![l _empty]) return NO; return YES; }
- (CGPathRef)_outline CF_RETURNS_RETAINED { CGFloat r = fmin(_radius, fmin(_bounds.size.width, _bounds.size.height) / 2); return r > 0 ? CGPathCreateWithRoundedRect(_bounds, r, r, NULL) : CGPathCreateWithRect(_bounds, NULL); }
static BOOL surface(id c) { return [c isKindOfClass:NSClassFromString(@"IOSurface")]; }
static BOOL has_alpha(uint32_t format) { return format == 'BGRA' || format == 'RGBA'; }
static CGImageRef picture(id c, CGFloat scale) CF_RETURNS_RETAINED {
  if (!c) return NULL; if (surface(c)) { IOSurfaceRef s = (IOSurfaceRef)c; uint32_t f = IOSurfaceGetPixelFormat(s); if (IOSurfaceGetPlaneCount(s) > 1) { MXESurfaceWait(s); return MXEFilmPicture(s); } if (IOSurfaceGetBytesPerElement(s) != 4) return NULL; MXESurfaceWait(s); BOOL red = f == 'RGBA'; CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB(); CGDataProviderRef p = CGDataProviderCreateWithData(NULL, IOSurfaceGetBaseAddress(s), IOSurfaceGetBytesPerRow(s) * IOSurfaceGetHeight(s), NULL);
    CGImageRef i = CGImageCreate(IOSurfaceGetWidth(s), IOSurfaceGetHeight(s), 8, 32, IOSurfaceGetBytesPerRow(s), rgb, red ? kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big : (has_alpha(f) ? kCGImageAlphaPremultipliedFirst : kCGImageAlphaNoneSkipFirst) | kCGBitmapByteOrder32Little, p, NULL, true, kCGRenderingIntentDefault); CGDataProviderRelease(p); CGColorSpaceRelease(rgb); return i; }
  if (CFGetTypeID((CFTypeRef)c) == CGImageGetTypeID()) return CGImageRetain((CGImageRef)c); SEL s = @selector(CGImageForProposedRect:context:hints:); if ([c respondsToSelector:s]) return CGImageRetain(((CGImageRef (*)(id, SEL, CGRect *, id, id))[c methodForSelector:s])(c, s, NULL, nil, nil)); return NULL;
}
- (CGRect)_place:(CGSize)s down:(BOOL)down { // of a picture of this size in points
  CGRect b = _bounds; NSString *g = _gravity; if (!g || [g isEqual:kCAGravityResize] || s.width <= 0 || s.height <= 0) return b; BOOL fill = [g isEqual:kCAGravityResizeAspectFill]; if (fill || [g isEqual:kCAGravityResizeAspect]) { CGFloat x = b.size.width / s.width, y = b.size.height / s.height, k = fill ? fmax(x, y) : fmin(x, y); s.width *= k; s.height *= k; }
  NSString *low = [g lowercaseString]; CGFloat x = [low hasSuffix:@"left"] ? 0 : [low hasSuffix:@"right"] ? 1 : .5, y = [low hasPrefix:@"top"] ? !down : [low hasPrefix:@"bottom"] ? down : .5; return CGRectMake(b.origin.x + x * (b.size.width - s.width), b.origin.y + y * (b.size.height - s.height), s.width, s.height);
}
- (void)_draw:(CGContextRef)c down:(BOOL)down { } // a subclass, above the contents
// Memory is in use from when it is shown until something else is. Programs like
// those with Qt draw the next picture into other memory then. Into the same, they
// would not say that there is a new one.
- (void)_shown:(id)c { IOSurfaceRef s = c && surface(c) ? (IOSurfaceRef)c : NULL, old = _onScreen; if (s == old) return; if (s) { CFRetain(s); IOSurfaceIncrementUseCount(s); } _onScreen = s; if (old) { IOSurfaceDecrementUseCount(old); CFRelease(old); } }
- (void)_drawBack:(CGContextRef)c { TREE if (!_back) return; CGPathRef p = [self _outline]; CGContextSetFillColorWithColor(c, _back); CGContextAddPath(c, p); CGContextFillPath(c); CGPathRelease(p); }
- (void)_drawFront:(CGContextRef)c down:(BOOL)down { TREE
  CGContextSaveGState(c); if (_clips) { CGPathRef p = [self _outline]; CGContextAddPath(c, p); CGContextClip(c); CGPathRelease(p); }
  id now = [self contents]; [self _shown:now]; CGImageRef i = picture(now, _scale); if (i) {
    if (!CGRectEqualToRect(_part, CGRectMake(0, 0, 1, 1))) { CGFloat w = CGImageGetWidth(i), h = CGImageGetHeight(i); CGImageRef cut = CGImageCreateWithImageInRect(i, CGRectMake(_part.origin.x * w, _part.origin.y * h, _part.size.width * w, _part.size.height * h)); CGImageRelease(i); i = cut; }
    if (i) { CGRect r = [self _place:CGSizeMake(CGImageGetWidth(i) / _scale, CGImageGetHeight(i) / _scale) down:down]; CGContextSaveGState(c); if (down) { CGContextTranslateCTM(c, 0, 2 * r.origin.y + r.size.height); CGContextScaleCTM(c, 1, -1); } CGContextDrawImage(c, r, i); CGContextRestoreGState(c); CGImageRelease(i); }
  }
  [self _draw:c down:down]; if (!CATransform3DIsIdentity(_below)) { CGPoint m = CGPointMake(CGRectGetMidX(_bounds), CGRectGetMidY(_bounds)); CGContextTranslateCTM(c, m.x, m.y); CGContextConcatCTM(c, CATransform3DGetAffineTransform(_below)); CGContextTranslateCTM(c, -m.x, -m.y); }
  NSArray *all = _layers; for (CALayer *l in _layers) if (l->_z != 0) { all = [_layers sortedArrayWithOptions:NSSortStable usingComparator:^NSComparisonResult(CALayer *a, CALayer *b) { return a->_z < b->_z ? NSOrderedAscending : a->_z > b->_z ? NSOrderedDescending : NSOrderedSame; }]; break; }
  for (CALayer *l in all) [l _render:c down:down]; CGContextRestoreGState(c);
  if (_line > 0) { CGFloat h = _line / 2; CGRect b = CGRectInset(_bounds, h, h); if (b.size.width > 0 && b.size.height > 0) { CGFloat r = fmax(0, fmin(_radius - h, fmin(b.size.width, b.size.height) / 2)); CGPathRef p = r > 0 ? CGPathCreateWithRoundedRect(b, r, r, NULL) : CGPathCreateWithRect(b, NULL); CGContextSaveGState(c); if (_edge) CGContextSetStrokeColorWithColor(c, _edge); else CGContextSetRGBStrokeColor(c, 0, 0, 0, 1); CGContextSetLineWidth(c, _line); CGContextAddPath(c, p); CGContextStrokePath(c); CGContextRestoreGState(c); CGPathRelease(p); } }
}
// From the coordinates of the layer above.
- (void)_render:(CGContextRef)c down:(BOOL)down { TREE
  if (_hidden || _opacity <= 0 || [self _empty]) { [self _shown:nil]; return; } CGContextSaveGState(c); CGContextConcatCTM(c, [self _toSuper]); down ^= _flipped; if ([_mask isKindOfClass:[CAShapeLayer class]] && [(CAShapeLayer *)_mask path]) { CGAffineTransform t = [_mask _toSuper]; CGPathRef p = CGPathCreateCopyByTransformingPath([(CAShapeLayer *)_mask path], &t); CGContextAddPath(c, p); CGContextClip(c); CGPathRelease(p); }
  BOOL group = _opacity < 1; if (group) { CGContextSetAlpha(c, _opacity); CGContextBeginTransparencyLayer(c, NULL); } [self _drawBack:c]; [self _drawFront:c down:down]; if (group) CGContextEndTransparencyLayer(c); CGContextRestoreGState(c);
}
- (void)renderInContext:(CGContextRef)c { [self _prepare]; [self _drawBack:c]; [self _drawFront:c down:_flipped]; }
// Most programs that fill a window by themselves have one picture as large as the window.
- (BOOL)_copyTo:(uint32_t *)pixels width:(size_t)w height:(size_t)h down:(BOOL)down { TREE
  CALayer *l = self, *one = nil; CGPoint at = CGPointZero; for (;;) {
    if (l->_line > 0 || l->_radius > 0 || l->_opacity < 1 || l->_mask || [l _shows] || !CATransform3DIsIdentity(l->_transform) || !CATransform3DIsIdentity(l->_below)) return NO; if (l->_contents) { one = l; for (CALayer *s in l->_layers) if (!s->_hidden && ![s _empty]) return NO; break; }
    CALayer *next = nil; for (CALayer *s in l->_layers) if (!s->_hidden && ![s _empty]) { if (next) return NO; next = s; } if (!next || next->_flipped) return NO; CGRect f = [next frame]; if (!CGSizeEqualToSize(f.size, l->_bounds.size)) return NO; at.x = f.origin.x - l->_bounds.origin.x; at.y = f.origin.y - l->_bounds.origin.y; if (at.x != 0 || at.y != 0) return NO; l = next;
  }
  id shown = [one contents]; if (!surface(shown) || !CGRectEqualToRect(one->_part, CGRectMake(0, 0, 1, 1))) return NO; IOSurfaceRef s = (IOSurfaceRef)shown; uint32_t f = IOSurfaceGetPixelFormat(s); if (f == 'RGBA' || IOSurfaceGetBytesPerElement(s) != 4 || IOSurfaceGetWidth(s) != w || IOSurfaceGetHeight(s) != h) return NO;
  if (![one->_gravity isEqual:kCAGravityResize] && !(one->_scale * one->_bounds.size.width == w && one->_scale * one->_bounds.size.height == h)) return NO; MXESurfaceWait(s); const uint8_t *from = IOSurfaceGetBaseAddress(s); size_t row = IOSurfaceGetBytesPerRow(s); for (size_t y = 0; y < h; y++) memcpy(pixels + y * w, from + y * row, w * 4);
  if (!has_alpha(f)) for (size_t i = 0; i < w * h; i++) pixels[i] |= 0xff000000; else if (_back) return NO; [one _shown:shown]; return YES;
}
@end

@implementation CAShapeLayer { CGPathRef _path; CGColorRef _fill, _stroke; }
@synthesize fillRule, lineCap, lineJoin, lineWidth, miterLimit, strokeStart, strokeEnd, lineDashPhase, lineDashPattern;
- (id)init { if ((self = [super init])) { _fill = CGColorCreateGenericRGB(0, 0, 0, 1); self.lineWidth = 1; self.miterLimit = 10; self.strokeEnd = 1; } return self; }
- (void)dealloc { CGPathRelease(_path); CGColorRelease(_fill); CGColorRelease(_stroke); [fillRule release]; [lineCap release]; [lineJoin release]; [lineDashPattern release]; [super dealloc]; }
- (CGPathRef)path { return _path; } - (void)setPath:(CGPathRef)p { TREE p = p ? CGPathCreateCopy(p) : NULL; CGPathRelease(_path); _path = p; [self _changed]; }
COLOR(fillColor, setFillColor, _fill) COLOR(strokeColor, setStrokeColor, _stroke)
- (BOOL)_shows { return _path && (_fill || _stroke); }
- (void)_draw:(CGContextRef)c down:(BOOL)down {
  if (!_path) return; if (_fill) { CGContextAddPath(c, _path); CGContextSetFillColorWithColor(c, _fill); [fillRule isEqual:kCAFillRuleEvenOdd] ? CGContextEOFillPath(c) : CGContextFillPath(c); } if (!_stroke || lineWidth <= 0) return;
  CGFloat dash[16]; size_t n = MIN((size_t)16, (size_t)[lineDashPattern count]); for (size_t i = 0; i < n; i++) dash[i] = [[lineDashPattern objectAtIndex:i] doubleValue]; CGContextSaveGState(c); if (n) CGContextSetLineDash(c, lineDashPhase, dash, n); CGContextSetLineWidth(c, lineWidth); CGContextSetMiterLimit(c, miterLimit); CGContextSetLineCap(c, [lineCap isEqual:kCALineCapRound] ? kCGLineCapRound : [lineCap isEqual:kCALineCapSquare] ? kCGLineCapSquare : kCGLineCapButt); CGContextSetLineJoin(c, [lineJoin isEqual:kCALineJoinRound] ? kCGLineJoinRound : [lineJoin isEqual:kCALineJoinBevel] ? kCGLineJoinBevel : kCGLineJoinMiter); CGContextSetStrokeColorWithColor(c, _stroke); CGContextAddPath(c, _path); CGContextStrokePath(c); CGContextRestoreGState(c);
}
@end

@implementation CAGradientLayer
@synthesize colors, locations, startPoint, endPoint, type;
- (id)init { if ((self = [super init])) { startPoint = CGPointMake(.5, 0); endPoint = CGPointMake(.5, 1); } return self; } - (void)dealloc { [colors release]; [locations release]; [type release]; [super dealloc]; }
- (BOOL)_shows { return [colors count] > 1; }
- (void)_draw:(CGContextRef)c down:(BOOL)down {
  if (![self _shows]) return; NSUInteger n = [colors count]; CGFloat *at = NULL; if ([locations count] == n) { at = calloc(n, sizeof *at); for (NSUInteger i = 0; i < n; i++) at[i] = [[locations objectAtIndex:i] doubleValue]; } CGGradientRef g = CGGradientCreateWithColors(NULL, (CFArrayRef)colors, at); free(at); if (!g) return; CGRect b = [self bounds];
  CGContextSaveGState(c); CGPathRef p = [self _outline]; CGContextAddPath(c, p); CGContextClip(c); CGPathRelease(p); CGContextDrawLinearGradient(c, g, CGPointMake(b.origin.x + startPoint.x * b.size.width, b.origin.y + startPoint.y * b.size.height), CGPointMake(b.origin.x + endPoint.x * b.size.width, b.origin.y + endPoint.y * b.size.height), 3); CGContextRestoreGState(c); CGGradientRelease(g);
}
@end
