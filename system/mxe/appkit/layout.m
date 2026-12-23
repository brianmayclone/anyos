// Layout rules (kept, not solved yet), stacks and scroll views.
#import "view.h"

@implementation NSLayoutConstraint { id _a, _b; NSLayoutAttribute _p, _q; NSLayoutRelation _r; CGFloat _m, _k; NSLayoutPriority _priority; NSString *_name; BOOL _on; }
@synthesize firstItem = _a, secondItem = _b, firstAttribute = _p, secondAttribute = _q, relation = _r, multiplier = _m, constant = _k, priority = _priority, active = _on, identifier = _name;
+ (id)constraintWithItem:(id)a attribute:(NSLayoutAttribute)p relatedBy:(NSLayoutRelation)r toItem:(id)b attribute:(NSLayoutAttribute)q multiplier:(CGFloat)m constant:(CGFloat)k { NSLayoutConstraint *c = [[[self alloc] init] autorelease]; c->_a = a; c->_b = b; c->_p = p; c->_q = q; c->_r = r; c->_m = m; c->_k = k; c->_priority = 1000; return c; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _a = [c decodeObjectForKey:@"NSFirstItem"]; _b = [c decodeObjectForKey:@"NSSecondItem"]; _p = [c decodeIntegerForKey:@"NSFirstAttribute"]; _q = [c decodeIntegerForKey:@"NSSecondAttribute"]; _r = [c decodeIntegerForKey:@"NSRelation"]; _m = [c containsValueForKey:@"NSMultiplier"] ? [c decodeDoubleForKey:@"NSMultiplier"] : 1; _k = [c decodeDoubleForKey:@"NSConstant"]; _priority = [c containsValueForKey:@"NSPriority"] ? [c decodeFloatForKey:@"NSPriority"] : 1000; _name = [[c decodeObjectForKey:@"NSLayoutIdentifier"] copy]; _on = YES; } return self; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeDouble:_k forKey:@"NSConstant"]; } - (void)dealloc { [_name release]; [super dealloc]; }
@end
@implementation NSStackView
- (NSArray *)arrangedSubviews { return [self subviews]; } - (void)setArrangedSubviews:(NSArray *)a { [self setSubviews:a]; } - (void)addArrangedSubview:(NSView *)v { [self addSubview:v]; }
@end
@implementation NSScroller
@end
@implementation NSClipView { NSView *_document; }
// A table scrolls by itself, so it is as large as the part that is visible.
- (void)_fit { if ([_document isKindOfClass:[NSTableView class]]) [_document setFrame:NSMakeRect(0, 0, _frame.size.width, _frame.size.height)]; } - (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; [self _fit]; }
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
- (NSClipView *)contentView { return _clip; } - (void)setContentView:(NSClipView *)c { if (c == _clip) return; [_clip removeFromSuperview]; _clip = c; if (c) { [c setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:c]; } } - (NSView *)documentView { return [_clip documentView]; } - (void)setDocumentView:(NSView *)v { [_clip setDocumentView:v]; } - (NSSize)contentSize { return [_clip frame].size; } - (NSRect)documentVisibleRect { return [_clip documentVisibleRect]; } - (void)reflectScrolledClipView:(NSClipView *)c { }
@synthesize hasVerticalScroller = _vertical, hasHorizontalScroller = _horizontal, autohidesScrollers = _hides, drawsBackground = _draws, borderType = _border;
@end
