// Draws an icon of GetIconRef. Alignment, colors and labels are those of old systems.
#import <AppKit/AppKit.h>

OSStatus PlotIconRefInContext(CGContextRef c, const CGRect *place, SInt16 align, SInt16 change, const void *label, UInt32 flags, void *icon) {
  if (!c || !place || !icon) return -50;
  [NSGraphicsContext saveGraphicsState];
  [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:NO]];
  [(NSImage *)icon drawInRect:*place fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
  [NSGraphicsContext restoreGraphicsState];
  return 0;
}
