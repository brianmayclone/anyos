// Scroll views.
#import "view.h"

// A bar that a program places itself: a scroll view of the desktop, as wide as the bar, over what the program draws.
@implementation NSScroller { CGFloat _part; NSInteger _style; NSScrollerPart _hit; uint32_t _scroll, _filler; BOOL _late; }
+ (NSInteger)preferredScrollerStyle { return NSScrollerStyleOverlay; } + (CGFloat)scrollerWidth { return 12; } + (CGFloat)scrollerWidthForControlSize:(NSControlSize)s scrollerStyle:(NSScrollerStyle)t { return 12; } + (BOOL)isCompatibleWithOverlayScrollers { return YES; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) _part = 1; return self; }
- (CGFloat)knobProportion { return _part; } - (void)setKnobProportion:(CGFloat)p { p = fmax(0, fmin(1, p)); if (p == _part) return; _part = p; [self _late]; } - (NSInteger)scrollerStyle { return _style; } - (void)setScrollerStyle:(NSInteger)s { _style = s; } - (NSInteger)knobStyle { return 0; } - (void)setKnobStyle:(NSInteger)s { }
- (NSScrollerPart)hitPart { return _hit; } - (NSUInteger)usableParts { return _part < 1 ? 2 : 0; } - (NSScrollerPart)testPart:(NSPoint)p { return NSPointInRect([self convertPoint:p fromView:nil], _bounds) ? NSScrollerKnob : NSScrollerNoPart; }
- (void)drawRect:(NSRect)r { [self drawKnobSlotInRect:_bounds highlight:NO]; } - (void)drawKnobSlotInRect:(NSRect)r highlight:(BOOL)y { } - (void)drawKnob { }
- (NSRect)rectForPart:(NSScrollerPart)p { if (p == NSScrollerKnobSlot) return _bounds; if (p != NSScrollerKnob) return NSZeroRect; NSRect r = _bounds; double v = fmax(0, fmin(1, [self doubleValue])); if (r.size.width > r.size.height) { r.origin.x += v * (1 - _part) * r.size.width; r.size.width *= _part; } else { r.origin.y += v * (1 - _part) * r.size.height; r.size.height *= _part; } return r; }
- (void)_late { if (_late) return; _late = YES; [self setNeedsLayout:YES]; } - (void)_show { [self _late]; } - (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; [self _late]; }
// The view inside is as much longer than the bar as the document is longer than what shows of it.
- (int)_length { return (int)lround(fmin(1 << 20, fmax(_frame.size.width, _frame.size.height) / fmax(_part, 1e-4))); }
- (void)layout { [super layout]; if (!_late || !_scroll) return; _late = NO; int w = (int)lround(_frame.size.width), h = (int)lround(_frame.size.height), all = [self _length]; BOOL flat = w > h; display_words(MESSAGE_PLACE, _scroll, 4, 0, 0, w, h); display_words(MESSAGE_PLACE, _filler, 4, 0, 0, flat ? all : 1, flat ? 1 : all); display_words(MESSAGE_SET, _scroll, 2, flat ? SET_SCROLL_X : SET_SCROLL_Y, (int)lround(fmax(0, fmin(1, [self doubleValue])) * (all - (flat ? w : h)))); }
- (void)_realize { BOOL had = _number != 0; [super _realize]; if (had || !_number) return; int w = (int)lround(_frame.size.width), h = (int)lround(_frame.size.height); _scroll = next_number(); _filler = next_number(); [parts() setObject:self forKey:[NSNumber numberWithUnsignedInt:_scroll]]; display_add(_scroll, _number, KIND_SCROLL, 0, 0, w, h, ""); display_add(_filler, _scroll, KIND_VIEW, 0, 0, 1, 1, ""); [self _late]; }
- (void)_gone { if (_scroll) CFDictionaryRemoveValue((CFMutableDictionaryRef)parts(), (CFTypeRef)[NSNumber numberWithUnsignedInt:_scroll]); _scroll = _filler = 0; }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->window != _scroll || e->v[0] != ACTION_CHANGE) return; BOOL flat = _frame.size.width > _frame.size.height; int most = [self _length] - (int)lround(flat ? _frame.size.width : _frame.size.height); if (most <= 0) return; id v = [NSNumber numberWithDouble:fmin(1, (double)e->v[flat ? 3 : 4] / most)]; [_value release]; _value = [v retain]; _hit = NSScrollerKnob; [self sendAction:_action to:_target]; }
@end
@implementation NSClipView { NSView *_document; BOOL _told, _behind; }
// A document that does not scroll by itself lies in a scroll view of the desktop, which has its bars and moves it.
- (int)_kind { return !_document || [_document _scrollsItself] ? KIND_VIEW : KIND_SCROLL; }
- (BOOL)_slides:(NSRect *)all { if (!_number || [self _kind] != KIND_SCROLL) return NO; NSRect d = [_document frame]; if (![self isFlipped]) d.size.height = fmax(d.size.height, _bounds.size.height); *all = d; return YES; }
- (void)_describe { _behind = YES; [self setNeedsLayout:YES]; }
- (void)layout { [super layout]; NSRect d; if (!_behind || ![self _slides:&d]) return; _behind = NO; control_set(self, SET_SCROLL_X, (int)lround(fmax(0, _bounds.origin.x - d.origin.x))); control_set(self, SET_SCROLL_Y, (int)lround(fmax(0, [self isFlipped] ? _bounds.origin.y - d.origin.y : NSMaxY(d) - NSMaxY(_bounds)))); }
// The origin of a table in a file leaves room for its header, which the grid of the desktop has inside.
- (void)setBoundsOrigin:(NSPoint)p { if ([_document _scrollsItself]) p = NSZeroPoint; if (NSEqualPoints(p, _bounds.origin)) return; [super setBoundsOrigin:p]; if (!_told) { _behind = YES; [self setNeedsLayout:YES]; } [_document _scrolled];
  if ([self.superview isKindOfClass:[NSScrollView class]]) {
    NSScrollView *scroll = (NSScrollView *)self.superview;
    if (scroll.rulersVisible) {
      [scroll.verticalRulerView setNeedsDisplay:YES];
      [scroll.horizontalRulerView setNeedsDisplay:YES];
    }
  }
}
- (void)_used:(const Event *)e text:(NSString *)t { NSRect d; if (e->v[0] != ACTION_CHANGE || ![self _slides:&d]) return; _told = YES; [self setBoundsOrigin:NSMakePoint(d.origin.x + e->v[3], [self isFlipped] ? d.origin.y + e->v[4] : NSMaxY(d) - e->v[4] - _bounds.size.height)]; _told = NO; }
// A table or text scrolls by itself, so it is as large as the part that is visible.
- (void)_fit { if ([_document _scrollsItself]) [_document setFrame:NSMakeRect(0, 0, _frame.size.width, _frame.size.height)]; } - (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; [self _fit]; [_document _scrolled]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _document = [c decodeObjectForKey:@"NSDocView"]; if ([c containsValueForKey:@"NSBounds"]) [self setBoundsOrigin:[c decodeRectForKey:@"NSBounds"].origin]; } return self; }
// The clip follows the direction of its document.
- (BOOL)isFlipped { return [_document isFlipped]; } - (NSView *)documentView { return _document; } - (void)setDocumentView:(NSView *)v { if (v == _document) return; [_document removeFromSuperview]; int k = [self _kind]; _document = v; if (_number && k != [self _kind]) [self _remake]; if (v) [self addSubview:v]; [self _fit]; } - (void)willRemoveSubview:(NSView *)v { if (v == _document) _document = nil; } - (NSRect)documentVisibleRect { return _document ? [_document convertRect:_bounds fromView:self] : NSZeroRect; }
- (void)scrollToPoint:(NSPoint)p { NSRect d = [_document frame]; p.x = fmax(d.origin.x, fmin(p.x, NSMaxX(d) - _bounds.size.width)); p.y = fmax(d.origin.y, fmin(p.y, NSMaxY(d) - _bounds.size.height)); [self setBoundsOrigin:p]; }
- (void)scrollWheel:(NSEvent *)e { CGFloat d = [e scrollingDeltaY] * 20; [self scrollToPoint:NSMakePoint(_bounds.origin.x, _bounds.origin.y + ([self isFlipped] ? -d : d))]; }
@end
@implementation NSScrollView { NSClipView *_clip; BOOL _vertical, _horizontal, _hides, _draws; NSUInteger _border;
  NSRulerView *_rows, *_columns;
  BOOL _tiledRulers;
}
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _draws = YES; NSClipView *c = [[[NSClipView alloc] initWithFrame:NSMakeRect(0, 0, r.size.width, r.size.height)] autorelease]; [self setContentView:c]; } return self; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { uint32_t f = (uint32_t)[c decodeIntForKey:@"NSsFlags"]; _border = f & 3; _vertical = f >> 4 & 1; _horizontal = f >> 5 & 1; _hides = f >> 9 & 1; NSClipView *v = [c decodeObjectForKey:@"NSContentView"]; if (v && v != _clip) { [_clip removeFromSuperview]; _clip = v; }
  // Bars and the header of a table have their own views in a file. The controls of the desktop bring theirs.
  for (NSView *s in [self subviews]) if (s != _clip) [s removeFromSuperview]; CGFloat b = _border ? 1 : 0; [_clip setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [_clip setFrame:NSMakeRect(b, b, fmax(0, _frame.size.width - 2 * b), fmax(0, _frame.size.height - 2 * b))]; [_clip _fit]; } return self; }
