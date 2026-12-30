// Views. A view is a control of libanyui in the window of the desktop. What a
// program draws by itself goes to a canvas behind the subviews.
#import "pulse.h"
#import "keybindings.h"
#import "view.h"

NAMED(NSViewFrameDidChangeNotification, "NSViewFrameDidChangeNotification") NAMED(NSViewBoundsDidChangeNotification, "NSViewBoundsDidChangeNotification")
uint32_t next_number(void) { static uint32_t n; return ++n; }
NSMutableDictionary *parts(void) { static NSMutableDictionary *d; if (!d) d = (id)CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, NULL); return d; }
void control_set(NSView *v, int what, int64_t value) { if (v->_number) display_words(MESSAGE_SET, v->_number, 2, what, (int)value); }
void control_text(NSView *v, int what, NSString *t) { if (what == TEXT_ITEMS || (what == TEXT_TEXT && ![v isKindOfClass:[NSTextField class]])) [v invalidateIntrinsicContentSize]; if (v->_number) display_text(v->_number, what, t ? [t UTF8String] : ""); }

@interface NSOpenGLView : NSView @end
@interface NSObject (Drawable) - (void)clearDrawable; @end
@implementation NSResponder
- (NSResponder *)nextResponder { return _next; }
- (void)setNextResponder:(NSResponder *)r { if (r != self) _next = r; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeConditionalObject:_next forKey:@"NSNextResponder"]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) _next = [c decodeObjectForKey:@"NSNextResponder"]; return self; }
- (BOOL)acceptsFirstResponder { return NO; }
- (BOOL)becomeFirstResponder { return YES; }
- (BOOL)resignFirstResponder { return YES; }
- (BOOL)performKeyEquivalent:(NSEvent *)e { return NO; }
- (BOOL)tryToPerform:(SEL)s with:(id)o { if ([self respondsToSelector:s]) { [self performSelector:s withObject:o]; return YES; } return [_next tryToPerform:s with:o]; }
- (void)noResponderFor:(SEL)s { if (s == @selector(keyDown:)) NSBeep(); }
- (void)insertText:(id)s { } - (void)noop:(id)s { }
- (void)doCommandBySelector:(SEL)s { if (![self tryToPerform:s with:nil]) NSBeep(); }
- (void)interpretKeyEvents:(NSArray *)events {
  for (NSEvent *e in events) {
    NSString *t = [e characters]; if (![t length]) continue; unichar c = [t characterAtIndex:0]; const char *s = key_commands(e);
    if (s) for (NSString *name in [[NSString stringWithUTF8String:s] componentsSeparatedByString:@" "]) [self doCommandBySelector:NSSelectorFromString(name)];
    else if (c < 32 || [e modifierFlags] & NSEventModifierFlagControl || (c >= 0xF700 && c < 0xF900)) [self doCommandBySelector:@selector(noop:)];
    else if ([e modifierFlags] & NSEventModifierFlagCommand) continue; else if ([self respondsToSelector:@selector(insertText:replacementRange:)]) [(id)self insertText:t replacementRange:NSMakeRange(NSNotFound, 0)]; else [self insertText:t];
  }
}
#define PASS(name) - (void)name:(NSEvent *)e { if (_next) [_next name:e]; else [self noResponderFor:_cmd]; }
PASS(mouseDown) PASS(mouseUp) PASS(mouseDragged) PASS(mouseMoved) PASS(mouseEntered) PASS(mouseExited) PASS(scrollWheel) PASS(rightMouseDown) PASS(rightMouseUp) PASS(rightMouseDragged) PASS(otherMouseDown) PASS(otherMouseUp) PASS(otherMouseDragged) PASS(keyDown) PASS(keyUp) PASS(flagsChanged)
@end

// Whether the program has its own version of a method of AppKit.
BOOL own(NSView *v, SEL s, Class base) { return class_getMethodImplementation(object_getClass(v), s) != class_getMethodImplementation(base, s); }

