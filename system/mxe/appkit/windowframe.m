// The frame of a window belongs to the desktop. Programs that draw into it ask
// for its parts, and get those of a frame that is not there.
#import "view.h"

@interface NSThemeFrame : NSView
@end
@implementation NSThemeFrame
- (NSPoint)_closeButtonOrigin { return NSMakePoint(7, NSHeight([self bounds]) - 22); }
- (CGFloat)_titlebarHeight { return 28; }
@end

@implementation NSWindow (Frame)
+ (Class)frameViewClassForStyleMask:(NSUInteger)m { return [NSThemeFrame class]; }
// The part of the content that no title bar covers.
- (NSRect)contentLayoutRect {
  NSRect r = [self contentRectForFrameRect:[self frame]];
  r.origin = NSZeroPoint;
  return r;
}
- (void)_setNeedsDisplayInRect:(NSRect)r { [[self contentView] setNeedsDisplayInRect:r]; }
- (void)disableSnapshotRestoration {}
- (void)enableSnapshotRestoration {}
// There is one desktop, which has all windows.
- (BOOL)isOnActiveSpace { return YES; }
- (BOOL)hasKeyAppearance { return [self isKeyWindow]; }
- (BOOL)_hasKeyAppearance { return [self isKeyWindow]; }
- (BOOL)_hasActiveAppearance { return [NSApp isActive]; }
- (NSWindowStyleMask)_validateStyleMask:(NSWindowStyleMask)m { return m; }
@end
