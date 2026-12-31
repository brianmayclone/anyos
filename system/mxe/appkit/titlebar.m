// The desktop draws the title of a window with its buttons. Programs ask for the
// buttons nevertheless, and some put views of their own beside them. The buttons
// here do what the real ones do and show nothing. The bar they lie in becomes a
// row above the content as soon as a program puts something else into it.
#import "view.h"

@interface MXETitleButton : NSButton
@end
@implementation MXETitleButton
- (void)_realize { }
- (NSView *)hitTest:(NSPoint)p { return nil; }
@end

@interface MXETitleBar : NSView { @public __weak NSWindow *_of; NSView *_leaving; }
@end
@implementation MXETitleBar
static BOOL foreign(NSView *v) { return ![v isKindOfClass:[MXETitleButton class]]; }
- (BOOL)_used {
  for (NSView *v in _subviews) if (v != _leaving && foreign(v)) return YES;
  return NO;
}
- (void)didAddSubview:(NSView *)v { if (foreign(v)) [_of _bars]; }
- (void)willRemoveSubview:(NSView *)v {
  if (!foreign(v)) return;
  _leaving = v;
  [_of _bars];
  _leaving = nil;
}
@end

static char bar_key, buttons_key;

static NSButton *button(NSWindowButton b, NSWindowStyleMask m, NSWindow *w) {
  static const NSWindowStyleMask needs[] = {NSWindowStyleMaskClosable, NSWindowStyleMaskMiniaturizable, NSWindowStyleMaskResizable};
  static const char *const does[] = {"performClose:", "performMiniaturize:", "performZoom:"};
  if (b > NSWindowZoomButton || !(m & NSWindowStyleMaskTitled)) return nil;
  NSButton *x = [[[MXETitleButton alloc] initWithFrame:NSMakeRect(7 + 20 * (CGFloat)b, 6, 14, 16)] autorelease];
  [x setTitle:@""];
  [x setTarget:w];
  [x setAction:sel_registerName(does[b])];
  [x setEnabled:(m & needs[b]) != 0];
  return x;
}

NSView *used_title_bar(NSWindow *w) {
  MXETitleBar *b = objc_getAssociatedObject(w, &bar_key);
  if ([b _used]) return b;
  [b setHidden:YES];
  return nil;
}

@implementation NSWindow (NSTitleButtons)
+ (NSButton *)standardWindowButton:(NSWindowButton)b forStyleMask:(NSWindowStyleMask)m { return button(b, m, nil); }
- (NSButton *)standardWindowButton:(NSWindowButton)b {
  if (b > NSWindowZoomButton || !([self styleMask] & NSWindowStyleMaskTitled)) return nil;
  // The window keeps the buttons, as a program may move them to another view.
  NSArray *all = objc_getAssociatedObject(self, &buttons_key);
  if (!all) {
    MXETitleBar *bar = [[[MXETitleBar alloc] initWithFrame:NSMakeRect(0, 0, _frame.size.width, 28)] autorelease];
    all = [NSArray arrayWithObjects:button(0, _style, self), button(1, _style, self), button(2, _style, self), nil];
    for (NSButton *x in all) [bar addSubview:x];
    bar->_of = self;
    objc_setAssociatedObject(self, &bar_key, bar, OBJC_ASSOCIATION_RETAIN);
    objc_setAssociatedObject(self, &buttons_key, all, OBJC_ASSOCIATION_RETAIN);
  }
  return [all objectAtIndex:b];
}
@end
