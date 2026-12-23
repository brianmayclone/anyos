// Scroll views.
#import "view.h"

@implementation NSScroller { CGFloat _part; NSInteger _style; }
- (CGFloat)knobProportion { return _part; } - (void)setKnobProportion:(CGFloat)p { _part = p; } - (NSInteger)scrollerStyle { return _style; } - (void)setScrollerStyle:(NSInteger)s { _style = s; } + (NSInteger)preferredScrollerStyle { return 1; } + (CGFloat)scrollerWidthForControlSize:(NSInteger)s scrollerStyle:(NSInteger)t { return 12; }
@end
@implementation NSClipView { NSView *_document; }
// A table or text scrolls by itself, so it is as large as the part that is visible.
- (void)_fit { if ([_document _scrollsItself]) [_document setFrame:NSMakeRect(0, 0, _frame.size.width, _frame.size.height)]; } - (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; [self _fit]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _document = [c decodeObjectForKey:@"NSDocView"]; if ([c containsValueForKey:@"NSBounds"]) [self setBoundsOrigin:[c decodeRectForKey:@"NSBounds"].origin]; } return self; }
// The clip follows the direction of its document.
- (BOOL)isFlipped { return [_document isFlipped]; } - (NSView *)documentView { return _document; } - (void)setDocumentView:(NSView *)v { if (v == _document) return; [_document removeFromSuperview]; _document = v; if (v) [self addSubview:v]; [self _fit]; } - (void)willRemoveSubview:(NSView *)v { if (v == _document) _document = nil; } - (NSRect)documentVisibleRect { return _document ? [_document convertRect:_bounds fromView:self] : NSZeroRect; }
- (void)scrollToPoint:(NSPoint)p { NSRect d = [_document frame]; p.x = fmax(d.origin.x, fmin(p.x, NSMaxX(d) - _bounds.size.width)); p.y = fmax(d.origin.y, fmin(p.y, NSMaxY(d) - _bounds.size.height)); [self setBoundsOrigin:p]; }
- (void)scrollWheel:(NSEvent *)e { CGFloat d = [e scrollingDeltaY] * 20; [self scrollToPoint:NSMakePoint(_bounds.origin.x, _bounds.origin.y + ([self isFlipped] ? -d : d))]; }
@end
@implementation NSScrollView { NSClipView *_clip; BOOL _vertical, _horizontal, _hides, _draws; NSUInteger _border; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _draws = YES; NSClipView *c = [[[NSClipView alloc] initWithFrame:NSMakeRect(0, 0, r.size.width, r.size.height)] autorelease]; [self setContentView:c]; } return self; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { uint32_t f = (uint32_t)[c decodeIntForKey:@"NSsFlags"]; _border = f & 3; _vertical = f >> 4 & 1; _horizontal = f >> 5 & 1; _hides = f >> 9 & 1; NSClipView *v = [c decodeObjectForKey:@"NSContentView"]; if (v && v != _clip) { [_clip removeFromSuperview]; _clip = v; }
  // Bars and the header of a table have their own views in a file. The controls of the desktop bring theirs.
  for (NSView *s in [self subviews]) if (s != _clip) [s removeFromSuperview]; CGFloat b = _border ? 1 : 0; [_clip setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [_clip setFrame:NSMakeRect(b, b, fmax(0, _frame.size.width - 2 * b), fmax(0, _frame.size.height - 2 * b))]; [_clip _fit]; } return self; }
// The bars belong to the desktop. For a program they only tell how much is visible.
- (NSScroller *)_bar:(BOOL)down { static char keys[2]; NSScroller *s = objc_getAssociatedObject(self, &keys[down]); if (!s) { s = [[[NSScroller alloc] initWithFrame:NSZeroRect] autorelease]; objc_setAssociatedObject(self, &keys[down], s, OBJC_ASSOCIATION_RETAIN_NONATOMIC); } NSSize all = [[_clip documentView] frame].size, seen = [_clip bounds].size; CGFloat a = down ? all.height : all.width, b = down ? seen.height : seen.width; [s setKnobProportion:a > 0 ? fmin(1, b / a) : 1]; return s; }
- (NSScroller *)verticalScroller { return _vertical ? [self _bar:YES] : nil; } - (NSScroller *)horizontalScroller { return _horizontal ? [self _bar:NO] : nil; } - (void)setVerticalScroller:(NSScroller *)s { } - (void)setHorizontalScroller:(NSScroller *)s { } - (void)tile { [_clip _fit]; } - (void)flashScrollers { } - (NSInteger)scrollerStyle { return 1; } - (void)setScrollerStyle:(NSInteger)s { } - (NSColor *)backgroundColor { return [NSColor controlBackgroundColor]; } - (void)setBackgroundColor:(NSColor *)c { }
- (NSClipView *)contentView { return _clip; } - (void)setContentView:(NSClipView *)c { if (c == _clip) return; [_clip removeFromSuperview]; _clip = c; if (c) { [c setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:c]; } } - (NSView *)documentView { return [_clip documentView]; } - (void)setDocumentView:(NSView *)v { [_clip setDocumentView:v]; } - (NSSize)contentSize { return [_clip frame].size; } - (NSRect)documentVisibleRect { return [_clip documentVisibleRect]; } - (void)reflectScrolledClipView:(NSClipView *)c { }
@synthesize hasVerticalScroller = _vertical, hasHorizontalScroller = _horizontal, autohidesScrollers = _hides, drawsBackground = _draws, borderType = _border;
@end
