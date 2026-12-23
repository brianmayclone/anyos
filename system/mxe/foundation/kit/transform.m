// Affine transforms: a point is a row to the left of the matrix.
#import "../private.h"
#include <math.h>
typedef NSAffineTransformStruct M;
static M times(M a, M b) { return (M){a.m11 * b.m11 + a.m12 * b.m21, a.m11 * b.m12 + a.m12 * b.m22, a.m21 * b.m11 + a.m22 * b.m21, a.m21 * b.m12 + a.m22 * b.m22, a.tX * b.m11 + a.tY * b.m21 + b.tX, a.tX * b.m12 + a.tY * b.m22 + b.tY}; }
@implementation NSAffineTransform
+ (NSAffineTransform *)transform { return [[[self alloc] init] autorelease]; }
- (id)init { if ((self = [super init])) _m.m11 = _m.m22 = 1; return self; }
- (id)initWithTransform:(NSAffineTransform *)t { if ((self = [self init]) && t) _m = t->_m; return self; }
- (id)copyWithZone:(NSZone *)z { return [[[self class] alloc] initWithTransform:self]; }
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[NSData dataWithBytes:&_m length:sizeof _m] forKey:@"MXETransform"]; }
- (id)initWithCoder:(NSCoder *)c { NSData *d = [c decodeObjectForKey:@"MXETransform"]; if ((self = [self init]) && [d isKindOfClass:[NSData class]] && [d length] == sizeof _m) memcpy(&_m, [d bytes], sizeof _m); return self; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSAffineTransform class]] && !memcmp(&_m, &((NSAffineTransform *)o)->_m, sizeof _m)); } - (NSUInteger)hash { return (NSUInteger)(_m.m11 * 31 + _m.tX * 7 + _m.tY); }
- (void)translateXBy:(CGFloat)x yBy:(CGFloat)y { _m = times((M){1, 0, 0, 1, x, y}, _m); }
- (void)rotateByDegrees:(CGFloat)a { [self rotateByRadians:a * M_PI / 180]; }
- (void)rotateByRadians:(CGFloat)a { double s = sin(a), c = cos(a); _m = times((M){c, s, -s, c, 0, 0}, _m); }
- (void)scaleBy:(CGFloat)s { [self scaleXBy:s yBy:s]; }
- (void)scaleXBy:(CGFloat)x yBy:(CGFloat)y { _m = times((M){x, 0, 0, y, 0, 0}, _m); }
- (void)invert { double d = _m.m11 * _m.m22 - _m.m12 * _m.m21; if (!d) _MXERaise(NSGenericException, @"NSAffineTransform: the transform has no inverse"); M i = {_m.m22 / d, -_m.m12 / d, -_m.m21 / d, _m.m11 / d, 0, 0}; i.tX = -(_m.tX * i.m11 + _m.tY * i.m21); i.tY = -(_m.tX * i.m12 + _m.tY * i.m22); _m = i; }
- (void)appendTransform:(NSAffineTransform *)t { _m = times(_m, t->_m); }
- (void)prependTransform:(NSAffineTransform *)t { _m = times(t->_m, _m); }
- (NSPoint)transformPoint:(NSPoint)p { return NSMakePoint(p.x * _m.m11 + p.y * _m.m21 + _m.tX, p.x * _m.m12 + p.y * _m.m22 + _m.tY); }
- (NSSize)transformSize:(NSSize)s { return NSMakeSize(s.width * _m.m11 + s.height * _m.m21, s.width * _m.m12 + s.height * _m.m22); }
- (NSAffineTransformStruct)transformStruct { return _m; } - (void)setTransformStruct:(NSAffineTransformStruct)m { _m = m; }
@end