@implementation NSView
- (id)init { return [self initWithFrame:NSZeroRect]; }
- (id)initWithFrame:(NSRect)r { if ((self = [super init])) { _frame = r; _bounds.size = r.size; _subviews = [[NSMutableArray alloc] init]; _autoresizes = _translates = _dirty = _outdated = YES; _tag = -1; } return self; }
- (void)encodeWithCoder:(NSCoder *)c { [super encodeWithCoder:c]; [c encodeRect:_frame forKey:@"NSFrame"]; [c encodeObject:_subviews forKey:@"NSSubviews"]; [c encodeInt:(int)(_mask | _autoresizes << 8 | (uint32_t)_hidden << 31) forKey:@"NSvFlags"]; }
- (id)initWithCoder:(NSCoder *)c {
  NSRect r = [c containsValueForKey:@"NSFrame"] ? [c decodeRectForKey:@"NSFrame"] : NSZeroRect; if ([c containsValueForKey:@"NSFrameSize"]) r.size = [c decodeSizeForKey:@"NSFrameSize"]; if ((self = [self initWithFrame:r])) [self _nib:c]; return self;
}
// The rest of what an interface file knows of a view.
- (void)_nib:(NSCoder *)c {
  if ([c containsValueForKey:@"NSvFlags"]) { uint32_t f = (uint32_t)[c decodeIntForKey:@"NSvFlags"]; _mask = f & 63; _autoresizes = f >> 8 & 1; _hidden = f >> 31; } if ([c containsValueForKey:@"NSTag"]) _tag = [c decodeIntegerForKey:@"NSTag"]; _translates = ![c decodeBoolForKey:@"NSDoNotTranslateAutoresizingMask"]; NSString *t = [c decodeObjectForKey:@"NSReuseIdentifierKey"]; if (t) [self setIdentifier:t]; t = [c decodeObjectForKey:@"NSToolTip"]; if ([t isKindOfClass:[NSString class]]) [self setToolTip:t];
  for (NSView *v in [c decodeObjectForKey:@"NSSubviews"]) if ([v isKindOfClass:[NSView class]]) [self addSubview:v];
  // A picture over everything beside it is meant as the background, although it comes last in some
  // files (VLC). Which rule macOS follows here is not known.
  NSView *cover = [_subviews lastObject]; BOOL all = [_subviews count] > 1 && [cover isKindOfClass:[NSImageView class]]; for (NSView *v in _subviews) all = all && NSContainsRect(NSInsetRect(cover->_frame, -1, -1), v->_frame); if (all) { [cover retain]; [_subviews removeLastObject]; [_subviews insertObject:cover atIndex:0]; [cover release]; }
  NSString *s = [c decodeObjectForKey:@"NSHuggingPriority"]; if ([s isKindOfClass:[NSString class]]) { NSSize p = NSSizeFromString(s); _hug[0] = p.width; _hug[1] = p.height; } s = [c decodeObjectForKey:@"NSAntiCompressionPriority"]; if ([s isKindOfClass:[NSString class]]) { NSSize p = NSSizeFromString(s); _resist[0] = p.width; _resist[1] = p.height; }
  NSArray *rules = [c decodeObjectForKey:@"NSViewConstraints"]; if ([rules isKindOfClass:[NSArray class]]) [self addConstraints:rules];
}
- (void)dealloc { [_drawable clearDrawable]; [_layer _setHost:nil]; [_layer release]; [self _forget]; [self _forgetRules]; [_rules release]; for (NSView *v in _subviews) { v->_superview = nil; if (v->_next == self) v->_next = nil; if (v->_controller && v->_controller->_next == self) v->_controller->_next = nil; } [_subviews release]; [_context release]; [_toolTip release]; [_identifier release]; [super dealloc]; }

