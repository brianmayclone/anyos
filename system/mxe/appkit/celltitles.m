// Titles with a look of their own, and the steps in which a button is drawn.
// Programs replace single steps, such as only the title.
#import "view.h"
#import <objc/runtime.h>

@interface NSCell (Drawn)
- (NSDictionary *)_style;
- (void)_write:(NSAttributedString *)s in:(NSRect)r;
- (NSButton *)_button;
@end

// What the text leaves open is as in the rest of the control.
NSAttributedString *with_defaults(NSAttributedString *s, NSDictionary *d) {
  NSMutableAttributedString *m = [[[NSMutableAttributedString alloc] initWithAttributedString:s] autorelease];
  for (NSUInteger i = 0, n = [s length]; i < n;) {
    NSRange r;
    NSDictionary *a = [s attributesAtIndex:i effectiveRange:&r];
    for (NSString *k in d) if (![a objectForKey:k]) [m addAttribute:k value:[d objectForKey:k] range:r];
    i = NSMaxRange(r);
  }
  return m;
}
// The controls of the desktop have one colour for the whole text.
NSColor *colour_of(id s) {
  if (![s isKindOfClass:[NSAttributedString class]] || ![s length]) return nil;
  id c = [s attribute:NSForegroundColorAttributeName atIndex:0 effectiveRange:NULL];
  return [c isKindOfClass:[NSColor class]] ? c : nil;
}

static char title_key;
static NSAttributedString *kept(id me, NSString *title) {
  NSAttributedString *s = objc_getAssociatedObject(me, &title_key);
  return [[s string] isEqual:title ? title : @""] ? s : nil; // a plain title came later
}
static void keep(id me, NSAttributedString *s) { objc_setAssociatedObject(me, &title_key, s, OBJC_ASSOCIATION_COPY); }

@implementation NSButton (NSAttributedTitles)
- (NSAttributedString *)_ownTitle { return kept(self, [self title]); }
- (NSAttributedString *)attributedTitle {
  NSAttributedString *s = [self _ownTitle];
  if (s) return s;
  return [[[NSAttributedString alloc] initWithString:[self title] ? [self title] : @"" attributes:[[self cell] _style]] autorelease];
}
- (void)setAttributedTitle:(NSAttributedString *)s {
  [self setTitle:s ? [s string] : @""];
  keep(self, s);
  NSColor *c = colour_of(s);
  control_set(self, SET_TEXT_COLOR, c ? argb(c) : 0);
}
@end

@implementation NSButtonCell (NSAttributedTitles)
- (NSAttributedString *)attributedTitle {
  NSButton *b = [self _button];
  if (b) return [b attributedTitle];
  NSAttributedString *s = kept(self, [self title]);
  return s ? s : [[[NSAttributedString alloc] initWithString:[self title] ? [self title] : @"" attributes:[self _style]] autorelease];
}
- (void)setAttributedTitle:(NSAttributedString *)s {
  NSButton *b = [self _button];
  if (b) { [b setAttributedTitle:s]; return; }
  [self setTitle:s ? [s string] : @""];
  keep(self, s);
}
- (NSRect)drawTitle:(NSAttributedString *)s withFrame:(NSRect)r inView:(NSView *)v {
  [self _write:with_defaults(s, [self _style]) in:r];
  return r;
}
- (void)drawImage:(NSImage *)i withFrame:(NSRect)r inView:(NSView *)v {
  [i drawInRect:r fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:[self isEnabled] ? 1 : .5 respectFlipped:YES hints:nil];
}
@end

@implementation NSProgressIndicator (NSSizes)
- (void)sizeToFit {
  NSRect f = [self frame];
  if ([self style] == 1) f.size = NSMakeSize(32, 32); else f.size.height = 20;
  [self setFrameSize:f.size];
}
@end
@implementation NSClipView (NSCursors)
static char cursor_key;
- (NSCursor *)documentCursor { return objc_getAssociatedObject(self, &cursor_key); }
- (void)setDocumentCursor:(NSCursor *)c { objc_setAssociatedObject(self, &cursor_key, c, OBJC_ASSOCIATION_RETAIN); }
@end
@implementation NSCursor (NSOldRectangles)
// Only for rectangles that a program watches itself, which macOS no longer does either.
- (BOOL)isSetOnMouseEntered { return NO; }
- (void)setOnMouseEntered:(BOOL)y { }
- (BOOL)isSetOnMouseExited { return NO; }
- (void)setOnMouseExited:(BOOL)y { }
@end
static char direction_key;
static NSInteger direction(id me) { NSNumber *n = objc_getAssociatedObject(me, &direction_key); return n ? [n integerValue] : -1; }
static void set_direction(id me, NSInteger d) { objc_setAssociatedObject(me, &direction_key, [NSNumber numberWithInteger:d], OBJC_ASSOCIATION_RETAIN); }
@implementation NSText (NSDirections)
- (NSInteger)baseWritingDirection { return direction(self); }
- (void)setBaseWritingDirection:(NSInteger)d { set_direction(self, d); }
@end
@implementation NSControl (NSDirections)
- (NSInteger)baseWritingDirection { return direction(self); }
- (void)setBaseWritingDirection:(NSInteger)d { set_direction(self, d); }
@end
