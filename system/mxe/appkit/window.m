// Windows. The desktop draws the frame and the title, AppKit fills the inside.
#import "document.h"
#import "view.h"
#import "drag.h"

NAMED(NSWindowWillCloseNotification, "NSWindowWillCloseNotification") NAMED(NSWindowDidResizeNotification, "NSWindowDidResizeNotification") NAMED(NSWindowDidMoveNotification, "NSWindowDidMoveNotification") NAMED(NSWindowDidBecomeKeyNotification, "NSWindowDidBecomeKeyNotification") NAMED(NSWindowDidResignKeyNotification, "NSWindowDidResignKeyNotification") NAMED(NSWindowDidBecomeMainNotification, "NSWindowDidBecomeMainNotification") NAMED(NSWindowDidResignMainNotification, "NSWindowDidResignMainNotification")
#define BAR 28 // height of the title
NSMutableArray *open_windows(void) { static NSMutableArray *a; if (!a) a = (id)CFArrayCreateMutable(NULL, 0, NULL); return a; }
static NSWindow *key_window;

extern void MXEReleaseKeys(void); // of CoreGraphics
@implementation NSScreen
+ (NSScreen *)mainScreen { static NSScreen *s; if (!s) s = [[NSScreen alloc] init]; return s; }
+ (NSArray *)screens { return [NSArray arrayWithObject:[self mainScreen]]; }
+ (NSScreen *)deepestScreen { return [self mainScreen]; }
- (NSRect)frame { return NSMakeRect(0, 0, display.width, display.height); }
- (NSRect)visibleFrame { return NSMakeRect(display.x, display.height - display.y - display.h, display.w, display.h); }
- (CGFloat)backingScaleFactor { return display.scale / 100.; } - (NSDictionary *)deviceDescription { return [NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:1], @"NSScreenNumber", [NSValue valueWithSize:[self frame].size], @"NSDeviceSize", [NSValue valueWithSize:NSMakeSize(72 * [self backingScaleFactor], 72 * [self backingScaleFactor])], @"NSDeviceResolution", [NSNumber numberWithInt:8], @"NSDeviceBitsPerSample", NSDeviceRGBColorSpace, @"NSDeviceColorSpaceName", @"YES", @"NSDeviceIsScreen", nil]; }
- (const int *)supportedWindowDepths { static const int all[] = {0x208, 0}; return all; }
- (int)depth { return 0x208; } - (NSInteger)maximumFramesPerSecond { return 60; } - (NSTimeInterval)minimumRefreshInterval { return 1 / 60.; } - (NSTimeInterval)maximumRefreshInterval { return 1 / 60.; } - (NSTimeInterval)displayUpdateGranularity { return 0; } - (NSTimeInterval)lastDisplayUpdateTimestamp { return [[NSProcessInfo processInfo] systemUptime]; } - (NSString *)localizedName { return @"Display"; } + (BOOL)screensHaveSeparateSpaces { return NO; } - (NSEdgeInsets)safeAreaInsets { return (NSEdgeInsets){0, 0, 0, 0}; } - (NSColorSpace *)colorSpace { return [NSColorSpace sRGBColorSpace]; } - (BOOL)canRepresentDisplayGamut:(NSInteger)g { return g == 1; } - (NSRect)convertRectToBacking:(NSRect)r { CGFloat k = [self backingScaleFactor]; return NSMakeRect(r.origin.x * k, r.origin.y * k, r.size.width * k, r.size.height * k); } - (CGFloat)maximumExtendedDynamicRangeColorComponentValue { return 1; } - (CGFloat)maximumPotentialExtendedDynamicRangeColorComponentValue { return 1; } - (CGFloat)maximumReferenceExtendedDynamicRangeColorComponentValue { return 0; }
@end

