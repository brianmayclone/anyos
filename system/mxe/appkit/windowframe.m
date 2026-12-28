// The frame of a window belongs to the desktop. Programs that draw into it ask
// for its parts, and get those of a frame that is not there.
#import "view.h"

// It also is the view around the content, for those that go up from there.
@interface NSThemeFrame : NSView { __weak NSWindow *_of; }
@end
@implementation NSThemeFrame
- (id)initForWindow:(NSWindow *)w { if ((self = [super initWithFrame:NSZeroRect])) _of = w; return self; }
- (NSWindow *)window { return _of; }
- (NSView *)superview { return nil; }
- (NSArray *)subviews { NSView *c = [_of contentView]; return c ? [NSArray arrayWithObject:c] : [NSArray array]; }
- (NSRect)frame { const NSSize s = [_of frame].size; return NSMakeRect(0, 0, s.width, s.height); }
- (NSRect)bounds { return [self frame]; }
- (BOOL)isOpaque { return [_of isOpaque]; }
- (NSPoint)_closeButtonOrigin { return NSMakePoint(7, NSHeight([self bounds]) - 22); }
- (CGFloat)_titlebarHeight { return 28; }
@end

NSView *frame_of_content(NSView *v) {
  static char key;
  NSWindow *w = v->_window;
  if (!w || w->_content != v) return nil;
  NSThemeFrame *f = objc_getAssociatedObject(w, &key);
  if (!f) {
    f = [[[NSThemeFrame alloc] initForWindow:w] autorelease];
    objc_setAssociatedObject(w, &key, f, OBJC_ASSOCIATION_RETAIN);
  }
  return f;
}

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