- (NSWindow *)window { return _window; } - (NSView *)superview { return _superview ? _superview : frame_of_content(self); } - (NSArray *)subviews { return [[_subviews copy] autorelease]; }
- (NSView *)opaqueAncestor { return self; }
- (BOOL)isFlipped { return NO; } - (BOOL)isOpaque { return NO; }
// No view fills the screen without its window.
- (BOOL)isInFullScreenMode { return NO; } - (BOOL)enterFullScreenMode:(NSScreen *)s withOptions:(NSDictionary *)o { return NO; } - (void)exitFullScreenModeWithOptions:(NSDictionary *)o { }
- (BOOL)isHidden { return _hidden; } - (BOOL)isHiddenOrHasHiddenAncestor { return _hidden || [_superview isHiddenOrHasHiddenAncestor]; }
- (void)setHidden:(BOOL)h { if (_hidden == h) return; _hidden = h; control_set(self, SET_VISIBLE, !h && !_empty); if ([_superview isKindOfClass:[NSStackView class]]) [self _changed]; h ? [self viewDidHide] : [self viewDidUnhide]; }
- (BOOL)autoresizesSubviews { return _autoresizes; } - (void)setAutoresizesSubviews:(BOOL)y { _autoresizes = y; }
- (NSAutoresizingMaskOptions)autoresizingMask { return _mask; } - (void)setAutoresizingMask:(NSAutoresizingMaskOptions)m { _mask = m; }
- (NSInteger)tag { return _tag; } - (void)setTag:(NSInteger)t { _tag = t; }
// A layer lies behind what the view draws by itself. A view that fills its layer does not draw.
- (BOOL)wantsLayer { return _wantsLayer; } - (void)setWantsLayer:(BOOL)y { if (y == _wantsLayer) return; _wantsLayer = y; if (y) [self layer]; else if (!_wantsLayer) [self setLayer:nil]; } - (CALayer *)makeBackingLayer { return [CALayer layer]; } - (BOOL)wantsUpdateLayer { return NO; } - (void)updateLayer { }
- (CALayer *)layer { if (!_layer && [self wantsLayer]) { CALayer *l = [self makeBackingLayer]; if (l && ![l delegate]) [l setDelegate:self]; [self setLayer:l]; } return _layer; }
- (void)setLayer:(CALayer *)l { if (l == _layer) return; [_layer _setHost:nil]; [l retain]; [_layer release]; _layer = l; if (!l) { [self setNeedsDisplay:YES]; return; } [l _setHost:self]; [l setContentsScale:display.scale / 100.]; [l setNeedsDisplay]; [self _layerSize]; [self _layerChanged]; }
- (void)_layerSize { if (!_layer) return; [_layer setGeometryFlipped:[self isFlipped]]; [_layer setAnchorPoint:CGPointZero]; [_layer setPosition:_frame.origin]; [_layer setBounds:_bounds]; }
- (void)_layerChanged { pulse_layer(); _dirty = YES; redraw_later(); if (_number && !_canvas && [self _kind] == KIND_VIEW && ![_layer _empty]) [self _remake]; }
- (BOOL)_fillsLayer { return _layer && ([self wantsUpdateLayer] || [self respondsToSelector:@selector(displayLayer:)]); }
- (BOOL)translatesAutoresizingMaskIntoConstraints { return _translates; } - (void)setTranslatesAutoresizingMaskIntoConstraints:(BOOL)y { if (_translates == y) return; _translates = y; [self _changed]; }
- (BOOL)postsFrameChangedNotifications { return _posts; } - (void)setPostsFrameChangedNotifications:(BOOL)y { _posts = y; }
- (NSMenu *)menu { return _context; } - (void)setMenu:(NSMenu *)m { [m retain]; [_context release]; _context = m; } - (NSMenu *)menuForEvent:(NSEvent *)e { return [self menu]; }
- (void)rightMouseDown:(NSEvent *)e { NSMenu *m = [self menuForEvent:e]; if (m) [NSMenu popUpContextMenu:m withEvent:e forView:self]; else [super rightMouseDown:e]; }
- (NSString *)toolTip { return _toolTip; } - (void)setToolTip:(NSString *)t { if (t != _toolTip) { [_toolTip release]; _toolTip = [t copy]; } control_text(self, TEXT_TOOLTIP, t); }
- (NSString *)identifier { return _identifier; } - (void)setIdentifier:(NSString *)t { if (t != _identifier) { [_identifier release]; _identifier = [t copy]; } }
- (NSView *)nextKeyView { return _nextKey; } - (void)setNextKeyView:(NSView *)v { _nextKey = v; }
- (NSSize)intrinsicContentSize { return NSMakeSize(-1, -1); } - (NSSize)_plainFit { NSSize s = [self intrinsicContentSize]; return NSMakeSize(s.width < 0 ? _frame.size.width : s.width, s.height < 0 ? _frame.size.height : s.height); }
- (BOOL)acceptsFirstMouse:(NSEvent *)e { return NO; }

