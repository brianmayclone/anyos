// Views that ask to become visible, and what scroll views only remember.
#import "view.h"

// The nearest distance that brings a part into sight.
static CGFloat needed(CGFloat from, CGFloat length, CGFloat at, CGFloat room) {
  if (from < at) return length > room && from + length >= at + room ? 0 : from - at;
  CGFloat over = from + length - (at + room);
  return over <= 0 ? 0 : fmin(over, from - at);
}

@implementation NSView (NSScrolling)
- (BOOL)scrollRectToVisible:(NSRect)r {
  NSScrollView *s = [self enclosingScrollView];
  NSClipView *c = [s contentView];
  NSView *d = [c documentView];
  if (!d || ![self isDescendantOf:d]) return NO;
  r = [self convertRect:r toView:c];
  NSRect b = [c bounds];
  CGFloat x = needed(r.origin.x, r.size.width, b.origin.x, b.size.width), y = needed(r.origin.y, r.size.height, b.origin.y, b.size.height);
  BOOL moved = x != 0 || y != 0;
  if (moved) {
    [c scrollToPoint:NSMakePoint(b.origin.x + x, b.origin.y + y)];
    [s reflectScrolledClipView:c];
  }
  // A scroll view may lie in another one.
  return [s scrollRectToVisible:[c convertRect:NSIntersectionRect(r, [c bounds]) toView:s]] || moved;
}
- (void)scrollPoint:(NSPoint)p {
  NSScrollView *s = [self enclosingScrollView];
  NSClipView *c = [s contentView];
  if (![c documentView] || ![self isDescendantOf:[c documentView]]) return;
  NSRect b = [c bounds];
  b.origin = [self convertPoint:p toView:c];
  [c scrollToPoint:b.origin];
  [s reflectScrolledClipView:c];
}
@end

#define NUMBERED(type, get, set, to, from, normal) \
  - (type)get { NSNumber *n = objc_getAssociatedObject(self, @selector(get)); return n ? (type)[n from] : normal; } \
  - (void)set:(type)v { objc_setAssociatedObject(self, @selector(get), [NSNumber to:v], OBJC_ASSOCIATION_RETAIN); }
@implementation NSClipView (NSScrolling)
// The scroll view paints what lies behind the document.
- (BOOL)drawsBackground { return [[self enclosingScrollView] drawsBackground]; }
- (void)setDrawsBackground:(BOOL)y { [[self enclosingScrollView] setDrawsBackground:y]; }
- (NSRect)constrainBoundsRect:(NSRect)r {
  NSRect d = [[self documentView] frame];
  r.origin.x = fmax(d.origin.x, fmin(r.origin.x, NSMaxX(d) - r.size.width));
  r.origin.y = fmax(d.origin.y, fmin(r.origin.y, NSMaxY(d) - r.size.height));
  return r;
}
@end
@implementation NSScrollView (NSScrollerLook)
// Fixed-size document canvases retain their drawing coordinates while their
// desktop frame changes size. A native grid or text area scrolls internally.
NUMBERED(BOOL, allowsMagnification, setAllowsMagnification, numberWithBool, boolValue, NO)
- (CGFloat)magnification {
  NSView *page = [self documentView];
  CGFloat width = NSWidth([page bounds]);
  return width > 0 ? NSWidth([page frame]) / width : 1;
}
- (CGFloat)minMagnification {
  NSNumber *n = objc_getAssociatedObject(self, @selector(minMagnification));
  return n ? [n doubleValue] : .25;
}
- (CGFloat)maxMagnification {
  NSNumber *n = objc_getAssociatedObject(self, @selector(maxMagnification));
  return n ? [n doubleValue] : 4;
}
- (void)setMinMagnification:(CGFloat)value {
  if (!isfinite(value) || value <= 0 || value > [self maxMagnification]) return;
  objc_setAssociatedObject(self, @selector(minMagnification), @(value), OBJC_ASSOCIATION_RETAIN);
  if ([self magnification] < value) [self setMagnification:value];
}
- (void)setMaxMagnification:(CGFloat)value {
  if (!isfinite(value) || value < [self minMagnification]) return;
  objc_setAssociatedObject(self, @selector(maxMagnification), @(value), OBJC_ASSOCIATION_RETAIN);
  if ([self magnification] > value) [self setMagnification:value];
}
- (void)setMagnification:(CGFloat)value {
  NSRect seen = [self documentVisibleRect];
  [self setMagnification:value centeredAtPoint:NSMakePoint(NSMidX(seen), NSMidY(seen))];
}
- (void)setMagnification:(CGFloat)value centeredAtPoint:(NSPoint)point {
  NSView *page = [self documentView];
  if (!page || !isfinite(value) || [page _scrollsItself]) return;
  CGFloat scale = fmax([self minMagnification], fmin(value, [self maxMagnification]));
  NSRect bounds = [page bounds];
  if (NSIsEmptyRect(bounds)) return;
  [page setFrameSize:NSMakeSize(NSWidth(bounds) * scale, NSHeight(bounds) * scale)];
  [page setBounds:bounds];
  NSClipView *clip = [self contentView];
  NSPoint center = [page convertPoint:point toView:clip];
  [clip scrollToPoint:NSMakePoint(center.x - NSWidth([clip bounds]) / 2, center.y - NSHeight([clip bounds]) / 2)];
  [self reflectScrolledClipView:clip];
}
- (void)magnifyToFitRect:(NSRect)rect {
  if (NSIsEmptyRect(rect)) return;
  NSSize size = [self contentSize];
  [self setMagnification:fmin(size.width / NSWidth(rect), size.height / NSHeight(rect))
         centeredAtPoint:NSMakePoint(NSMidX(rect), NSMidY(rect))];
}

