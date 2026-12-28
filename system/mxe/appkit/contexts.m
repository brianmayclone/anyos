// Settings of a drawing context, and contexts for measuring.
#import "kit.h"

static char window_key;
@implementation NSGraphicsContext (NSDrawingSettings)
+ (NSGraphicsContext *)graphicsContextWithWindow:(NSWindow *)w {
  // Windows show their views only. This one takes drawings and shows them nowhere.
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB();
  CGContextRef c = CGBitmapContextCreate(NULL, 1, 1, 8, 0, s, kCGImageAlphaPremultipliedLast);
  CGColorSpaceRelease(s);
  NSGraphicsContext *g = [self graphicsContextWithCGContext:c flipped:NO];
  CGContextRelease(c);
  objc_setAssociatedObject(g, &window_key, w, OBJC_ASSOCIATION_ASSIGN);
  return g;
}
- (NSUInteger)imageInterpolation {
  switch (CGContextGetInterpolationQuality([self CGContext])) {
    case kCGInterpolationNone: return 1;
    case kCGInterpolationLow: return 2;
    case kCGInterpolationMedium: return 4;
    case kCGInterpolationHigh: return 3;
    default: return 0;
  }
}
- (void)setImageInterpolation:(NSUInteger)i {
  static const CGInterpolationQuality all[] = {kCGInterpolationDefault, kCGInterpolationNone, kCGInterpolationLow, kCGInterpolationHigh, kCGInterpolationMedium};
  CGContextSetInterpolationQuality([self CGContext], i < 5 ? all[i] : kCGInterpolationDefault);
}
- (NSPoint)patternPhase { return NSZeroPoint; }
- (void)setPatternPhase:(NSPoint)p { CGContextSetPatternPhase([self CGContext], CGSizeMake(p.x, p.y)); }
@end
@implementation NSWindow (NSContexts)
- (NSGraphicsContext *)graphicsContext {
  NSGraphicsContext *g = objc_getAssociatedObject(self, &window_key);
  if (!g) objc_setAssociatedObject(self, &window_key, g = [NSGraphicsContext graphicsContextWithWindow:self], OBJC_ASSOCIATION_RETAIN);
  return g;
}
@end