@implementation NSWindow
- (BOOL)worksWhenModal { return NO; } // a panel may say otherwise
- (NSMenu *)menu { return [NSApp mainMenu]; } - (void)setMenu:(NSMenu *)m { }
// The desktop draws the title above everything the program draws, also when the content is to
// reach below the title: then the whole frame is content, and the title is no part of it.
#define WHOLE(m) (((m) & (NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView)) == (NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView))
static CGFloat bar(NSWindowStyleMask m) { return m & NSWindowStyleMaskTitled && !WHOLE(m) ? BAR : 0; }
+ (NSRect)frameRectForContentRect:(NSRect)r styleMask:(NSWindowStyleMask)m { r.size.height += bar(m); return r; }
+ (NSRect)contentRectForFrameRect:(NSRect)r styleMask:(NSWindowStyleMask)m { r.size.height = fmax(0, r.size.height - bar(m)); return r; }
- (NSRect)frameRectForContentRect:(NSRect)r { r.size.height += _top; return [NSWindow frameRectForContentRect:r styleMask:_style]; }
- (NSRect)contentRectForFrameRect:(NSRect)r { r = [NSWindow contentRectForFrameRect:r styleMask:_style]; r.size.height = fmax(0, r.size.height - _top); return r; }
- (id)init { return [self initWithContentRect:NSMakeRect(0, 0, 400, 300) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES]; }
- (id)initWithContentRect:(NSRect)r styleMask:(NSWindowStyleMask)m backing:(NSBackingStoreType)b defer:(BOOL)d {
  if (!(self = [super init])) return nil; [NSApplication sharedApplication]; r.size.width = fmax(1, r.size.width); r.size.height = fmax(1, r.size.height); _style = m; _frame = [NSWindow frameRectForContentRect:r styleMask:m]; _title = @""; _alpha = 1; _releases = _shadow = _opaque = _canHide = YES; _moved = r.origin.x != 0 || r.origin.y != 0; _number = next_number(); _most = NSMakeSize(1e6, 1e6); [open_windows() addObject:self]; NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, r.size.width, r.size.height)]; [self setContentView:v]; [v release]; return self;
}
- (id)initWithContentRect:(NSRect)r styleMask:(NSWindowStyleMask)m backing:(NSBackingStoreType)b defer:(BOOL)d screen:(NSScreen *)s { return [self initWithContentRect:r styleMask:m backing:b defer:d]; }
- (void)dealloc { [self _gone]; [open_windows() removeObjectIdenticalTo:self]; if (key_window == self) key_window = nil; if (_content) { [_content _follow:nil]; [_content _moveTo:nil]; [_content release]; } for (NSWindow *w in _children) w->_over = nil; if (_over) [_over removeChildWindow:self]; if (_sheet) { _sheet->_parent = nil; [_sheet release]; } [_answer release]; [_sheets release]; [_children release]; [_inside release]; [_controller release]; if (_strip) { _strip->_next = nil; [self setToolbar:nil]; [_strip _moveTo:nil]; [_strip release]; } [_accessories release]; [_subtitle release]; [_saveName release]; [_title release]; [_background release]; [super dealloc]; }
- (void)_gone { if (!_exists) return; [_content _forget]; [_strip _forget]; display_send(MESSAGE_DESTROY, (uint32_t)_number, NULL, 0); _exists = NO; }

