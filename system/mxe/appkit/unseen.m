// The layers of a window that is not on the screen are drawn as well, once
// somebody marked them. Tk marks its hidden main window and goes on only after
// `drawRect:` ran there.
#import "kit.h"
#import "view.h"

static const CGFloat MOST = 4096;

@implementation NSView (MXEUnseen)
- (void)_drawUnseen {
  if ([self isHidden]) return;
  if ([_layer needsDisplay] && ![self _fillsLayer] && [self _draws]) {
    const NSRect all = _bounds;
    const size_t w = (size_t)ceil(fmax(0, fmin(all.size.width, MOST))), h = (size_t)ceil(fmax(0, fmin(all.size.height, MOST)));
    CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB();
    CGContextRef c = w && h ? CGBitmapContextCreate(NULL, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little) : NULL;
    CGColorSpaceRelease(s);
    // Without a size it stays marked until it has one.
    if (c) @autoreleasepool {
      _dirty = NO;
      [_layer _prepare];
      const BOOL down = [self isFlipped];
      if (down) { CGContextTranslateCTM(c, 0, h); CGContextScaleCTM(c, 1, -1); }
      CGContextTranslateCTM(c, -all.origin.x, -all.origin.y);
      [NSGraphicsContext saveGraphicsState];
      [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:down]];
      @try { draw_view(self, all); }
      @finally { [NSGraphicsContext restoreGraphicsState]; CGContextRelease(c); }
    }
  }
  for (NSView *v in [self subviews]) [v _drawUnseen];
}
@end