// ---- Tree
- (BOOL)isDescendantOf:(NSView *)v { for (NSView *p = self; p; p = p->_superview) if (p == v) return YES; return NO; }
- (NSView *)viewWithTag:(NSInteger)t { if ([self tag] == t) return self; for (NSView *v in _subviews) { NSView *f = [v viewWithTag:t]; if (f) return f; } return nil; }
- (void)addSubview:(NSView *)v { [self addSubview:v positioned:1 relativeTo:nil]; }
- (void)addSubview:(NSView *)v positioned:(NSInteger)p relativeTo:(NSView *)o {
  if (!v) return; if ([self isDescendantOf:v]) [NSException raise:NSInvalidArgumentException format:@"a view cannot be a subview of itself"]; [v retain]; if (v->_superview) [v removeFromSuperview]; [v viewWillMoveToSuperview:self]; NSUInteger i = o ? [_subviews indexOfObjectIdenticalTo:o] : NSNotFound; if (i == NSNotFound) i = p < 0 ? 0 : [_subviews count]; else if (p > 0) i++;
  BOOL last = i == [_subviews count]; [_subviews insertObject:v atIndex:i]; v->_superview = self; [v _follow:self]; [v _changed]; [v _moveTo:_window]; if (!last) for (NSUInteger k = i + 1; k < [_subviews count]; k++) control_set([_subviews objectAtIndex:k], SET_FRONT, 1); [v viewDidMoveToSuperview]; [self didAddSubview:v]; [v release];
}
- (void)removeFromSuperview { NSView *p = _superview; if (!p) return; [self retain]; [p willRemoveSubview:self]; [self _leave]; [self viewWillMoveToSuperview:nil]; if ([_window firstResponder] == self) [_window makeFirstResponder:nil]; [self _forget]; [self _moveTo:nil]; [p->_subviews removeObjectIdenticalTo:self]; _superview = nil; [self _follow:nil]; [self viewDidMoveToSuperview]; [self autorelease]; }
- (void)removeFromSuperviewWithoutNeedingDisplay { [self removeFromSuperview]; }
- (void)replaceSubview:(NSView *)v with:(NSView *)w { if (!w || v->_superview != self) return; [self addSubview:w positioned:1 relativeTo:v]; [v removeFromSuperview]; }
- (void)setSubviews:(NSArray *)a { for (NSView *v in [self subviews]) if (![a containsObject:v]) [v removeFromSuperview]; for (NSView *v in a) [self addSubview:v]; }
- (void)_moveTo:(NSWindow *)w {
  if (_window != w) {
    const BOOL seen = [w isVisible]; NSViewController *c = [[_controller retain] autorelease];
    [c _willShow:seen]; [self viewWillMoveToWindow:w]; _window = w; [self _realize]; for (NSView *v in [self subviews]) [v _moveTo:w]; [self viewDidMoveToWindow]; if (w && _window == w) [self viewDidChangeBackingProperties]; [c _didShow:seen];
  } else { [self _realize]; for (NSView *v in [self subviews]) [v _moveTo:w]; } }
- (void)viewWillMoveToWindow:(NSWindow *)w { } - (void)viewDidMoveToWindow { } - (void)viewDidChangeBackingProperties { } - (void)viewWillMoveToSuperview:(NSView *)v { } - (void)viewDidMoveToSuperview { } - (void)didAddSubview:(NSView *)v { } - (void)willRemoveSubview:(NSView *)v { } - (void)viewDidHide { } - (void)viewDidUnhide { } - (void)viewWillStartLiveResize { } - (void)viewDidEndLiveResize { } - (void)updateTrackingAreas { } - (void)resetCursorRects { }

