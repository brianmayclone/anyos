// Colours that repeat a picture.
#import "color.h"

@interface MXEPatternColor : NSColor { @public NSImage *_image; CGColorRef _pattern; }
@end

static void paint(void *info, CGContextRef c) {
  CGImageRef i = info;
  CGContextDrawImage(c, CGRectMake(0, 0, CGImageGetWidth(i), CGImageGetHeight(i)), i);
}
static void done(void *info) { CGImageRelease(info); }

// What the controls of the desktop show, which know plain colours only.
static void average(CGImageRef i, CGFloat v[4]) {
  uint8_t p[4] = {0};
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB();
  CGContextRef c = CGBitmapContextCreate(p, 1, 1, 8, 4, s, kCGImageAlphaPremultipliedLast);
  CGColorSpaceRelease(s);
  if (!c) return;
  CGContextDrawImage(c, CGRectMake(0, 0, 1, 1), i);
  CGContextRelease(c);
  for (int k = 0; k < 3; k++) v[k] = p[3] ? fmin(1, (CGFloat)p[k] / p[3]) : 0;
  v[3] = p[3] / 255.;
}

@implementation MXEPatternColor
- (id)initWithImage:(NSImage *)image {
  if (!(self = [super init])) return nil;
  const NSSize size = [image size];
  CGImageRef i = [image CGImageForProposedRect:NULL context:nil hints:nil];
  if (!i || size.width <= 0 || size.height <= 0) { [self release]; return nil; }
  const CGFloat w = CGImageGetWidth(i), h = CGImageGetHeight(i);
  const CGPatternCallbacks calls = {0, paint, done};
  CGPatternRef p = CGPatternCreate(CGImageRetain(i), CGRectMake(0, 0, w, h), CGAffineTransformMakeScale(size.width / w, size.height / h), w, h, kCGPatternTilingConstantSpacing, true, &calls);
  CGColorSpaceRef s = CGColorSpaceCreatePattern(NULL);
  const CGFloat full = 1;
  _pattern = CGColorCreateWithPattern(s, p, &full);
  CGColorSpaceRelease(s); CGPatternRelease(p);
  _image = [image retain];
  average(i, _v);
  return self;
}
- (void)dealloc { CGColorRelease(_pattern); [_image release]; [super dealloc]; }
- (CGColorRef)CGColor { return _pattern; }
- (NSImage *)patternImage { return _image; }
- (NSInteger)type { return 1; }
- (NSColorSpaceName)colorSpaceName { return NSPatternColorSpace; }
- (NSColor *)colorUsingColorSpaceName:(NSColorSpaceName)n { return [n isEqual:NSPatternColorSpace] ? self : nil; }
- (NSUInteger)hash { return [_image hash]; }
- (BOOL)isEqual:(id)o { return self == o || ([o isKindOfClass:[MXEPatternColor class]] && [_image isEqual:((MXEPatternColor *)o)->_image]); }
- (NSString *)description { return [NSString stringWithFormat:@"NSPatternColorSpace %@", _image]; }
@end

@implementation NSColor (MXEPattern)
+ (NSColor *)colorWithPatternImage:(NSImage *)i { NSColor *c = [[[MXEPatternColor alloc] initWithImage:i] autorelease]; return c ? c : [NSColor clearColor]; }
- (NSImage *)patternImage { return nil; }
@end