- (NSString *)title { return _title; } - (void)setTitle:(NSString *)t { if (t != _title) { [_title release]; _title = [t copy]; } if (_exists) display_send(MESSAGE_TITLE, (uint32_t)_number, [_title UTF8String], strlen([_title UTF8String])); }
- (NSView *)contentView { return _content; }
- (void)setContentView:(NSView *)v { if (v == _content) return; [v retain]; if (_content) { [_content _forget]; [_content _follow:nil]; [_content _moveTo:nil]; [_content release]; } _content = v; if (!v) return; if (v->_superview) [v removeFromSuperview]; NSRect r = [self contentRectForFrameRect:_frame]; [v _follow:self]; [v setFrame:NSMakeRect(0, 0, r.size.width, r.size.height)]; [v _moveTo:self]; }
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { static NSString *const names[] = {@"windowWillClose:", @"windowDidResize:", @"windowDidMove:", @"windowDidBecomeKey:", @"windowDidResignKey:", @"windowDidBecomeMain:", @"windowDidResignMain:"}; NSString *notes[] = {NSWindowWillCloseNotification, NSWindowDidResizeNotification, NSWindowDidMoveNotification, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification, NSWindowDidBecomeMainNotification, NSWindowDidResignMainNotification}; NSNotificationCenter *c = [NSNotificationCenter defaultCenter]; for (int i = 0; i < 7; i++) { if (_delegate) [c removeObserver:_delegate name:notes[i] object:self]; SEL s = NSSelectorFromString(names[i]); if ([d respondsToSelector:s]) [c addObserver:d selector:s name:notes[i] object:self]; } _delegate = d; }
- (NSRect)frame { return _frame; } - (NSInteger)windowNumber { return _number; } - (NSScreen *)screen { return [NSScreen mainScreen]; } - (CGFloat)backingScaleFactor { return display.scale / 100.; }
- (NSWindowStyleMask)styleMask { return _style; } - (void)setStyleMask:(NSWindowStyleMask)m {
  CGFloat change = bar(_style) - bar(m);
  _style = m;
  if (change == 0) return;
  NSSize s = _frame.size;
  _frame.size.height = -1; // the frame stays, its content does not
  [self _size:s];
}
#define SIMPLE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
// The desktop shows windows with their full colours. One that has faded out completely is
// not there, like one that is ordered out.
#define FADED (_alpha < .02)
- (CGFloat)alphaValue { return _alpha; } - (void)setAlphaValue:(CGFloat)a { BOOL was = FADED; _alpha = fmax(0, fmin(1, a)); if (FADED == was || !_visible || _hiddenByApp) return; if (FADED) [self _gone]; else { [self _open]; [_content displayIfNeeded]; } }
SIMPLE(NSInteger, level, setLevel, _level) SIMPLE(NSSize, maxSize, setMaxSize, _most) SIMPLE(BOOL, hasShadow, setHasShadow, _shadow) SIMPLE(BOOL, documentEdited, setDocumentEdited, _edited) SIMPLE(BOOL, hidesOnDeactivate, setHidesOnDeactivate, _hides) SIMPLE(BOOL, opaque, setOpaque, _opaque) SIMPLE(NSView *, initialFirstResponder, setInitialFirstResponder, _initial)
- (BOOL)isOpaque { return _opaque; } - (BOOL)isDocumentEdited { return _edited; } - (BOOL)releasedWhenClosed { return _releases; } - (BOOL)isReleasedWhenClosed { return _releases; } - (void)setReleasedWhenClosed:(BOOL)y { _releases = y; }
- (BOOL)acceptsMouseMovedEvents { return YES; } - (void)setAcceptsMouseMovedEvents:(BOOL)y { }
- (NSSize)minSize { return _least; } - (void)setMinSize:(NSSize)s { _least = s; [self _limits]; }
- (NSSize)contentMinSize { return NSMakeSize(_least.width, fmax(0, _least.height - bar(_style) - _top)); } - (void)setContentMinSize:(NSSize)s { [self setMinSize:NSMakeSize(s.width, s.height + bar(_style) + _top)]; }
- (NSSize)contentMaxSize { return NSMakeSize(_most.width, _most.height - bar(_style) - _top); } - (void)setContentMaxSize:(NSSize)s { _most = NSMakeSize(s.width, s.height + bar(_style) + _top); }
// These sizes describe eligibility for a full-screen tile. They are
// independent of zoom and of the normal desktop resize limits.
- (NSSize)minFullScreenContentSize {
  if (_hasTileMin) return _tileMin;
  NSSize minimum = self.contentMinSize;
  return NSMakeSize(fmax(minimum.width, _fitting.width), fmax(minimum.height, _fitting.height));
}
- (void)setMinFullScreenContentSize:(NSSize)size {
  _tileMin = size;
  _hasTileMin = YES;
}
- (NSSize)maxFullScreenContentSize {
  return _hasTileMax ? _tileMax : self.contentMaxSize;
}
- (void)setMaxFullScreenContentSize:(NSSize)size {
  _tileMax = size;
  _hasTileMax = YES;
}
- (void)_limits { int w = (int)fmax(_least.width, _fitting.width), h = (int)fmax(_least.height - bar(_style), _fitting.height > 0 ? _fitting.height + _top : 0); if (_exists && w >= 1 && h >= 1) display_words(MESSAGE_LIMITS, (uint32_t)_number, 2, w, h); }
- (NSColor *)backgroundColor { return _background ? _background : [NSColor windowBackgroundColor]; } - (void)setBackgroundColor:(NSColor *)c { [_background autorelease]; _background = [c copy]; if (_content && c) control_set(_content, SET_COLOR, argb(c)); }

SIMPLE(BOOL, canHide, setCanHide, _canHide)
// As with a faded window, keep the AppKit objects but remove the desktop
// surface. Restoring it must not resurrect windows ordered out or closed.
- (void)_setHiddenByApp:(BOOL)hidden {
  if (!_visible || _hiddenByApp == hidden) return;
  _hiddenByApp = hidden;
  if (hidden) [self _gone];
  else if (!FADED) { [self _open]; [_content displayIfNeeded]; }
}
- (BOOL)isVisible { return _visible && !_hiddenByApp; } - (BOOL)isKeyWindow { return key_window == self; } - (BOOL)isMainWindow { return NSApp.mainWindow == self; } - (BOOL)canBecomeKeyWindow { return (_style & (NSWindowStyleMaskTitled | NSWindowStyleMaskResizable)) != 0; } - (BOOL)canBecomeMainWindow { return [self canBecomeKeyWindow]; } - (BOOL)isMiniaturized { return NO; }
- (NSResponder *)firstResponder { return _first ? _first : self; }
- (BOOL)makeFirstResponder:(NSResponder *)r { if (!r) r = self; NSResponder *old = [self firstResponder]; if (r == old) return YES; if (![old resignFirstResponder]) return NO; if (r != self && (![r acceptsFirstResponder] || ![r becomeFirstResponder])) { _first = self; return NO; } _first = r; if ([r isKindOfClass:[NSView class]]) control_set((NSView *)r, SET_FOCUS, 1); return YES; }

