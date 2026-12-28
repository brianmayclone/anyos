// The title of a box: its cell and its place.
#import "view.h"
#import <objc/runtime.h>

@implementation NSBox (NSTitle)
// The box draws the title itself. The cell keeps what programs set and ask for.
- (id)titleCell {
  static char key;
  NSTextFieldCell *c = objc_getAssociatedObject(self, &key);
  if (!c) {
    c = [[[NSTextFieldCell alloc] initTextCell:@""] autorelease];
    [c setFont:[NSFont systemFontOfSize:[NSFont smallSystemFontSize]]];
    objc_setAssociatedObject(self, &key, c, OBJC_ASSOCIATION_RETAIN);
  }
  NSString *t = [self title];
  if (![[c stringValue] isEqualToString:t ? t : @""]) [c setStringValue:t ? t : @""];
  return c;
}
- (NSFont *)titleFont { return [[self titleCell] font]; }
- (void)setTitleFont:(NSFont *)f { [[self titleCell] setFont:f]; }
- (void)setTitleWithMnemonic:(NSString *)t { [self setTitle:[t stringByReplacingOccurrencesOfString:@"&" withString:@""]]; }
- (NSRect)titleRect {
  if (![self titlePosition] || ![[self title] length]) return NSZeroRect;
  const NSSize s = [[self titleCell] cellSize];
  const NSRect b = [self bounds];
  return NSMakeRect(8, [self isFlipped] ? 0 : NSMaxY(b) - s.height, fmin(s.width, fmax(0, b.size.width - 16)), s.height);
}
- (NSRect)borderRect {
  NSRect b = [self bounds];
  const CGFloat h = [self titleRect].size.height / 2;
  b.size.height -= h;
  if ([self isFlipped]) b.origin.y += h;
  return b;
}
@end