// The bars belong to the desktop. For a program they only tell how much is visible.
- (NSScroller *)_bar:(BOOL)down { static char keys[2]; NSScroller *s = objc_getAssociatedObject(self, &keys[down]); if (!s) { s = [[[NSScroller alloc] initWithFrame:NSZeroRect] autorelease]; objc_setAssociatedObject(self, &keys[down], s, OBJC_ASSOCIATION_RETAIN_NONATOMIC); } NSSize all = [[_clip documentView] frame].size, seen = [_clip bounds].size; CGFloat a = down ? all.height : all.width, b = down ? seen.height : seen.width; [s setKnobProportion:a > 0 ? fmin(1, b / a) : 1]; return s; }
- (NSScroller *)verticalScroller { return _vertical ? [self _bar:YES] : nil; } - (NSScroller *)horizontalScroller { return _horizontal ? [self _bar:NO] : nil; } - (void)setVerticalScroller:(NSScroller *)s { } - (void)setHorizontalScroller:(NSScroller *)s { } - (void)flashScrollers { } - (NSInteger)scrollerStyle { return 1; } - (void)setScrollerStyle:(NSInteger)s { } - (NSColor *)backgroundColor { return [NSColor controlBackgroundColor]; } - (void)setBackgroundColor:(NSColor *)c { }
- (NSClipView *)contentView { return _clip; } - (void)setContentView:(NSClipView *)c { if (c == _clip) return; [_clip removeFromSuperview]; _clip = c; if (c) { [c setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:c]; if (_rulersVisible) [self tile]; } } - (NSView *)documentView { return [_clip documentView]; } - (void)setDocumentView:(NSView *)v { [_clip setDocumentView:v]; } - (NSSize)contentSize { return [_clip frame].size; } - (NSRect)documentVisibleRect { return [_clip documentVisibleRect]; } - (void)reflectScrolledClipView:(NSClipView *)c { }
- (void)dealloc {
  [_rows release];
  [_columns release];
  [super dealloc];
}
- (void)_replaceRuler:(NSRulerView **)slot with:(NSRulerView *)r orientation:(NSRulerOrientation)axis {
  if (*slot == r || (r && r.orientation != axis)) return;
  [r retain];
  NSScrollView *previous = r.scrollView;
  if (previous != self) {
    if (previous.verticalRulerView == r) previous.verticalRulerView = nil;
    if (previous.horizontalRulerView == r) previous.horizontalRulerView = nil;
  }
  [*slot removeFromSuperview];
  (*slot).scrollView = nil;
  [*slot release];
  *slot = r;
  r.scrollView = self;
  [self tile];
}
- (NSRulerView *)verticalRulerView { return _rows; }
- (NSRulerView *)horizontalRulerView { return _columns; }
- (void)setVerticalRulerView:(NSRulerView *)r { [self _replaceRuler:&_rows with:r orientation:NSVerticalRuler]; }
- (void)setHorizontalRulerView:(NSRulerView *)r { [self _replaceRuler:&_columns with:r orientation:NSHorizontalRuler]; }
- (void)setHasVerticalRuler:(BOOL)value {
  _hasVerticalRuler = value;
  if (value && !_rows) self.verticalRulerView = [[[NSRulerView alloc] initWithScrollView:self orientation:NSVerticalRuler] autorelease];
  else [self tile];
}
- (void)setHasHorizontalRuler:(BOOL)value {
  _hasHorizontalRuler = value;
  if (value && !_columns) self.horizontalRulerView = [[[NSRulerView alloc] initWithScrollView:self orientation:NSHorizontalRuler] autorelease];
  else [self tile];
}
- (void)setRulersVisible:(BOOL)value { _rulersVisible = value; [self tile]; }
- (void)resizeSubviewsWithOldSize:(NSSize)old {
  [super resizeSubviewsWithOldSize:old];
  if (_rulersVisible) [self tile];
}
- (void)tile {
  BOOL rows = _rulersVisible && _hasVerticalRuler && _rows;
  BOOL columns = _rulersVisible && _hasHorizontalRuler && _columns;
  if (rows || columns || _tiledRulers) {
    _tiledRulers = rows || columns;
    CGFloat inset = _border ? 1 : 0;
    NSRect area = self.bounds;
    area.origin.x += inset;
    area.origin.y += inset;
    area.size.width = fmax(0, area.size.width - 2 * inset);
    area.size.height = fmax(0, area.size.height - 2 * inset);
    CGFloat w = rows ? fmin(area.size.width, _rows.ruleThickness) : 0;
    CGFloat h = columns ? fmin(area.size.height, _columns.ruleThickness) : 0;
    NSRect page = NSMakeRect(area.origin.x + w, area.origin.y + (self.isFlipped ? h : 0),
                             area.size.width - w, area.size.height - h);
    _clip.frame = page;
    if (rows) {
      if (_rows.superview != self) [self addSubview:_rows];
      _rows.frame = NSMakeRect(area.origin.x, page.origin.y, w, page.size.height);
    } else [_rows removeFromSuperview];
    if (columns) {
      if (_columns.superview != self) [self addSubview:_columns];
      _columns.frame = NSMakeRect(page.origin.x, self.isFlipped ? area.origin.y : NSMaxY(page), page.size.width, h);
    } else [_columns removeFromSuperview];
  }
  [_clip _fit];
}
@synthesize hasVerticalScroller = _vertical, hasHorizontalScroller = _horizontal, autohidesScrollers = _hides, drawsBackground = _draws, borderType = _border;
@end