// ---- Geometry
- (NSRect)frame { return _frame; } - (NSRect)bounds { return _bounds; }
- (void)setFrame:(NSRect)r { [self setFrameOrigin:r.origin]; [self setFrameSize:r.size]; }
- (void)setFrameOrigin:(NSPoint)p { if (NSEqualPoints(p, _frame.origin)) return; _frame.origin = p; [self _place]; if (_posts) [[NSNotificationCenter defaultCenter] postNotificationName:NSViewFrameDidChangeNotification object:self]; }
- (void)setFrameSize:(NSSize)s {
  s.width = fmax(0, s.width); s.height = fmax(0, s.height); NSSize old = _frame.size; if (NSEqualSizes(s, old)) return; _frame.size = s; if (!_customBounds) _bounds.size = s; [self _layerSize]; [self _place]; if (_autoresizes) [self resizeSubviewsWithOldSize:old]; if (![self isFlipped]) for (NSView *v in _subviews) [v _place]; [self setNeedsLayout:YES]; [self _changed]; [self setNeedsDisplay:YES]; if (_posts) [[NSNotificationCenter defaultCenter] postNotificationName:NSViewFrameDidChangeNotification object:self];
}
- (void)setBounds:(NSRect)r { [self setBoundsOrigin:r.origin]; [self setBoundsSize:r.size]; }
- (void)setBoundsOrigin:(NSPoint)p { if (NSEqualPoints(p, _bounds.origin)) return; _bounds.origin = p; for (NSView *v in _subviews) [v _place]; [self setNeedsDisplay:YES]; [[NSNotificationCenter defaultCenter] postNotificationName:NSViewBoundsDidChangeNotification object:self]; }
- (void)setBoundsSize:(NSSize)s { _customBounds = !NSEqualSizes(s, _frame.size); _bounds.size = s; [self setNeedsDisplay:YES]; }
- (void)resizeSubviewsWithOldSize:(NSSize)s { for (NSView *v in [self subviews]) [v resizeWithOldSuperviewSize:s]; }
// The part of a change that each flexible side takes is in proportion to its size.
static void stretch(CGFloat *at, CGFloat *size, CGFloat old, CGFloat now, BOOL low, BOOL inner, BOOL high) { CGFloat d = now - old, a = *at, b = *size, c = old - a - b, sum = (low ? a : 0) + (inner ? b : 0) + (high ? c : 0); int n = low + inner + high; if (!n || !d) return; if (sum <= 0) { if (low) *at += d / n; if (inner) *size += d / n; } else { if (low) *at += d * a / sum; if (inner) *size += d * b / sum; } }
- (void)resizeWithOldSuperviewSize:(NSSize)s { if (!_mask || !_translates) return; NSRect r = _frame; NSSize now = _superview->_bounds.size; stretch(&r.origin.x, &r.size.width, s.width, now.width, _mask & NSViewMinXMargin, (_mask & NSViewWidthSizable) != 0, (_mask & NSViewMaxXMargin) != 0); stretch(&r.origin.y, &r.size.height, s.height, now.height, (_mask & NSViewMinYMargin) != 0, (_mask & NSViewHeightSizable) != 0, (_mask & NSViewMaxYMargin) != 0); [self setFrame:r]; }
- (void)layout { } - (BOOL)needsLayout { return _needsLayout; } - (void)setNeedsLayout:(BOOL)y { _needsLayout = y; if (y) redraw_later(); }
- (void)layoutSubtreeIfNeeded { [self _settle]; [self _layout]; [self _settle]; }
- (void)_layout { if (_needsLayout) { _needsLayout = NO; [self layout]; } if (_island) [self _settle]; for (NSView *v in [self subviews]) [v _layout]; if (_island) [self _settle]; }
static CGAffineTransform to_parent(NSView *v) { // from the coordinates of a view to those of the one above
  CGFloat kx = v->_bounds.size.width > 0 ? v->_frame.size.width / v->_bounds.size.width : 1, ky = v->_bounds.size.height > 0 ? v->_frame.size.height / v->_bounds.size.height : 1; BOOL up = v->_superview ? [v->_superview isFlipped] : NO; if ([v isFlipped] == up) return CGAffineTransformMake(kx, 0, 0, ky, v->_frame.origin.x - v->_bounds.origin.x * kx, v->_frame.origin.y - v->_bounds.origin.y * ky); return CGAffineTransformMake(kx, 0, 0, -ky, v->_frame.origin.x - v->_bounds.origin.x * kx, v->_frame.origin.y + v->_frame.size.height + v->_bounds.origin.y * ky);
}
static CGAffineTransform to_window(NSView *v) { CGAffineTransform t = CGAffineTransformIdentity; for (; v; v = v->_superview) t = CGAffineTransformConcat(t, to_parent(v)); return t; }
static CGAffineTransform between(NSView *a, NSView *b) { if (a == b) return CGAffineTransformIdentity; return CGAffineTransformConcat(to_window(a), CGAffineTransformInvert(to_window(b))); }
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v { return CGPointApplyAffineTransform(p, between(v, self)); }
- (NSPoint)convertPoint:(NSPoint)p toView:(NSView *)v { return CGPointApplyAffineTransform(p, between(self, v)); }
- (NSRect)convertRect:(NSRect)r fromView:(NSView *)v { return CGRectApplyAffineTransform(r, between(v, self)); }
- (NSRect)convertRect:(NSRect)r toView:(NSView *)v { return CGRectApplyAffineTransform(r, between(self, v)); }
- (NSSize)convertSize:(NSSize)s fromView:(NSView *)v { CGSize r = CGSizeApplyAffineTransform(s, between(v, self)); return NSMakeSize(fabs(r.width), fabs(r.height)); }
- (NSSize)convertSize:(NSSize)s toView:(NSView *)v { CGSize r = CGSizeApplyAffineTransform(s, between(self, v)); return NSMakeSize(fabs(r.width), fabs(r.height)); }
- (NSRect)convertRectToBacking:(NSRect)r { CGFloat k = display.scale / 100.; return NSMakeRect(r.origin.x * k, r.origin.y * k, r.size.width * k, r.size.height * k); }
- (NSRect)visibleRect { if ([self isHiddenOrHasHiddenAncestor]) return NSZeroRect; NSRect r = _bounds; for (NSView *p = _superview; p; p = p->_superview) r = NSIntersectionRect(r, [self convertRect:p->_bounds fromView:p]); return r; }
- (BOOL)mouse:(NSPoint)p inRect:(NSRect)r { return NSPointInRect(p, r); }
- (NSView *)hitTest:(NSPoint)p { if (_hidden || !NSPointInRect(p, _frame)) return nil; NSPoint q = CGPointApplyAffineTransform(p, CGAffineTransformInvert(to_parent(self))); for (NSView *v in [_subviews reverseObjectEnumerator]) { NSView *h = [v hitTest:q]; if (h) return h; } return self; }