- (void)reflectScrolledClipView:(NSClipView *)c {
  if (c != [self contentView]) return;
  [self verticalScroller];
  [self horizontalScroller];
}
NUMBERED(NSInteger, scrollerKnobStyle, setScrollerKnobStyle, numberWithInteger, integerValue, 0)
@end

// Only legacy scrollers reserve space inside the border.
static CGFloat border(NSUInteger b) { return b == 0 ? 0 : b == 3 ? 2 : 1; }
static NSSize wider(NSSize s, CGFloat by) { return NSMakeSize(fmax(0, s.width + 2 * by), fmax(0, s.height + 2 * by)); }
static NSSize scrollSize(NSSize s, Class h, Class v, NSUInteger b, NSControlSize c, NSScrollerStyle style, CGFloat sign) {
  if (style == NSScrollerStyleLegacy) {
    if (v) s.width += sign * [v scrollerWidthForControlSize:c scrollerStyle:style];
    if (h) s.height += sign * [h scrollerWidthForControlSize:c scrollerStyle:style];
  }
  return wider(s, sign * border(b));
}
@implementation NSScrollView (NSScrollSizes)
+ (NSSize)contentSizeForFrameSize:(NSSize)s hasHorizontalScroller:(BOOL)h hasVerticalScroller:(BOOL)v borderType:(NSUInteger)b { return wider(s, -border(b)); }
+ (NSSize)frameSizeForContentSize:(NSSize)s hasHorizontalScroller:(BOOL)h hasVerticalScroller:(BOOL)v borderType:(NSUInteger)b { return wider(s, border(b)); }
+ (NSSize)contentSizeForFrameSize:(NSSize)s horizontalScrollerClass:(Class)h verticalScrollerClass:(Class)v borderType:(NSUInteger)b controlSize:(NSControlSize)c scrollerStyle:(NSScrollerStyle)t {
  return scrollSize(s, h, v, b, c, t, -1);
}
+ (NSSize)frameSizeForContentSize:(NSSize)s horizontalScrollerClass:(Class)h verticalScrollerClass:(Class)v borderType:(NSUInteger)b controlSize:(NSControlSize)c scrollerStyle:(NSScrollerStyle)t {
  return scrollSize(s, h, v, b, c, t, 1);
}
@end
@implementation NSScroller (NSScrollerWidth)
+ (CGFloat)scrollerWidthForControlSize:(NSControlSize)s { return [NSScroller scrollerWidth]; }
@end
@implementation NSClipView (NSCopies)
- (BOOL)copiesOnScroll { return YES; }
- (void)setCopiesOnScroll:(BOOL)y { }
@end
