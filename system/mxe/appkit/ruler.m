// The ruler is a sibling of the clip view. An editor can draw its own
// line numbers by overriding drawHashMarksAndLabelsInRect:.
#import "view.h"

@implementation NSRulerView {
  __weak NSScrollView *_scrollView;
  __weak NSView *_clientView;
}
@synthesize scrollView = _scrollView, clientView = _clientView;
- (instancetype)initWithScrollView:(NSScrollView *)scroll orientation:(NSRulerOrientation)orientation {
  if ((self = [super initWithFrame:NSZeroRect])) {
    _scrollView = scroll;
    _orientation = orientation;
    _ruleThickness = 16;
  }
  return self;
}
- (BOOL)isFlipped { return _scrollView.contentView.isFlipped; }
- (void)setRuleThickness:(CGFloat)value {
  if (!isfinite(value) || value < 0 || value == _ruleThickness) return;
  _ruleThickness = value;
  [_scrollView tile];
}
- (void)setOriginOffset:(CGFloat)value {
  if (!isfinite(value)) return;
  _originOffset = value;
  [self setNeedsDisplay:YES];
}
- (void)drawRect:(NSRect)dirty {
  [[NSColor controlBackgroundColor] setFill];
  NSRectFill(dirty);
  [self drawHashMarksAndLabelsInRect:dirty];
}
- (void)drawHashMarksAndLabelsInRect:(NSRect)dirty {
  BOOL vertical = _orientation == NSVerticalRuler;
  NSPoint start = _scrollView.contentView.bounds.origin;
  CGFloat offset = (vertical ? start.y : start.x) - _originOffset;
  CGFloat lo = vertical ? NSMinY(dirty) : NSMinX(dirty);
  CGFloat hi = vertical ? NSMaxY(dirty) : NSMaxX(dirty);
  [[NSColor secondaryLabelColor] setFill];
  for (CGFloat p = lo + fmod(10 - fmod(lo + offset, 10), 10); p < hi; p += 10) {
    CGFloat phase = fabs(fmod(p + offset, 50));
    CGFloat length = phase < 0.1 || phase > 49.9 ? 8 : 4;
    NSRect tick = vertical ? NSMakeRect(NSMaxX(self.bounds) - length, p, length, 1)
                           : NSMakeRect(p, self.isFlipped ? NSMaxY(self.bounds) - length : 0, 1, length);
    NSRectFill(tick);
  }
}
@end