// ---- Drawing
// Drawing focus follows the current thread, independently of first responder.
// A draw callback can nest another draw or temporarily lock a different view.
static _Thread_local NSView *drawing;
static _Thread_local NSMutableArray *focusStack;
void draw_view(NSView *view, NSRect rect) {
  NSView *previous = drawing;
  drawing = view;
  @try { [view drawRect:rect]; }
  @finally { drawing = previous; }
}
+ (NSView *)focusView { return drawing; }
- (void)lockFocus {
  [NSGraphicsContext saveGraphicsState];
  if (!focusStack) focusStack = [[NSMutableArray alloc] init];
  [focusStack addObject:drawing ? (id)drawing : (id)[NSNull null]];
  drawing = [self retain];
}
- (BOOL)lockFocusIfCanDraw {
  if (![self window] || [self isHiddenOrHasHiddenAncestor]) return NO;
  [self lockFocus];
  return YES;
}
- (void)unlockFocus {
  if (drawing != self || !focusStack.count) return;
  id previous = focusStack.lastObject;
  drawing = previous == [NSNull null] ? nil : previous;
  [focusStack removeLastObject];
  if (!focusStack.count) { [focusStack release]; focusStack = nil; }
  [NSGraphicsContext restoreGraphicsState];
  [self release];
}
- (void)drawRect:(NSRect)r { }
- (BOOL)needsDisplay { return _dirty; } - (void)_display:(BOOL)y { _dirty = y; if (y) { if ([self _fillsLayer]) [_layer setNeedsDisplay]; redraw_later(); } }
// Subclasses may call either one from the other. Views answer to the name of layers too.
- (void)setNeedsDisplay:(BOOL)y { [self _display:y]; } - (void)setNeedsDisplay { [self setNeedsDisplay:YES]; } - (void)setNeedsDisplayInRect:(NSRect)r { [self _display:YES]; }
- (void)display { _dirty = YES; [self displayIfNeeded]; } - (void)displayIfNeeded { [self layoutSubtreeIfNeeded]; [self _drawAll]; } // Drawing may change the views below.
- (void)_drawAll { [self _draw]; for (NSView *v in [self subviews]) [v _drawAll]; }
- (BOOL)_draws { return own(self, @selector(drawRect:), [NSView class]); }
// The desktop reads a picture while the next one is made already, so it only gets finished ones.
static uint32_t *spare; static size_t spare_size; // of the last picture, for the next one
static uint32_t *sheet(size_t n) { uint32_t *p = spare; if (!p || spare_size < n) { free(p); p = malloc(n); spare_size = n; } spare = NULL; if (p) memset(p, 0, n); return p; }
static void sheet_done(uint32_t *p, size_t n) { free(spare); spare = p; spare_size = n; }
// A canvas has a limited size. Of a long document it holds what is visible and
// some more, so that not every step of a scroll view draws again.
static const CGFloat MOST_CANVAS = 4096;
- (BOOL)_long { NSRect all; const CGFloat k = display.scale / 100.; return !_customBounds && fmax(_frame.size.width, _frame.size.height) * k > MOST_CANVAS && [_superview _slides:&all]; }
- (NSRect)_visibleStrip { NSRect r = [self visibleRect]; r.origin.x -= _bounds.origin.x; r.origin.y = [self isFlipped] ? r.origin.y - _bounds.origin.y : NSMaxY(_bounds) - NSMaxY(r); return r; }
- (NSRect)_nextStrip {
  const NSRect whole = {NSZeroPoint, _frame.size}, seen = [self _visibleStrip];
  if (![self _long]) return whole;
  const CGFloat most = floor(MOST_CANVAS / (display.scale / 100.)), more = 400;
  if (!NSIsEmptyRect(_strip) && _strip.size.width <= most && _strip.size.height <= most && NSContainsRect(whole, _strip) && NSContainsRect(_strip, seen)) return _strip;
  NSRect r = NSIntegralRect(NSIntersectionRect(NSInsetRect(seen, -more, -more), whole));
  r.size.width = fmin(r.size.width, most); r.size.height = fmin(r.size.height, most);
  return r;
}
- (void)_draw {
  if (!_dirty || !_canvas || [self isHiddenOrHasHiddenAncestor]) return; if (_drawable || [self isKindOfClass:[NSOpenGLView class]]) { _dirty = NO; [_layer _prepare]; [self _drawGL]; return; } BOOL fills = [self _fillsLayer]; if (fills && [self wantsUpdateLayer] && [_layer needsDisplay] && ![self respondsToSelector:@selector(displayLayer:)]) [self updateLayer]; [_layer _prepare]; _dirty = NO; BOOL draws = !fills && [self _draws], layered = _layer && ![_layer _empty]; if (!draws && !layered) return; CGFloat k = display.scale / 100.;
  const NSRect strip = [self _nextStrip]; const BOOL part = !NSEqualSizes(strip.size, _frame.size);
  if (!NSEqualRects(strip, _strip)) { const BOOL was = _strip.origin.x != 0 || _strip.origin.y != 0; _strip = strip; if ((part || was) && _canvas != _number) display_words(MESSAGE_PLACE, _canvas, 4, (int)strip.origin.x, (int)strip.origin.y, (int)strip.size.width, (int)strip.size.height); }
  int w = (int)ceil(strip.size.width * k), h = (int)ceil(strip.size.height * k); if (w < 1 || h < 1 || !surface_resize(&_surface, _canvas, w, h)) return;
  if (layered && !draws && !_customBounds && !part && [_layer _copyTo:_surface.pixels width:(size_t)w height:(size_t)h down:[self isFlipped]]) { pulse_frame(); display_words(MESSAGE_FRAME, _canvas, 4, 0, 0, w, h); return; }
  size_t size = (size_t)w * (size_t)h * 4; uint32_t *pixels = sheet(size); if (!pixels) return; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(pixels, (size_t)w, (size_t)h, 8, (size_t)w * 4, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(s); if (!c) { free(pixels); return; }
  if ([self isFlipped]) { CGContextTranslateCTM(c, -strip.origin.x * k, h + strip.origin.y * k); CGContextScaleCTM(c, 1, -1); } else CGContextTranslateCTM(c, -strip.origin.x * k, h - (_frame.size.height - strip.origin.y) * k);
  CGContextScaleCTM(c, k * (_bounds.size.width > 0 ? _frame.size.width / _bounds.size.width : 1), k * (_bounds.size.height > 0 ? _frame.size.height / _bounds.size.height : 1)); CGContextTranslateCTM(c, -_bounds.origin.x, -_bounds.origin.y);
  if (layered) [_layer _drawBack:c]; if (draws)
  @autoreleasepool { [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:c flipped:[self isFlipped]]]; @try { draw_view(self, part ? NSMakeRect(_bounds.origin.x + strip.origin.x, [self isFlipped] ? _bounds.origin.y + strip.origin.y : NSMaxY(_bounds) - NSMaxY(strip), strip.size.width, strip.size.height) : _bounds); } @finally { [NSGraphicsContext restoreGraphicsState]; } } if (layered) [_layer _drawFront:c down:[self isFlipped]]; CGContextRelease(c);
  // Drawing may have changed the view itself.
  if (_canvas && _surface.pixels && _surface.width == w && _surface.height == h) { memcpy(_surface.pixels, pixels, size); pulse_frame(); display_words(MESSAGE_FRAME, _canvas, 4, 0, 0, w, h); } sheet_done(pixels, size);
}