// ---- On the desktop
// No window reaches above the menu bar. Its frame says where it really is.
- (NSPoint)_below:(NSPoint)p { if (display.height > 0) p.y = fmin(p.y, display.height - display.y - _frame.size.height); return p; }
// The Dock leaves out panels beside a window, and all above the level of dialogs (8): menus, tips. A program that only shows panels, like a choice of projects, would be missing there.
- (BOOL)isHelper {
  if (![self isKindOfClass:[NSPanel class]]) return NO; if (_level > 8 || ![self canBecomeKeyWindow]) return YES;
  for (NSWindow *w in [NSApp windows]) if (w != self && [w isVisible] && ![w isKindOfClass:[NSPanel class]] && [w canBecomeKeyWindow]) return YES;
  return NO;
}
- (void)_open {
  if (_exists) return;
  CGFloat room = display.h - BAR; // with the title above it
  if (WHOLE(_style) && _frame.size.height > room && room > 1) { _frame.origin.y += _frame.size.height - room; [self _size:NSMakeSize(_frame.size.width, room)]; }
  NSRect r = [NSWindow contentRectForFrameRect:_frame styleMask:_style]; uint32_t f = 0; if (!(_style & NSWindowStyleMaskTitled)) f |= PANE_BORDERLESS | (_shadow ? PANE_SHADOW : 0) | ([self isOpaque] ? 0 : PANE_CLEAR); if (!(_style & NSWindowStyleMaskResizable)) f |= PANE_FIXED | PANE_NO_MAXIMIZE; if (!(_style & NSWindowStyleMaskClosable)) f |= PANE_NO_CLOSE; if (!(_style & NSWindowStyleMaskMiniaturizable)) f |= PANE_NO_MINIMIZE; if (_parent) f |= PANE_NO_CLOSE | PANE_NO_MINIMIZE | PANE_NO_MAXIMIZE; if (_level > 0) f |= PANE_ON_TOP; if ([self isHelper]) f |= PANE_HELPER; if (![self canBecomeKeyWindow]) f |= PANE_NO_ACTIVATE | PANE_NO_FOCUS;
  int x = -1, y = -1; BOOL lower = NO; if (_moved) { const NSPoint p = [self _below:_frame.origin]; lower = p.y != _frame.origin.y; _frame.origin = p; x = (int)fmax(0, p.x); y = (int)(display.height - NSMaxY(_frame)); } display_create((uint32_t)_number, x, y, (int)r.size.width, (int)r.size.height, f, [_title UTF8String]); _exists = YES; drag_window((uint32_t)_number); [self _limits]; [_content _moveTo:self]; [self _bars]; [_strip _moveTo:self]; if (_background) control_set(_content, SET_COLOR, argb(_background)); menu_changed();
  if (lower) [[NSNotificationCenter defaultCenter] postNotificationName:NSWindowDidMoveNotification object:self];
}
// Without a wish of the program, a window that gets the keyboard for the first time
// gives it to its first view that takes keys. Of the controls only fields do.
static NSView *wanting_keys(NSView *v) {
  if (!v || [v isHidden]) return nil; BOOL field = [v isKindOfClass:[NSTextField class]] && [(NSTextField *)v isEditable]; if ((field || ![v isKindOfClass:[NSControl class]]) && [v acceptsFirstResponder]) return v;
  for (NSView *c in [v subviews]) { NSView *f = wanting_keys(c); if (f) return f; } return nil;
}
- (void)_key:(BOOL)on { [self _key:on makeMain:YES]; }
- (void)_key:(BOOL)on makeMain:(BOOL)makeMain {
  NSNotificationCenter *c = [NSNotificationCenter defaultCenter]; if (!on) { if (key_window != self) return; key_window = nil; [c postNotificationName:NSWindowDidResignKeyNotification object:self]; return; }
  if (_hiddenByApp || key_window == self || ![self canBecomeKeyWindow]) return; [key_window _key:NO]; key_window = self; if (!_first || _first == self) { NSView *v = _initial ? _initial : _asked ? nil : wanting_keys(_content); if (v) [self makeFirstResponder:v]; } _asked = YES; [c postNotificationName:NSWindowDidBecomeKeyNotification object:self]; if (makeMain && key_window == self) [self makeMainWindow]; menu_changed();
}
- (void)_show {
  [[self retain] autorelease];
  NSMutableArray *a = open_windows();
  [a removeObjectIdenticalTo:self];
  [a insertObject:self atIndex:0];
  const BOOL was = _visible;
  if (!was) controllers_will_show(_content, YES);
  _visible = YES;
  [self _setHiddenByApp:NSApp.hidden && self.canHide];
  if (_hiddenByApp) [self _passKey];
  else if (!FADED) [self _open];
  [_content displayIfNeeded];
  if (!was) controllers_did_show(_content, YES);
}
// As on a Mac every way but the first goes through orderWindow:relativeTo:, which programs replace.
- (void)orderFrontRegardless { [self _show]; }
- (void)orderFront:(id)s { [self orderWindow:NSWindowAbove relativeTo:0]; } - (void)orderBack:(id)s { [self orderWindow:NSWindowBelow relativeTo:0]; }
- (void)orderOut:(id)s { [self orderWindow:NSWindowOut relativeTo:0]; }
- (void)orderWindow:(NSInteger)p relativeTo:(NSInteger)n { p ? [self _show] : [self _leave]; }
- (void)_leave { if (!_visible) return; controllers_will_show(_content, NO); _visible = _hiddenByApp = NO; [self _passKey]; [self _gone]; controllers_did_show(_content, NO); }
// The next window in front gets the keyboard.
- (void)_passKey {
  if (NSApp.mainWindow == self) [NSApp _setMainWindow:nil];
  if (key_window != self) return;
  [self _key:NO];
  for (NSWindow *w in [NSArray arrayWithArray:open_windows()]) {
    if (key_window) break;
    if (w != self && w.visible && w.canBecomeKeyWindow)
      [w _key:YES makeMain:(!NSApp.hidden && !NSApp.mainWindow)];
  }
}
- (void)makeKeyWindow { [self _key:YES]; } - (void)makeMainWindow { [NSApp _setMainWindow:self]; } - (void)makeKeyAndOrderFront:(id)s { [self orderWindow:NSWindowAbove relativeTo:0]; [self _key:YES]; }
- (void)becomeKeyWindow { } - (void)resignKeyWindow { }
- (void)close {
  if (_closing) return; _closing = YES; [self retain]; [[NSNotificationCenter defaultCenter] postNotificationName:NSWindowWillCloseNotification object:self]; BOOL was = _visible; if (was) controllers_will_show(_content, NO); _visible = _hiddenByApp = NO; [self _passKey]; [self _gone]; if (was) controllers_did_show(_content, NO); _closing = NO; if (_releases) [self autorelease]; [self release]; if (!was) return;
  for (NSWindow *w in open_windows()) if (w->_visible && ![w isKindOfClass:[NSPanel class]]) return; id d = [NSApp delegate]; if ([d respondsToSelector:@selector(applicationShouldTerminateAfterLastWindowClosed:)] && [d applicationShouldTerminateAfterLastWindowClosed:NSApp]) [NSApp performSelector:@selector(terminate:) withObject:nil afterDelay:0];
}
- (void)performClose:(id)s { if ([_delegate respondsToSelector:@selector(windowShouldClose:)]) { if (![_delegate windowShouldClose:self]) return; } else if ([self respondsToSelector:@selector(windowShouldClose:)] && ![(id)self windowShouldClose:self]) return; NSWindowController *c = [self windowController]; id d = [c document]; if (![d isKindOfClass:[NSDocument class]]) { [self close]; return; } [d shouldCloseWindowController:c delegate:self shouldCloseSelector:@selector(_document:closes:context:) contextInfo:NULL]; }
- (void)_document:(NSDocument *)d closes:(BOOL)y context:(void *)x { if (!y) return; NSWindowController *c = [[[self windowController] retain] autorelease]; [[self retain] autorelease]; [self close]; [d _left:c]; }
- (void)center { NSRect v = [[NSScreen mainScreen] visibleFrame]; [self setFrameOrigin:NSMakePoint(round(NSMidX(v) - _frame.size.width / 2), round(v.origin.y + (v.size.height - _frame.size.height) * .6))]; }
- (void)setFrameOrigin:(NSPoint)p { _moved = YES; if (_exists) p = [self _below:p]; if (NSEqualPoints(p, _frame.origin)) return; _frame.origin = p; if (_exists) display_words(MESSAGE_MOVE, (uint32_t)_number, 2, (int)p.x, (int)(display.height - NSMaxY(_frame))); [self _save]; [[NSNotificationCenter defaultCenter] postNotificationName:NSWindowDidMoveNotification object:self]; }
- (void)setFrameTopLeftPoint:(NSPoint)p { [self setFrameOrigin:NSMakePoint(p.x, p.y - _frame.size.height)]; }
- (NSPoint)cascadeTopLeftFromPoint:(NSPoint)p { if (p.x || p.y) [self setFrameTopLeftPoint:p]; return NSMakePoint(_frame.origin.x + 24, NSMaxY(_frame) - 24); }
// The upper edge stays. The program hears of the size when the place is right as well.
- (void)_grow:(NSSize)s { _frame.origin.y += _frame.size.height - s.height; [self _size:s]; }
- (void)_size:(NSSize)s { if (NSEqualSizes(s, _frame.size)) return; _frame.size = s; NSRect r = [NSWindow contentRectForFrameRect:_frame styleMask:_style]; if (_exists && !_resizing) display_words(MESSAGE_SIZE, (uint32_t)_number, 2, (int)fmax(1, r.size.width), (int)fmax(1, r.size.height)); [_content setFrameSize:NSMakeSize(r.size.width, fmax(0, r.size.height - _top))]; [self _bars]; [self _save]; [[NSNotificationCenter defaultCenter] postNotificationName:NSWindowDidResizeNotification object:self]; }
- (void)setFrame:(NSRect)r display:(BOOL)d { [self _size:r.size]; [self setFrameOrigin:r.origin]; } - (void)setFrame:(NSRect)r display:(BOOL)d animate:(BOOL)a { [self setFrame:r display:d]; }
- (void)setContentSize:(NSSize)s { s.height += bar(_style) + _top; [self _grow:s]; }
- (void)display { [_content display]; [_strip display]; } - (void)displayIfNeeded { [_content displayIfNeeded]; [_strip displayIfNeeded]; }
- (NSRect)convertRectToScreen:(NSRect)r { return NSOffsetRect(r, _frame.origin.x, _frame.origin.y); } - (NSPoint)convertPointToScreen:(NSPoint)p { return NSMakePoint(p.x + _frame.origin.x, p.y + _frame.origin.y); } - (NSPoint)convertPointFromScreen:(NSPoint)p { return NSMakePoint(p.x - _frame.origin.x, p.y - _frame.origin.y); } - (NSRect)convertRectFromScreen:(NSRect)r { return NSOffsetRect(r, -_frame.origin.x, -_frame.origin.y); }
- (NSPoint)mouseLocationOutsideOfEventStream { NSPoint p = [NSEvent mouseLocation]; return NSMakePoint(p.x - _frame.origin.x, p.y - _frame.origin.y); }

- (void)_event:(const Event *)e {
  if (e->kind == EVENT_FOCUS) { if (!e->v[0]) MXEReleaseKeys(); [self _key:e->v[0] != 0 && !_hiddenByApp]; } else if (e->kind == EVENT_CLOSE) [self performClose:nil];
  else if (e->kind == EVENT_RESIZED) { NSSize s = NSMakeSize(e->v[0], e->v[1] + bar(_style)); CGFloat top = NSMaxY(_frame); if ([_delegate respondsToSelector:@selector(windowWillResize:toSize:)]) { NSSize t = [_delegate windowWillResize:self toSize:s]; if (!NSEqualSizes(s, t)) { _frame.origin.y = top - s.height; _frame.size = s; [self _grow:t]; return; } } _resizing = YES; [self _grow:s]; _resizing = NO; [_content displayIfNeeded]; }
}
- (BOOL)performKeyEquivalent:(NSEvent *)e { return [_content performKeyEquivalent:e]; }
- (void)sendEvent:(NSEvent *)e {
  [self _gestures:e];
  NSEventType t = [e type]; if (t == NSEventTypeFlagsChanged) { NSResponder *r = [self firstResponder]; [r && r != self ? r : (NSResponder *)_content flagsChanged:e]; return; } if (t == NSEventTypeKeyDown || t == NSEventTypeKeyUp) { NSResponder *r = [self firstResponder]; if (t == NSEventTypeKeyUp) [r == self ? (NSResponder *)_content : r keyUp:e]; else if (r != self) [r keyDown:e]; else [self keyDown:e]; return; }
  // The view that got the button keeps the mouse until it is released.
  NSView *v = [e _view]; switch (t) {
    case NSEventTypeLeftMouseDown: case NSEventTypeRightMouseDown: case NSEventTypeOtherMouseDown: { NSView *h = [_content hitTest:e->_at]; if (h) v = h; _tracked = v; if (t == NSEventTypeLeftMouseDown && v != [self firstResponder] && [v acceptsFirstResponder]) [self makeFirstResponder:v]; t == NSEventTypeLeftMouseDown ? [v mouseDown:e] : t == NSEventTypeRightMouseDown ? [v rightMouseDown:e] : [v otherMouseDown:e]; break; }
    case NSEventTypeLeftMouseUp: case NSEventTypeRightMouseUp: case NSEventTypeOtherMouseUp: { NSView *w = _tracked ? _tracked : v; _tracked = nil; t == NSEventTypeLeftMouseUp ? [w mouseUp:e] : t == NSEventTypeRightMouseUp ? [w rightMouseUp:e] : [w otherMouseUp:e]; break; }
    case NSEventTypeLeftMouseDragged: [_tracked ? _tracked : v mouseDragged:e]; break; case NSEventTypeRightMouseDragged: [_tracked ? _tracked : v rightMouseDragged:e]; break; case NSEventTypeOtherMouseDragged: [_tracked ? _tracked : v otherMouseDragged:e]; break;
    case NSEventTypeMouseMoved: [self _areas:e]; [v mouseMoved:e]; break; case NSEventTypeScrollWheel: { NSView *h = [_content hitTest:e->_at]; [h ? h : v scrollWheel:e]; break; } default: break;
  }
}
// The end of the chain: nothing beeps for the mouse.
- (void)mouseDown:(NSEvent *)e { } - (void)mouseUp:(NSEvent *)e { } - (void)mouseDragged:(NSEvent *)e { } - (void)mouseMoved:(NSEvent *)e { } - (void)scrollWheel:(NSEvent *)e { } - (void)rightMouseDown:(NSEvent *)e { } - (void)rightMouseUp:(NSEvent *)e { } - (void)keyUp:(NSEvent *)e { }
- (BOOL)tryToPerform:(SEL)s with:(id)o { if ([super tryToPerform:s with:o]) return YES; if ([_delegate respondsToSelector:s]) { [_delegate performSelector:s withObject:o]; return YES; } return NO; }
// Areas that want to know when the pointer enters and leaves them.
- (void)_areas:(NSEvent *)e {
  NSMutableArray *now = [NSMutableArray array]; for (NSView *v = [_content hitTest:e->_at]; v; v = v->_superview) for (NSTrackingArea *a in [v trackingAreas]) if ([a options] & NSTrackingInVisibleRect || NSPointInRect([v convertPoint:e->_at fromView:nil], [a rect])) [now addObject:a];
  NSArray *before = [_inside autorelease]; _inside = [now retain]; NSEventType t = e->_type; for (NSTrackingArea *a in before) if ([now indexOfObjectIdenticalTo:a] == NSNotFound && [a options] & NSTrackingMouseEnteredAndExited && [[a owner] respondsToSelector:@selector(mouseExited:)]) { e->_type = NSEventTypeMouseExited; e->_area = a; [[a owner] mouseExited:e]; }
  for (NSTrackingArea *a in now) if ([before indexOfObjectIdenticalTo:a] == NSNotFound && [a options] & NSTrackingMouseEnteredAndExited && [[a owner] respondsToSelector:@selector(mouseEntered:)]) { e->_type = NSEventTypeMouseEntered; e->_area = a; [[a owner] mouseEntered:e]; } e->_type = t; e->_area = nil;
  // The view under the pointer gets the movement as well, but only once.
  NSView *hit = [_content hitTest:e->_at]; for (NSTrackingArea *a in now) if (t == NSEventTypeMouseMoved && [a options] & NSTrackingMouseMoved && [a owner] != hit && [[a owner] respondsToSelector:@selector(mouseMoved:)]) { e->_area = a; [[a owner] mouseMoved:e]; } e->_area = nil;
}
// ---- Remembered places, and the controller of the content
- (NSString *)frameAutosaveName { return _saveName ? _saveName : @""; } - (NSString *)_saveKey:(NSString *)n { return [@"NSWindow Frame " stringByAppendingString:n]; }
- (BOOL)setFrameAutosaveName:(NSString *)n { [_saveName autorelease]; _saveName = nil; if (![n length]) return YES; [self setFrameUsingName:n]; _saveName = [n copy]; return YES; }
- (void)_save { if (_saveName) [self saveFrameUsingName:_saveName]; } - (void)saveFrameUsingName:(NSString *)n { [[NSUserDefaults standardUserDefaults] setObject:NSStringFromRect(_frame) forKey:[self _saveKey:n]]; }
- (BOOL)_placeAt:(NSRect)r {
  if (r.size.width < 40 || r.size.height < 40 || !NSIntersectsRect(r, [[NSScreen mainScreen] visibleFrame])) return NO;
  if (!(_style & NSWindowStyleMaskResizable)) r.size = _frame.size;
  [self setFrame:r display:YES];
  return YES;
}
- (BOOL)setFrameUsingName:(NSString *)n { NSString *s = [[NSUserDefaults standardUserDefaults] stringForKey:[self _saveKey:n]]; return s && [self _placeAt:NSRectFromString(s)]; }
// The frame of the window, then that of the screen.
- (NSString *)stringWithSavedFrame {
  NSRect f = _frame, s = [[NSScreen mainScreen] visibleFrame];
  return [NSString stringWithFormat:@"%.0f %.0f %.0f %.0f %.0f %.0f %.0f %.0f ", f.origin.x, f.origin.y, f.size.width, f.size.height,
                   s.origin.x, s.origin.y, s.size.width, s.size.height];
}
- (void)setFrameFromString:(NSString *)text {
  double v[4];
  if (sscanf([text UTF8String] ?: "", "%lf %lf %lf %lf", v, v + 1, v + 2, v + 3) == 4) [self _placeAt:NSMakeRect(v[0], v[1], v[2], v[3])];
}
- (BOOL)setFrameUsingName:(NSString *)n force:(BOOL)f { return [self setFrameUsingName:n]; }
- (NSViewController *)contentViewController { return _controller; } - (void)setContentViewController:(NSViewController *)c { [c retain]; [_controller release]; _controller = c; if (c) { NSSize s = [[c view] frame].size; [self setContentView:[c view]]; if (s.width > 0 && s.height > 0) [self setContentSize:s]; } }
- (NSUInteger)collectionBehavior { return _behavior; } - (void)setCollectionBehavior:(NSUInteger)b { _behavior = b; } - (void)setContentBorderThickness:(CGFloat)t forEdge:(NSRectEdge)e { } - (void)setAutorecalculatesContentBorderThickness:(BOOL)y forEdge:(NSRectEdge)e { }
- (BOOL)isMovableByWindowBackground { return NO; } - (void)setMovableByWindowBackground:(BOOL)y { } - (BOOL)isExcludedFromWindowsMenu { return NO; } - (void)setExcludedFromWindowsMenu:(BOOL)y { } - (BOOL)isRestorable { return NO; } - (void)setRestorable:(BOOL)y { } - (void)setRestorationClass:(Class)c { } - (BOOL)ignoresMouseEvents { return NO; } - (void)setIgnoresMouseEvents:(BOOL)y { }
- (void)endEditingFor:(id)o { if (_first && _first != self && (!o || o == _first)) [self makeFirstResponder:nil]; } - (NSText *)fieldEditor:(BOOL)y forObject:(id)o { return nil; } - (void)miniaturize:(id)s { } - (void)deminiaturize:(id)s { [self makeKeyAndOrderFront:s]; } - (void)performMiniaturize:(id)s { }
// The size that the program finds best for its content, or the whole room; a
// second time leads back.
- (NSRect)_best { NSRect r = [[NSScreen mainScreen] visibleFrame]; id d = _delegate; return [d respondsToSelector:@selector(windowWillUseStandardFrame:defaultFrame:)] ? [d windowWillUseStandardFrame:self defaultFrame:r] : r; }
- (BOOL)isZoomed { NSRect r = [self _best]; return (_style & NSWindowStyleMaskResizable) && fabs(r.size.width - _frame.size.width) < 1 && fabs(r.size.height - _frame.size.height) < 1; }
- (void)zoom:(id)s {
  NSRect to = [self _best]; if ([self isZoomed]) { if (NSIsEmptyRect(_before)) return; to = _before; } else _before = _frame;
  id d = _delegate; if ([d respondsToSelector:@selector(windowShouldZoom:toFrame:)] && ![d windowShouldZoom:self toFrame:to]) return;
  [self setFrame:to display:YES];
}
- (void)performZoom:(id)s { [self zoom:s]; }
- (void)toggleFullScreen:(id)s { [self zoom:s]; } - (void)update { } - (void)setViewsNeedDisplay:(BOOL)y { [_content setNeedsDisplay:y]; } - (NSAppearance *)effectiveAppearance { return [NSApp effectiveAppearance]; } 
// A Mac sets a second bit besides the documented one. Electron relies on it.
- (NSWindowOcclusionState)occlusionState { return 0x2000 | ([self isVisible] ? NSWindowOcclusionStateVisible : 0); }
// The desktop knows one colour space.
- (NSColorSpace *)colorSpace { return [NSColorSpace sRGBColorSpace]; } - (void)setColorSpace:(NSColorSpace *)c { }
@end
@implementation NSPanel { BOOL _needed, _floating, _modalToo; }
- (BOOL)becomesKeyOnlyIfNeeded { return _needed; } - (void)setBecomesKeyOnlyIfNeeded:(BOOL)y { _needed = y; } - (BOOL)isFloatingPanel { return _floating; } - (void)setFloatingPanel:(BOOL)y { _floating = y; [self setLevel:y ? 3 : 0]; } - (BOOL)worksWhenModal { return _modalToo; } - (void)setWorksWhenModal:(BOOL)y { _modalToo = y; }
@end