// ---- The control on the desktop
- (BOOL)_scrollsItself { return NO; } - (int)_kind { return KIND_VIEW; } - (NSString *)_startText { return @""; } - (void)_describe { } - (void)_used:(const Event *)e text:(NSString *)t { }
- (NSRect)_seen { return _frame; } - (BOOL)_slides:(NSRect *)all { return NO; } - (void)_scrolled { if (_canvas && [self _long] && !NSContainsRect(_strip, [self _visibleStrip])) [self setNeedsDisplay:YES]; }
static void placed(NSView *v, int out[4]) { NSRect f = [v _seen]; NSView *p = v->_superview; CGFloat x = f.origin.x, y = f.origin.y; NSRect all; if (p && [p _slides:&all]) { x -= all.origin.x; y = [p isFlipped] ? y - all.origin.y : NSMaxY(all) - NSMaxY(f); } else if (p) { x -= p->_bounds.origin.x; y = [p isFlipped] ? y - p->_bounds.origin.y : p->_bounds.size.height - (y - p->_bounds.origin.y) - f.size.height; } else if (v->_window) y = [NSWindow contentRectForFrameRect:v->_window->_frame styleMask:v->_window->_style].size.height - NSMaxY(f); out[0] = (int)lround(x); out[1] = (int)lround(y); out[2] = (int)lround(x + f.size.width) - out[0]; out[3] = (int)lround(y + f.size.height) - out[1]; }
// A control without a size shows nothing, whatever it contains.
- (BOOL)_isEmpty { return [self isKindOfClass:[NSControl class]] && (_frame.size.width < 1 || _frame.size.height < 1); }
- (void)_place { if (!_number) return; int r[4]; placed(self, r); display_words(MESSAGE_PLACE, _number, 4, r[0], r[1], r[2], r[3]); BOOL none = [self _isEmpty]; if (none != _empty) { _empty = none; if (!_hidden) control_set(self, SET_VISIBLE, !none); } if (_canvas && _canvas != _number) { _strip = NSZeroRect; if (![self _long]) display_words(MESSAGE_PLACE, _canvas, 4, 0, 0, r[2], r[3]); else [self setNeedsDisplay:YES]; } }
- (void)_needCanvas { if (_canvas || !_number) return; int r[4]; placed(self, r); _canvas = next_number(); [parts() setObject:self forKey:[NSNumber numberWithUnsignedInt:_canvas]]; display_add(_canvas, _number, KIND_CANVAS, 0, 0, r[2], r[3], ""); _dirty = YES; redraw_later(); }
- (void)_realize {
  if (_number || !_window || !_window->_exists) return; uint32_t parent = _superview ? _superview->_number : (uint32_t)_window->_number; if (!parent) return; int r[4], kind = [self _kind]; placed(self, r); _number = next_number(); [parts() setObject:self forKey:[NSNumber numberWithUnsignedInt:_number]]; display_add(_number, parent, kind, r[0], r[1], r[2], r[3], [[self _startText] UTF8String]);
  // Mouse events come from a canvas as well, so views that want them get one too.
  static const char *mouse[] = {"mouseDown:", "mouseUp:", "mouseDragged:", "mouseMoved:", "rightMouseDown:", "scrollWheel:"}; [self layer]; BOOL wants = kind == KIND_VIEW && ([self _draws] || [self _fillsLayer] || (_layer && ![_layer _empty]) || _context || own(self, @selector(menuForEvent:), [NSView class])); for (int i = 0; i < 6 && kind == KIND_VIEW && !wants; i++) wants = own(self, sel_registerName(mouse[i]), [NSView class]);
  if (wants || _drawable) [self _needCanvas];
  _empty = [self _isEmpty]; if (_hidden || _empty) control_set(self, SET_VISIBLE, 0); if (_toolTip) control_text(self, TEXT_TOOLTIP, _toolTip); [self _describe]; if ([_window firstResponder] == self) control_set(self, SET_FOCUS, 1);
}
// The desktop removes everything inside together with a view.
- (void)_gone { }
static void forget(NSView *v) { [v _gone]; if (v->_number) CFDictionaryRemoveValue((CFMutableDictionaryRef)parts(), (CFTypeRef)[NSNumber numberWithUnsignedInt:v->_number]); if (v->_canvas) CFDictionaryRemoveValue((CFMutableDictionaryRef)parts(), (CFTypeRef)[NSNumber numberWithUnsignedInt:v->_canvas]); v->_number = v->_canvas = 0; v->_strip = NSZeroRect; surface_free(&v->_surface); v->_dirty = YES; for (NSView *s in v->_subviews) forget(s); }
static void realize(NSView *v) { [v _realize]; for (NSView *s in v->_subviews) realize(s); }
- (void)_remake {
  if (!_number) return; [self _forget]; realize(self); NSArray *all = _superview ? _superview->_subviews : nil; NSUInteger i = [all indexOfObjectIdenticalTo:self]; if (i == NSNotFound) return; for (i++; i < [all count]; i++) control_set([all objectAtIndex:i], SET_FRONT, 1);
}
- (void)_forget { if (_number) display_send(MESSAGE_REMOVE, _number, NULL, 0); forget(self); }
@end
