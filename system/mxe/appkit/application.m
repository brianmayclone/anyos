// The application: its loop, events, menus and the clipboard.
#import "document.h"
#import "storyboard.h"
#import "pulse.h"
#import "view.h"
#import "pasteboard.h"
#import "drag.h"
#include <crt_externs.h>

NAMED(NSModalPanelRunLoopMode, "NSModalPanelRunLoopMode") NAMED(NSEventTrackingRunLoopMode, "NSEventTrackingRunLoopMode") NAMED(NSApplicationWillFinishLaunchingNotification, "NSApplicationWillFinishLaunchingNotification") NAMED(NSApplicationDidFinishLaunchingNotification, "NSApplicationDidFinishLaunchingNotification") NAMED(NSApplicationWillTerminateNotification, "NSApplicationWillTerminateNotification") NAMED(NSApplicationDidBecomeActiveNotification, "NSApplicationDidBecomeActiveNotification") NAMED(NSApplicationDidResignActiveNotification, "NSApplicationDidResignActiveNotification")
NSApplication *NSApp;
void NSBeep(void) { }

// ---- Events
// anyOS has Ctrl where macOS has Command, so shortcuts work as the user expects.
NSEventModifierFlags modifiers(int m) { return (m & 1 ? NSEventModifierFlagShift : 0) | (m & 2 ? NSEventModifierFlagCommand : 0) | (m & 4 ? NSEventModifierFlagOption : 0); }
static NSPoint pointer; static NSUInteger buttons; static uint32_t held; // the canvas under the left button
@implementation NSEvent
- (void)dealloc { objc_destroyWeak(&_window); objc_destroyWeak(&_view); [_text release]; [_plain release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { return [self retain]; }
// A program may keep an event longer than its window lives: browsers ask it again when a page has answered.
- (NSWindow *)window { return objc_loadWeak(&_window); } - (NSView *)_view { return objc_loadWeak(&_view); } - (void)_setWindow:(NSWindow *)w view:(NSView *)v { objc_storeWeak(&_window, w); objc_storeWeak(&_view, v); }
- (NSEventType)type { return _type; } - (NSEventModifierFlags)modifierFlags { return _flags; } - (NSTimeInterval)timestamp { return _time; } - (NSInteger)windowNumber { return _number; } - (NSInteger)clickCount { return _clicks; } - (NSInteger)buttonNumber { return _button; } - (NSInteger)data1 { return _one; } - (NSInteger)data2 { return _two; } - (NSPoint)locationInWindow { return _at; } - (short)subtype { return _subtype; }
- (CGFloat)deltaX { return _dx; } - (CGFloat)deltaY { return _dy; } - (CGFloat)deltaZ { return 0; } - (CGFloat)scrollingDeltaX { return _dx; } - (CGFloat)scrollingDeltaY { return _dy; } - (BOOL)hasPreciseScrollingDeltas { return NO; } - (NSUInteger)phase { return 0; } - (NSUInteger)momentumPhase { return 0; }
- (NSString *)characters { return _text; } - (NSString *)charactersIgnoringModifiers { return _plain; } - (BOOL)isARepeat { return _again; } - (unsigned short)keyCode { return _code; }
+ (BOOL)isSwipeTrackingFromScrollEventsEnabled { return NO; }
+ (NSPoint)mouseLocation { return pointer; } + (NSUInteger)pressedMouseButtons { return buttons; } + (NSEventModifierFlags)modifierFlags { return [[NSApp currentEvent] modifierFlags]; } + (NSTimeInterval)doubleClickInterval { return .5; }
+ (NSEvent *)otherEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(NSGraphicsContext *)c subtype:(short)u data1:(NSInteger)a data2:(NSInteger)b { NSEvent *e = [[[NSEvent alloc] init] autorelease]; e->_type = t; e->_at = p; e->_flags = f; e->_time = s; e->_number = w; [e _setWindow:[NSApp windowWithWindowNumber:w] view:nil]; e->_subtype = u; e->_one = a; e->_two = b; return e; }
+ (NSEvent *)mouseEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(NSGraphicsContext *)c eventNumber:(NSInteger)n clickCount:(NSInteger)k pressure:(float)q { NSEvent *e = [self otherEventWithType:t location:p modifierFlags:f timestamp:s windowNumber:w context:c subtype:0 data1:0 data2:0]; e->_clicks = k; NSWindow *of = [e window]; [e _setWindow:of view:[of contentView]]; e->_button = t == NSEventTypeRightMouseDown || t == NSEventTypeRightMouseUp || t == NSEventTypeRightMouseDragged ? 1 : t == NSEventTypeOtherMouseDown || t == NSEventTypeOtherMouseUp || t == NSEventTypeOtherMouseDragged ? 2 : 0; return e; }
+ (NSEvent *)keyEventWithType:(NSEventType)t location:(NSPoint)p modifierFlags:(NSEventModifierFlags)f timestamp:(NSTimeInterval)s windowNumber:(NSInteger)w context:(NSGraphicsContext *)c characters:(NSString *)k charactersIgnoringModifiers:(NSString *)i isARepeat:(BOOL)r keyCode:(unsigned short)n { NSEvent *e = [self otherEventWithType:t location:p modifierFlags:f timestamp:s windowNumber:w context:c subtype:0 data1:0 data2:0]; e->_text = [k copy]; e->_plain = [i copy]; e->_again = r; e->_code = n; return e; }
// The Ctrl key stands for Command. Where no menu wants the key, it is Control:
// editors and terminals live from it.
- (void)_control { if ((_flags & (NSEventModifierFlagCommand | NSEventModifierFlagOption)) != NSEventModifierFlagCommand || [_plain length] != 1) return; unichar c = [_plain characterAtIndex:0]; if (c >= 'a' && c <= 'z') c -= 32; if (c < '@' || c > '_') return; c &= 31; _flags = (_flags & ~NSEventModifierFlagCommand) | NSEventModifierFlagControl; [_text release]; _text = [[NSString alloc] initWithCharacters:&c length:1]; }
@end

// Key numbers of macOS by the scan codes of PC keyboards.
extern const uint8_t mac_code[87]; // display.c
static const struct { uint16_t key; uint8_t code; unichar c; } special[] = {{0x100, 36, '\r'}, {0x101, 51, 0x7f}, {0x102, 48, '\t'}, {0x103, 53, 27}, {0x104, 49, ' '}, {0x105, 126, NSUpArrowFunctionKey}, {0x106, 125, NSDownArrowFunctionKey}, {0x107, 123, NSLeftArrowFunctionKey}, {0x108, 124, NSRightArrowFunctionKey}, {0x120, 117, NSDeleteFunctionKey}, {0x121, 115, NSHomeFunctionKey}, {0x122, 119, NSEndFunctionKey}, {0x123, 116, NSPageUpFunctionKey}, {0x124, 121, NSPageDownFunctionKey}, {0x140, 122, NSF1FunctionKey}, {0x141, 120, NSF1FunctionKey + 1}, {0x142, 99, NSF1FunctionKey + 2}, {0x143, 118, NSF1FunctionKey + 3}, {0x144, 96, NSF1FunctionKey + 4}, {0x145, 97, NSF1FunctionKey + 5}, {0x146, 98, NSF1FunctionKey + 6}, {0x147, 100, NSF1FunctionKey + 7}, {0x148, 101, NSF1FunctionKey + 8}, {0x149, 109, NSF1FunctionKey + 9}, {0x14a, 103, NSF1FunctionKey + 10}, {0x14b, 111, NSF1FunctionKey + 11}};
static NSString *letter(uint32_t c) { if (!c) return @""; if (c < 0x10000) { unichar u = (unichar)c; return [NSString stringWithCharacters:&u length:1]; } unichar u[2] = {(unichar)(0xD7C0 + (c >> 10)), (unichar)(0xDC00 + (c & 1023))}; return [NSString stringWithCharacters:u length:2]; }
extern void MXEHoldKey(unsigned, bool); extern void MXEHoldModifiers(uint64_t); extern void MXEReleaseKeys(void); // of CoreGraphics
static NSEvent *key_event(const Event *e, NSWindow *w) {
  uint32_t c = (uint32_t)e->v[2], k = (uint32_t)e->v[1]; int code = k < sizeof mac_code ? mac_code[k] : 255; for (size_t i = 0; i < sizeof special / sizeof *special; i++) if (special[i].key == k) { code = special[i].code; c = special[i].c; if (k == 0x102 && e->v[3] & 1) c = 25; }
  // With Ctrl held a letter can arrive as a control character.
  uint32_t plain = c; if (e->v[3] & 2 && c && c < 27 && k < 0x100) plain = c = c + 'a' - 1;
  if (code != 55 && (code < 56 || code > 60)) MXEHoldKey((unsigned)code, e->v[0]); MXEHoldModifiers(modifiers(e->v[3]));
  // Shift, Ctrl and the like alone are no keys for a program, it learns of them as a change.
  BOOL alone = !c && (code == 255 || code == 56 || code == 58 || code == 59 || code == 60); return [NSEvent keyEventWithType:alone ? NSEventTypeFlagsChanged : e->v[0] ? NSEventTypeKeyDown : NSEventTypeKeyUp location:NSZeroPoint modifierFlags:modifiers(e->v[3]) | (c >= 0xF700 && c < 0xF900 ? NSEventModifierFlagFunction : 0) timestamp:(uint32_t)e->v[4] / 1000. windowNumber:[w windowNumber] context:nil characters:letter(c) charactersIgnoringModifiers:letter(plain) isARepeat:NO keyCode:(unsigned short)code];
}
static NSEvent *mouse_event(const Event *e, NSView *v) {
  static NSTimeInterval last; static NSPoint where; static NSInteger clicks; NSEvent *n = [[[NSEvent alloc] init] autorelease]; BOOL wheel = e->kind == EVENT_SCROLL; int x = wheel ? e->v[0] : e->v[1], y = wheel ? e->v[1] : e->v[2], m = wheel ? e->v[3] : e->v[3] >> 8, b = wheel ? 0 : e->v[3] & 255; n->_time = (uint32_t)e->v[4] / 1000.; n->_flags = modifiers(m); MXEHoldModifiers(n->_flags); [n _setWindow:v->_window view:v]; n->_number = [v->_window windowNumber]; n->_button = b > 1 ? b - 1 : 0;
  if (e->window == v->_canvas) { x += (int)v->_strip.origin.x; y += (int)v->_strip.origin.y; } NSRect o = v->_bounds; CGFloat kx = v->_frame.size.width > 0 ? o.size.width / v->_frame.size.width : 1, ky = v->_frame.size.height > 0 ? o.size.height / v->_frame.size.height : 1; n->_at = [v convertPoint:NSMakePoint(o.origin.x + x * kx, [v isFlipped] ? o.origin.y + y * ky : NSMaxY(o) - y * ky) toView:nil]; NSPoint s = [v->_window convertRectToScreen:NSMakeRect(n->_at.x, n->_at.y, 0, 0)].origin; n->_dx = s.x - pointer.x; n->_dy = pointer.y - s.y; pointer = s;
  if (wheel) { n->_type = NSEventTypeScrollWheel; n->_dx = 0; n->_dy = e->v[2]; return n; } int kind = b <= 1 ? 0 : b == 2 ? 1 : 2; static const NSEventType types[3][3] = {{NSEventTypeLeftMouseUp, NSEventTypeLeftMouseDown, NSEventTypeLeftMouseDragged}, {NSEventTypeRightMouseUp, NSEventTypeRightMouseDown, NSEventTypeRightMouseDragged}, {NSEventTypeOtherMouseUp, NSEventTypeOtherMouseDown, NSEventTypeOtherMouseDragged}}; n->_type = e->v[0] == 2 && !b ? NSEventTypeMouseMoved : types[kind][e->v[0] % 3];
  if (e->v[0] == 1) { if (!kind) held = e->window; clicks = n->_time - last < .5 && hypot(s.x - where.x, s.y - where.y) < 4 ? clicks + 1 : 1; last = n->_time; where = s; buttons |= 1u << kind; } else if (e->v[0] == 0) buttons &= ~(1u << kind); n->_clicks = e->v[0] == 2 ? 0 : clicks; return n;
}

// The desktop has the pointer during a drag and tells no release.
uint32_t drag_canvas(void) { return buttons & 1 ? held : 0; } void drag_pointer(NSPoint p) { pointer = p; } void drag_over(void) { buttons &= ~(NSUInteger)1; held = 0; }

// ---- Loop
static NSMutableArray *queue; static BOOL redraw, menus; static NSString *copied; static void arrived(void); static void popup_used(int n); static void send_menu(BOOL always);
void redraw_later(void) { redraw = YES; CFRunLoopWakeUp(CFRunLoopGetMain()); } static BOOL asking;
// While the menu is put together, programs set titles and marks. That is part of the answer.
void menu_changed(void) { if (asking) return; menus = YES; redraw_later(); }
// macOS asks for the state of the items when a menu opens. The desktop has the menu
// already then, so the items are asked again shortly after the program did something,
// and after input the menus are told that they open.
static BOOL check_due, opening;
// Asks the program for its menus. What goes wrong there ends the question, not the work that waits for it.
static BOOL telling;
static void ask_menu(BOOL always) { @try { send_menu(always); } @catch (NSException *e) { asking = telling = NO; NSLog(@"A menu could not be read: %@", [e reason]); } }
static void check_menu(CFRunLoopTimerRef t, void *i) { check_due = NO; @autoreleasepool { ask_menu(NO); } }
static void check_later(void) { if (check_due || asking) return; check_due = YES; CFRunLoopTimerRef t = CFRunLoopTimerCreate(NULL, CFAbsoluteTimeGetCurrent() + .3, 0, 0, 0, check_menu, NULL); CFRunLoopAddTimer(CFRunLoopGetMain(), t, kCFRunLoopCommonModes); CFRelease(t); }
static void before_waiting(CFRunLoopObserverRef o, CFRunLoopActivity a, void *i) { [NSApp _modalFirst]; if (!redraw) return; redraw = NO; pulse_drawn(); if (menus) { menus = NO; popups_follow(); ask_menu(YES); } check_later(); for (NSWindow *w in [NSArray arrayWithArray:open_windows()]) if (w->_visible) [w displayIfNeeded]; else [[w contentView] _drawUnseen]; }
// The connection cannot be read again from inside of its own callback, but an
// action may well open a message that waits. So all of them take their turn
// in the queue.
@interface Turn : NSObject { @public void (^_run)(void); }
@end
@implementation Turn
- (void)dealloc { [_run release]; [super dealloc]; }
@end
static void later(void (^b)(void)) { Turn *t = [[Turn alloc] init]; t->_run = [b copy]; [queue addObject:t]; [t release]; }
// A desktop popup takes focus while AppKit is tracking it. Resigning the
// owner at that point can discard the menu before its action is delivered.
typedef struct PopupFocus {
  NSWindow *owner;
  BOOL lost;
  struct PopupFocus *previous;
} PopupFocus;
static PopupFocus *tracking;

static void window_event(NSWindow *w, const Event *e) {
  if (e->kind == EVENT_FOCUS) {
    for (PopupFocus *p = tracking; p; p = p->previous) {
      if (p->owner != w) continue;
      p->lost = !e->v[0];
      if (p->lost) { MXEReleaseKeys(); return; }
      break;
    }
  }
  [w _event:e];
}
static void received(const Event *event, const char *text) { opening = YES; check_later(); @autoreleasepool {
  const Event copy = *event, *e = &copy; if (e->kind == EVENT_CLIPBOARD) { [copied release]; copied = [[NSString alloc] initWithUTF8String:text]; clipboard_changes++; return; } if (e->kind == EVENT_MENU) { later(^{ if (copy.v[1]) popup_used(copy.v[0]); else [(id)NSApp _menu:copy.v[0]]; }); return; }
  if (e->kind == EVENT_DRAG) { NSString *t = [NSString stringWithUTF8String:text]; later(^{ drag_event(&copy, t); }); return; }
  if (e->kind == EVENT_PRINTED) { NSString *t = [NSString stringWithUTF8String:text]; later(^{ NSWindow *w = [NSApp windowWithWindowNumber:copy.window]; if ([w isKindOfClass:[MXEPrintDialog class]]) [(MXEPrintDialog *)w _printed:t event:&copy]; }); return; }
  if (e->kind == EVENT_PICKED) { NSString *t = [NSString stringWithUTF8String:text]; later(^{ NSWindow *w = [NSApp windowWithWindowNumber:copy.window]; if ([w isKindOfClass:[NSSavePanel class]]) [(NSSavePanel *)w _picked:t]; }); return; }
  for (NSWindow *w in [NSArray arrayWithArray:open_windows()]) if ([w windowNumber] == (NSInteger)e->window) { [[w retain] autorelease]; if (e->kind == EVENT_KEY) [queue addObject:key_event(e, w)]; else later(^{ window_event(w, &copy); }); return; }
  if (e->kind == EVENT_OPEN) { NSString *t = [NSString stringWithUTF8String:text]; if (t) later(^{ [(id)NSApp _openFiles:[NSArray arrayWithObject:t]]; }); return; }
  if (e->kind == EVENT_CLOSE && !e->window) { [NSApp performSelector:@selector(terminate:) withObject:nil afterDelay:0]; return; }
  NSView *v = [parts() objectForKey:[NSNumber numberWithUnsignedInt:e->window]]; if (!v) return; [[v retain] autorelease]; if (e->kind == EVENT_MOUSE || e->kind == EVENT_SCROLL) { NSEvent *n = mouse_event(e, v), *l = [queue lastObject]; if (l && ![l isKindOfClass:[Turn class]] && l->_type == n->_type && l->_view == v && (n->_type == NSEventTypeMouseMoved || n->_type == NSEventTypeLeftMouseDragged)) { n->_dx += l->_dx; n->_dy += l->_dy; [queue removeLastObject]; } [queue addObject:n]; } else if (e->kind == EVENT_CONTROL) { NSString *s = [NSString stringWithUTF8String:text]; later(^{ if (!v->_number) return; NSWindow *m = [NSApp modalWindow]; if (m && v->_window != m) [v _describe]; else [v _used:&copy text:s]; }); }
} }
static void readable(CFSocketRef s, CFSocketCallBackType t, CFDataRef a, const void *d, void *i) { arrived(); }
static void arrived(void) { if (!display_read()) { CFRunLoopStop(CFRunLoopGetMain()); [NSApp performSelector:@selector(_lost) withObject:nil afterDelay:0]; } }

@interface NSMenuItem ()
- (void)_validate;
@end
@interface NSApplication () { @public __weak id _delegate; NSMenu *_menu, *_windowsMenu, *_services, *_help, *_dock; NSWindow *_modal; NSEvent *_current; BOOL _running, _ready, _active, _ending, _hidden; __weak NSWindow *_keyBeforeHide, *_mainBeforeHide, *_mainWindow; NSModalResponse _code; NSApplicationActivationPolicy _policy; NSMutableArray *_shown; }
- (void)_modalFirst;
@end
@interface NSAppleEventManager (MXEDocuments) - (BOOL)_openFiles:(NSArray *)files; @end
@interface NSView (MXEKeys) - (BOOL)_wantsKeyDownForEvent:(NSEvent *)e; @end
// A shortcut that no menu takes becomes one with Control, as terminals expect
// it. Browsers look at the Command key themselves and say so, programs with Qt
// have shortcuts that are in no menu. SWT tells a menu its shortcuts only while
// it is open and otherwise looks for them in the keys of its views. Going
// through tabs is a shortcut with Control in all of them.
// Views of web pages take every key that they are asked about. On a Mac nobody asks them about
// plain ones, and those that a page leaves over would go round in circles.
static BOOL may_be_shortcut(NSWindow *w, NSEvent *e) { return [e modifierFlags] & (NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagFunction) || ![[w firstResponder] respondsToSelector:@selector(_wantsKeyDownForEvent:)]; }
static BOOL takes_command(NSWindow *w, NSEvent *e) { id r = [w firstResponder]; if ([e keyCode] == 48) return NO; NSString *kind = NSStringFromClass([r class]); if ([kind hasPrefix:@"QNSView"] || [kind hasPrefix:@"SWT"]) return YES; return [r respondsToSelector:@selector(_wantsKeyDownForEvent:)] && [r _wantsKeyDownForEvent:e]; }
@implementation NSApplication
static NSApplicationActivationPolicy first_policy; // from before there was an application
void _MXESetActivationPolicy(NSApplicationActivationPolicy p) {
  if (NSApp) [NSApp setActivationPolicy:p];
  else first_policy = p;
}
+ (NSApplication *)sharedApplication {
  if (NSApp) return NSApp; NSApp = [[self alloc] init]; NSApp->_policy = first_policy; queue = [[NSMutableArray alloc] init];
  // What goes on at all times goes on while a message waits or the mouse is followed.
  CFRunLoopAddCommonMode(CFRunLoopGetMain(), (CFStringRef)NSModalPanelRunLoopMode); CFRunLoopAddCommonMode(CFRunLoopGetMain(), (CFStringRef)NSEventTrackingRunLoopMode); pulse_start();
  if (display_open(received)) { tell_desktop_look(); CFSocketRef s = CFSocketCreateWithNative(NULL, display_descriptor(), kCFSocketReadCallBack, readable, NULL); CFSocketSetSocketFlags(s, kCFSocketAutomaticallyReenableReadCallBack); CFRunLoopSourceRef r = CFSocketCreateRunLoopSource(NULL, s, 0); CFRunLoopAddSource(CFRunLoopGetMain(), r, kCFRunLoopCommonModes); CFRelease(r); }
  CFRunLoopObserverRef o = CFRunLoopObserverCreate(NULL, kCFRunLoopBeforeWaiting | kCFRunLoopExit, true, 2000000, before_waiting, NULL); CFRunLoopAddObserver(CFRunLoopGetMain(), o, kCFRunLoopCommonModes); CFRelease(o); return NSApp;
}
- (void)_lost { exit(0); } // the desktop has gone
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { NSNotificationCenter *c = [NSNotificationCenter defaultCenter]; NSString *names[] = {NSApplicationWillFinishLaunchingNotification, NSApplicationDidFinishLaunchingNotification, NSApplicationWillTerminateNotification, NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification}; SEL s[] = {@selector(applicationWillFinishLaunching:), @selector(applicationDidFinishLaunching:), @selector(applicationWillTerminate:), @selector(applicationDidBecomeActive:), @selector(applicationDidResignActive:)}; for (int i = 0; i < 5; i++) { if (_delegate) [c removeObserver:_delegate name:names[i] object:self]; if ([d respondsToSelector:s[i]]) [c addObserver:d selector:s[i] name:names[i] object:self]; } _delegate = d; }
- (NSMenu *)mainMenu { return _menu; } - (void)setMainMenu:(NSMenu *)m { [m retain]; [_menu release]; _menu = m; menu_changed(); }
#define KEPT(get, set, field) - (NSMenu *)get { return field; } - (void)set:(NSMenu *)m { [m retain]; [field release]; field = m; }
KEPT(windowsMenu, setWindowsMenu, _windowsMenu) KEPT(servicesMenu, setServicesMenu, _services) KEPT(helpMenu, setHelpMenu, _help) KEPT(dockMenu, setDockMenu, _dock)
// The first menu of the bar is the one of the program anyway.
- (void)setAppleMenu:(NSMenu *)m { }
// A toolkit can explicitly clear the key window during teardown. Do not
// transfer focus to a different window unless the caller names one.
- (void)_setKeyWindow:(NSWindow *)window {
  if (window) [window _key:YES];
  else [self.keyWindow _key:NO];
}
// A panel may take keyboard focus while a document remains the main window.
- (void)_setMainWindow:(NSWindow *)window {
  if (window == _mainWindow || (window && (window->_hiddenByApp || ![window canBecomeMainWindow]))) return;
  NSWindow *old = _mainWindow;
  _mainWindow = window;
  NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
  if (old) [center postNotificationName:NSWindowDidResignMainNotification object:old];
  // A resignation handler may have chosen a different window.
  if (window && window == _mainWindow) [center postNotificationName:NSWindowDidBecomeMainNotification object:window];
}
- (NSWindow *)keyWindow { for (NSWindow *w in open_windows()) if ([w isKeyWindow]) return w; return nil; } - (NSWindow *)mainWindow { return _mainWindow; } - (NSWindow *)modalWindow { return _modal; }
- (NSArray *)windows { return [NSArray arrayWithArray:open_windows()]; } - (NSArray *)orderedWindows { NSMutableArray *a = [NSMutableArray array]; for (NSWindow *w in open_windows()) if ([w isVisible]) [a addObject:w]; return a; } - (NSWindow *)windowWithWindowNumber:(NSInteger)n { for (NSWindow *w in open_windows()) if ([w windowNumber] == n) return w; return nil; }
- (BOOL)isRunning { return _running; } - (BOOL)_isRunningModal { return _modal != nil; } - (BOOL)_isRunningAppModal { return _modal != nil; } - (BOOL)isActive { return _active; } - (NSEvent *)currentEvent { return _current; } - (void)updateWindows { }
- (BOOL)isHidden { return _hidden; }
- (void)hide:(id)s {
  if (_hidden) return;
  _hidden = YES;
  NSWindow *key = self.keyWindow;
  for (NSWindow *w in self.orderedWindows) if (w.canHide) [w _setHiddenByApp:YES];
  NSWindow *main = self.mainWindow;
  if (main && main->_hiddenByApp) {
    _mainBeforeHide = main;
    [self _setMainWindow:nil];
  }
  if (key && key->_hiddenByApp) {
    _keyBeforeHide = key;
    [key _passKey];
  }
}
- (void)unhide:(id)s {
  if (!_hidden) return;
  _hidden = NO;
  NSWindow *key = _keyBeforeHide;
  NSWindow *main = _mainBeforeHide;
  _mainBeforeHide = nil;
  _keyBeforeHide = nil;
  BOOL restoreMain = main && main->_hiddenByApp;
  BOOL restore = key && key->_hiddenByApp;
  for (NSWindow *w in [self.windows reverseObjectEnumerator]) [w _setHiddenByApp:NO];
  if (restore) [key _key:YES makeMain:NO];
  if (restoreMain && main.visible) [self _setMainWindow:main];
}
- (void)activateIgnoringOtherApps:(BOOL)y { } - (BOOL)setActivationPolicy:(NSApplicationActivationPolicy)p { _policy = p; return YES; } - (NSApplicationActivationPolicy)activationPolicy { return _policy; }
- (void)_activate { if (_active) return; _active = YES; [[NSNotificationCenter defaultCenter] postNotificationName:NSApplicationDidBecomeActiveNotification object:self]; }
// As on macOS, the files to open and the end of the launch come with the first
// turn of the event loop, and becoming active is a turn of its own: some programs
// run their own loop within applicationDidFinishLaunching:.
- (void)finishLaunching {
  if (_ready) return; _ready = YES; [[NSNotificationCenter defaultCenter] postNotificationName:NSApplicationWillFinishLaunchingNotification object:self];
  later(^{ [self _launched]; }); later(^{ [self _activate]; });
}
// The documents of the start, and those that the user opens later. An own handler
// of the program comes first, then the newest of the methods that it has.
- (void)_openFiles:(NSArray *)files {
  if ([[NSAppleEventManager sharedAppleEventManager] _openFiles:files]) return;
  if ([_delegate respondsToSelector:@selector(application:openURLs:)]) { NSMutableArray *a = [NSMutableArray array]; for (NSString *f in files) [a addObject:[NSURL fileURLWithPath:f]]; [_delegate application:self openURLs:a]; }
  else if ([_delegate respondsToSelector:@selector(application:openFiles:)]) [_delegate application:self openFiles:files];
  else if ([_delegate respondsToSelector:@selector(application:openFile:)]) for (NSString *f in files) [_delegate application:self openFile:f];
  else [document_controller() _openPaths:files];
}
// Keep interpreter arguments out of the open-documents event. The launcher
// supplies the number of trailing documents, including zero, for script apps.
static NSUInteger firstDocument(NSArray *args) {
  const char *entry = getenv("MXE_SCRIPT_DOCUMENTS");
  if (!entry || !args.count) return 1;
  char *end;
  unsigned long count = strtoul(entry, &end, 10);
  if (end == entry || *end != ':' || end[1] != '/' || count >= args.count) return 1;
  NSString *prefix = [NSString stringWithUTF8String:end + 1];
  // Ignore a marker inherited by an unrelated helper.
  for (NSUInteger i = 1; i < args.count - count; ++i) {
    if ([[args objectAtIndex:i] hasPrefix:prefix]) {
      unsetenv("MXE_SCRIPT_DOCUMENTS");
      return args.count - count;
    }
  }
  return 1;
}
- (void)_launched {
  NSMutableArray *files = [NSMutableArray array];
  NSArray *args = [[NSProcessInfo processInfo] arguments];
  NSUserDefaults *d = [NSUserDefaults standardUserDefaults];
  if (![d objectForKey:@"NSTreatUnknownArgumentsAsOpen"] || [d boolForKey:@"NSTreatUnknownArgumentsAsOpen"]) {
    for (NSUInteger i = firstDocument(args); i < args.count; ++i) {
      NSString *arg = [args objectAtIndex:i];
      if ([arg hasPrefix:@"/"]) [files addObject:arg];
    }
  }
  if ([files count]) [self _openFiles:files];
  else if (![_delegate respondsToSelector:@selector(applicationShouldOpenUntitledFile:)] || [_delegate applicationShouldOpenUntitledFile:self]) { if ([_delegate respondsToSelector:@selector(applicationOpenUntitledFile:)]) [_delegate applicationOpenUntitledFile:self]; else [document_controller() _openPaths:nil]; }
  [[NSNotificationCenter defaultCenter] postNotificationName:NSApplicationDidFinishLaunchingNotification object:self];
}
// `stop:` ends the innermost loop: that of a modal window, or this one. A modal
// session alone is no loop.
static BOOL modal_loop;
- (void)run { BOOL outer = _running, modal = modal_loop; _running = YES; modal_loop = NO; if (getenv("MXE_DEBUG")) fprintf(stderr, "MXE: event loop begins, outer %d\n", outer); @autoreleasepool { [self finishLaunching]; } while (_running) @autoreleasepool { @try { NSEvent *e = [self nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate distantFuture] inMode:NSDefaultRunLoopMode dequeue:YES]; if (e) [self sendEvent:e]; } @catch (NSException *x) { modal_loop = NO; NSLog(@"%@", x); } } _running = outer; modal_loop = modal; if (getenv("MXE_DEBUG")) fprintf(stderr, "MXE: event loop ends, outer %d\n", outer); }
- (void)stop:(id)s { if (getenv("MXE_DEBUG")) fprintf(stderr, "MXE: event stop, modal loop %d, running %d\n", modal_loop, _running); if (modal_loop) { [self stopModal]; return; } _running = NO; [self postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0] atStart:NO]; }
- (void)terminate:(id)s { if (_ending) return; NSDocumentController *documents = document_controller(); if (documents && ![documents _mayQuit]) return; if ([_delegate respondsToSelector:@selector(applicationShouldTerminate:)]) { NSUInteger r = [_delegate applicationShouldTerminate:self]; if (r != NSTerminateNow) { _ending = r == NSTerminateLater; return; } } [self _end]; }
- (void)replyToApplicationShouldTerminate:(BOOL)y { _ending = NO; if (y) [self _end]; }
- (void)_end { _ending = YES; [[NSNotificationCenter defaultCenter] postNotificationName:NSApplicationWillTerminateNotification object:self]; [[NSUserDefaults standardUserDefaults] synchronize]; exit(0); }
// A timer or block may post an event while the loop below waits. The loop only
// returns after a source, so each posted event signals one.
static void nothing(void *i) {}
static CFRunLoopSourceRef posted(void) { static CFRunLoopSourceRef s; static dispatch_once_t once; dispatch_once(&once, ^{ CFRunLoopSourceContext c = {.perform = nothing}; s = CFRunLoopSourceCreate(NULL, 0, &c); }); return s; }
- (NSEvent *)nextEventMatchingMask:(NSEventMask)m untilDate:(NSDate *)d inMode:(NSRunLoopMode)mode dequeue:(BOOL)y {
  CFRunLoopSourceRef any = posted(); if (!CFRunLoopContainsSource(CFRunLoopGetMain(), any, (CFStringRef)mode)) CFRunLoopAddSource(CFRunLoopGetMain(), any, (CFStringRef)mode);
  pulse_waits(m, d ? [d timeIntervalSinceNow] : 0, _running, modal_loop);
  if (!d) d = [NSDate distantPast]; for (BOOL over = NO;;) { for (NSUInteger i = 0; i < [queue count]; i++) { NSEvent *e = [queue objectAtIndex:i]; if ([e isKindOfClass:[Turn class]]) { [[e retain] autorelease]; [queue removeObjectAtIndex:i]; ((Turn *)e)->_run(); [[[self keyWindow] toolbar] validateVisibleItems]; if (_modal && _code != NSModalResponseContinue) return nil; i = (NSUInteger)-1; continue; } if (!(m >> e->_type & 1)) continue; [[e retain] autorelease]; if (y) { [queue removeObjectAtIndex:i]; [_current release]; _current = [e retain]; } return e; }
    if (over) return nil; NSTimeInterval left = [d timeIntervalSinceNow]; CFRunLoopRunResult r = CFRunLoopRunInMode((CFStringRef)mode, fmax(0, fmin(left, 1e9)), true); over = left <= 0; // one more look at the queue, whose events may all be of other kinds
    if (r == kCFRunLoopRunFinished && !over) return nil; if (_code != NSModalResponseContinue && _modal) return nil; }
}
// A turn of a modal session handles what is there when it begins. Qt posts an event
// to wake the wait that follows, also from a block that runs during the turn. If
// the turn took that event as well, the wait would never end.
static NSUInteger session_turns; static NSMutableArray *late;
- (void)discardEventsMatchingMask:(NSEventMask)m beforeEvent:(NSEvent *)last {
  NSUInteger n = last ? [queue indexOfObjectIdenticalTo:last] : NSNotFound;
  for (NSUInteger i = n == NSNotFound ? [queue count] : n; i-- > 0;) { NSEvent *e = [queue objectAtIndex:i]; if (![e isKindOfClass:[Turn class]] && m & 1ull << e->_type) [queue removeObjectAtIndex:i]; }
}
- (void)postEvent:(NSEvent *)e atStart:(BOOL)y { [e retain]; void (^add)(void) = ^{ if (session_turns && e->_type == NSEventTypeApplicationDefined) { if (!late) late = [[NSMutableArray alloc] init]; [late addObject:e]; } [queue insertObject:e atIndex:y ? 0 : [queue count]]; [e release]; CFRunLoopSourceSignal(posted()); }; if ([NSThread isMainThread]) add(); else CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, add); CFRunLoopWakeUp(CFRunLoopGetMain()); }
- (void)sendEvent:(NSEvent *)e { pulse_event(e->_type, [e window], _modal); e = [NSEvent _watched:e]; if (!e) return; NSWindow *w = [[[e window] retain] autorelease]; if (w) [[w->_content retain] autorelease]; if (_modal && w && w != _modal) return; if ([e type] == NSEventTypeKeyDown) { if (may_be_shortcut(w, e) && [w performKeyEquivalent:e]) return; if ([e modifierFlags] & (NSEventModifierFlagCommand | NSEventModifierFlagFunction) && [_menu performKeyEquivalent:e]) return; if (!takes_command(w, e)) [e _control]; } [w sendEvent:e]; }
- (id)targetForAction:(SEL)a { NSWindow *w = [self keyWindow]; for (NSResponder *r = [w firstResponder]; r; r = [r nextResponder]) if ([r respondsToSelector:a]) return r; if ([w respondsToSelector:a]) return w; if ([[w delegate] respondsToSelector:a]) return [w delegate]; id doc = [[w windowController] document]; if ([doc isKindOfClass:[NSDocument class]] && [doc respondsToSelector:a]) return doc; if ([self respondsToSelector:a]) return self; if ([_delegate respondsToSelector:a]) return _delegate; id d = document_controller(); return [d respondsToSelector:a] ? d : nil; }
- (id)targetForAction:(SEL)a to:(id)t from:(id)s { return t ? t : [self targetForAction:a]; }
- (BOOL)sendAction:(SEL)a to:(id)t from:(id)s { if (!a) return NO; if (!t) t = [self targetForAction:a]; if (![t respondsToSelector:a]) return NO; [t performSelector:a withObject:s]; return YES; }
// A program can take the turns of a modal window by itself.
struct _NSModalSession { NSWindow *window, *before; NSModalResponse code; struct _NSModalSession *next; }; static struct _NSModalSession *sessions;
// A window that has the keyboard already, as Qt shows it first: it belongs to the
// modal window before it or to the front window of the program.
static NSWindow *owner_of(NSWindow *w, NSWindow *before) { if (before && before != w && [before isVisible]) return before; for (NSWindow *o in open_windows()) if (o != w && [o isVisible] && ![o isKindOfClass:[NSPanel class]]) return o; return nil; }
// A document that opens meanwhile must not cover the modal window: nobody could
// answer it any more. It waits below, as the windows from before do.
- (void)_modalFirst {
  if (!_modal || ![_modal isVisible] || !_modal->_exists) return;
  for (NSWindow *w in open_windows()) {
    if (w == _modal) return;
    if (![w isVisible] || !w->_exists || !([w styleMask] & NSWindowStyleMaskTitled) || [w level] > 0 || [w worksWhenModal] || w->_parent || [w isKindOfClass:[NSPanel class]]) continue;
    display_words(MESSAGE_MODAL, (uint32_t)[_modal windowNumber], 1, (int)[w windowNumber]); [_modal makeKeyAndOrderFront:nil]; return;
  }
}
static void modal_said(const char *what, NSWindow *w, NSInteger code) { if (getenv("MXE_DEBUG")) NSLog(@"MXE: modal %s %@ %p visible %d, code %ld", what, [w class], w, [w isVisible], (long)code); }
- (NSModalSession)beginModalSessionForWindow:(NSWindow *)w { modal_said("begins", w, 0); NSModalSession m = malloc(sizeof *m); *m = (struct _NSModalSession){[w retain], _modal, _code, sessions}; sessions = m; _modal = w; _code = NSModalResponseContinue; if (![w isVisible]) [w center]; NSWindow *owner = [self keyWindow]; if (!owner || owner == w) owner = owner_of(w, m->before); [w makeKeyAndOrderFront:nil]; if (owner && owner != w && owner->_exists && w->_exists) display_words(MESSAGE_MODAL, (uint32_t)[w windowNumber], 1, (int)[owner windowNumber]); return m; }
- (NSModalResponse)runModalSession:(NSModalSession)m { if (!m || _modal != m->window) return NSModalResponseAbort; BOOL outer = modal_loop; modal_loop = YES; session_turns++;
  while (_code == NSModalResponseContinue) @autoreleasepool {
    NSEvent *e = [self nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSModalPanelRunLoopMode dequeue:NO];
    if (!e || (late && [late indexOfObjectIdenticalTo:e] != NSNotFound)) break;
    e = [self nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSModalPanelRunLoopMode dequeue:YES]; if (e) [self sendEvent:e];
  }
  modal_loop = outer; if (!--session_turns) [late removeAllObjects]; return _code; }
- (void)endModalSession:(NSModalSession)m { if (!m) return; modal_said("ends", m->window, _code); if (_modal == m->window) { _modal = m->before; _code = m->code; } else for (struct _NSModalSession *n = sessions; n; n = n->next) if (n->before == m->window) { n->before = m->before; n->code = m->code; break; } for (struct _NSModalSession **n = &sessions; *n; n = &(*n)->next) if (*n == m) { *n = m->next; break; } [m->window release]; free(m); }
- (NSModalResponse)runModalForWindow:(NSWindow *)w { NSModalSession m = [self beginModalSessionForWindow:w]; BOOL outer = modal_loop; modal_loop = YES; while (_code == NSModalResponseContinue && [w isVisible]) @autoreleasepool { NSEvent *e = [self nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.5] inMode:NSModalPanelRunLoopMode dequeue:YES]; if (e) [self sendEvent:e]; } modal_loop = outer; NSModalResponse r = _code == NSModalResponseContinue ? NSModalResponseAbort : _code; [self endModalSession:m]; return r; }
- (void)stopModalWithCode:(NSModalResponse)c { modal_said("stops", _modal, c); _code = c; CFRunLoopStop(CFRunLoopGetMain()); } - (void)stopModal { [self stopModalWithCode:NSModalResponseStop]; } - (void)abortModal { [self stopModalWithCode:NSModalResponseAbort]; }
- (void)orderFrontStandardAboutPanel:(id)s { NSDictionary *i = [[NSBundle mainBundle] infoDictionary]; NSAlert *a = [[[NSAlert alloc] init] autorelease]; NSString *n = [i objectForKey:@"CFBundleName"], *v = [i objectForKey:@"CFBundleShortVersionString"], *c = [i objectForKey:@"NSHumanReadableCopyright"]; a.messageText = n ? n : [[NSProcessInfo processInfo] processName]; a.informativeText = [NSString stringWithFormat:@"%@%@%@", v ? [@"Version " stringByAppendingString:v] : @"", v && c ? @"\n" : @"", c ? c : @""]; [a runModal]; }
- (void)_menu:(int)n { if (n < 1 || (NSUInteger)n > [_shown count]) return; NSMenuItem *i = [_shown objectAtIndex:(NSUInteger)n - 1]; [i _validate]; if (![i isEnabled]) return; [self sendAction:[i action] to:[i target] from:i]; menu_changed(); }
@end
int NSApplicationMain(int argc, const char *argv[]) { @autoreleasepool { NSString *n = [[[NSBundle mainBundle] infoDictionary] objectForKey:@"NSPrincipalClass"]; Class c = n ? NSClassFromString(n) : Nil; [c ? c : [NSApplication class] sharedApplication]; n = [[[NSBundle mainBundle] infoDictionary] objectForKey:@"NSMainNibFile"]; if ([n length] && ![[NSBundle mainBundle] loadNibNamed:n owner:NSApp topLevelObjects:NULL]) NSLog(@"The interface file %@ could not be loaded.", n);
  n = [[[NSBundle mainBundle] infoDictionary] objectForKey:@"NSMainStoryboardFile"]; if ([n length] && !storyboard_start()) NSLog(@"The storyboard %@ could not be loaded.", n); } [NSApp run]; return 0; }

// ---- Menus
@implementation NSMenuItem { @public NSString *_title, *_key; NSEventModifierFlags _mask; SEL _action; __weak id _target; id _object; NSMenu *_sub, *_menu; NSInteger _tag; NSControlStateValue _state; BOOL _disabled, _hidden, _line; NSMenuItemImageVisibility _imageVisibility; }
+ (NSMenuItem *)separatorItem { NSMenuItem *i = [[[self alloc] init] autorelease]; i->_line = YES; return i; }
- (id)init { return [self initWithTitle:@"" action:NULL keyEquivalent:@""]; }
- (id)initWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k { if ((self = [super init])) { _title = [t copy]; _key = [k copy]; _action = a; _mask = NSEventModifierFlagCommand; } return self; }
- (void)dealloc { [_title release]; [_key release]; [_object release]; if (_sub) _sub.supermenu = nil; [_sub release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z {
  NSMenuItem *i = [[[self class] allocWithZone:z] initWithTitle:_title action:_action keyEquivalent:_key];
  if (!i) return nil;
  i->_mask = _mask; i->_target = _target; i.representedObject = _object; i->_tag = _tag;
  i->_state = _state; i->_disabled = _disabled; i->_hidden = _hidden; i->_line = _line;
  i->_imageVisibility = _imageVisibility;
  NSMenu *m = [_sub copy];
  if (_sub && !m) { [i release]; return nil; }
  if (m || i->_sub) i.submenu = m;
  [m release];
  return i;
}
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_title forKey:@"NSTitle"]; [c encodeObject:_key forKey:@"NSKeyEquiv"]; [c encodeInteger:_tag forKey:@"NSTag"]; }
- (id)initWithCoder:(NSCoder *)c { NSString *k = [c decodeObjectForKey:@"NSKeyEquiv"], *t = [c decodeObjectForKey:@"NSTitle"]; if ((self = [self initWithTitle:t ? t : @"" action:NULL keyEquivalent:k ? k : @""])) { if ([c containsValueForKey:@"NSKeyEquivModMask"]) _mask = (NSEventModifierFlags)[c decodeIntegerForKey:@"NSKeyEquivModMask"]; _tag = [c decodeIntegerForKey:@"NSTag"]; _state = [c decodeIntegerForKey:@"NSState"]; _disabled = [c decodeBoolForKey:@"NSIsDisabled"]; _hidden = [c decodeBoolForKey:@"NSIsHidden"]; _line = [c decodeBoolForKey:@"NSIsSeparator"]; [self setSubmenu:[c decodeObjectForKey:@"NSSubmenu"]]; NSString *n = [c decodeObjectForKey:@"NSAction"]; if (n) _action = NSSelectorFromString(n); _target = [c decodeObjectForKey:@"NSTarget"]; _object = [[c decodeObjectForKey:@"NSRepObject"] retain]; } return self; }
#define ITEM(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; menu_changed(); }
ITEM(NSMenuItemImageVisibility, preferredImageVisibility, setPreferredImageVisibility, _imageVisibility)
ITEM(NSEventModifierFlags, keyEquivalentModifierMask, setKeyEquivalentModifierMask, _mask) ITEM(SEL, action, setAction, _action) ITEM(id, target, setTarget, _target) ITEM(NSInteger, tag, setTag, _tag) ITEM(NSControlStateValue, state, setState, _state)
- (NSString *)title { return _title ? _title : @""; } - (void)setTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; menu_changed(); } - (NSString *)keyEquivalent { return _key ? _key : @""; } - (void)setKeyEquivalent:(NSString *)t { [_key autorelease]; _key = [t copy]; menu_changed(); }
- (id)representedObject { return _object; } - (void)setRepresentedObject:(id)o { [_object autorelease]; _object = [o retain]; } - (NSMenu *)menu { return _menu; } - (void)setMenu:(NSMenu *)m { _menu = m; _sub.supermenu = m; } - (NSMenu *)submenu { return _sub; } - (void)setSubmenu:(NSMenu *)m { [m retain]; if (_sub != m) _sub.supermenu = nil; [_sub release]; _sub = m; m.supermenu = _menu; menu_changed(); } - (BOOL)hasSubmenu { return _sub != nil; }
- (BOOL)isHidden { return _hidden; } - (void)setHidden:(BOOL)y { _hidden = y; menu_changed(); } - (BOOL)isSeparatorItem { return _line; } - (void)setEnabled:(BOOL)y { _disabled = !y; menu_changed(); }
// With automatic enabling the target decides.
- (BOOL)isEnabled { return !_disabled; }
// The state changes when the menu is updated, not when somebody asks for it:
// programs ask while they answer validateMenuItem:.
- (BOOL)_allowed { if (!_action) return NO; id t = _target ? _target : [NSApp targetForAction:_action]; if (![t respondsToSelector:_action]) return NO; if ([t respondsToSelector:@selector(validateMenuItem:)]) return ((BOOL (*)(id, SEL, id))objc_msgSend)(t, @selector(validateMenuItem:), self); if ([t respondsToSelector:@selector(validateUserInterfaceItem:)]) return ((BOOL (*)(id, SEL, id))objc_msgSend)(t, @selector(validateUserInterfaceItem:), self); return YES; }
- (void)_validate { if (_sub || _line || (_menu && !_menu.autoenablesItems)) return; [[self retain] autorelease]; _disabled = ![self _allowed]; }
- (void)setImage:(id)i { } - (id)image { return nil; } - (void)setToolTip:(NSString *)t { } - (void)setAlternate:(BOOL)y { } - (void)setIndentationLevel:(NSInteger)n { }
@end
@implementation NSMenuItem (NSAttributedTitles)
// The menus of the desktop have one look, so only the text counts.
- (NSAttributedString *)attributedTitle { return objc_getAssociatedObject(self, @selector(attributedTitle)); }
- (void)setAttributedTitle:(NSAttributedString *)s { objc_setAssociatedObject(self, @selector(attributedTitle), s, OBJC_ASSOCIATION_COPY); if ([s length]) [self setTitle:[s string]]; }
@end
enum { PopupItemLimit = 501 };
static NSString *popup_label(NSMenuItem *i) {
  NSString *t = [i.title length] ? [i.title stringByReplacingOccurrencesOfString:@"|" withString:@"\u00a6"] : @" ";
  return [NSString stringWithFormat:@"%@%@%@", i.state ? @"\u2713 " : @"", t, i.submenu ? @"  \u203a" : @""];
}

@implementation NSMenu { NSString *_title; NSMutableArray *_items; NSMenu *_super; __weak id _delegate; BOOL _manual, _main; }
@dynamic minimumWidth; // Implemented by the NSToolkit category.
// Toolkits such as SWT turn a menu that exists into one of their own class, which
// has a variable more (`object_setClass`). It needs room behind those of ours.
+ (id)allocWithZone:(NSZone *)z { return NSAllocateObject(self, 2 * sizeof(void *), z); }
- (id)init { return [self initWithTitle:@""]; } - (id)initWithTitle:(NSString *)t { if ((self = [super init])) { _title = [t copy]; _items = [[NSMutableArray alloc] init]; } return self; }
- (void)dealloc { for (NSMenuItem *i in _items) i.menu = nil; [_items release]; [_title release]; [_appearance release]; [super dealloc]; }
- (NSAppearance *)effectiveAppearance { return _appearance ?: [NSAppearance currentDrawingAppearance]; }
// Natural size before scrolling, in logical points. Match the desktop
// ContextMenu padding and row heights without invoking menu delegates.
- (NSSize)size {
  CGFloat width = fmax(0, self.minimumWidth), height = 0;
  NSDictionary *attributes = [NSDictionary dictionaryWithObject:self.font forKey:NSFontAttributeName];
  NSUInteger count = 0;
  for (NSMenuItem *item in self.itemArray) {
    if (item.hidden) continue;
    if (++count > PopupItemLimit) break;
    NSString *label = item.separatorItem ? nil : popup_label(item);
    // The popup protocol also treats a bare hyphen as a divider.
    if (!label || (item.enabled && [label isEqual:@"-"])) {
      height += 9;
      continue;
    }
    height += 28;
    width = fmax(width, ceil([label sizeWithAttributes:attributes].width) + 28);
  }
  return count ? NSMakeSize(fmax(148, width), height + 10) : NSMakeSize(width, 0);
}
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_title forKey:@"NSTitle"]; [c encodeObject:_items forKey:@"NSMenuItems"]; } - (id)initWithCoder:(NSCoder *)c { NSString *t = [c decodeObjectForKey:@"NSTitle"]; if ((self = [self initWithTitle:t ? t : @""])) { _manual = [c decodeBoolForKey:@"NSNoAutoenable"]; for (NSMenuItem *i in [c decodeObjectForKey:@"NSMenuItems"]) if ([i isKindOfClass:[NSMenuItem class]]) [self addItem:i]; _main = [[c decodeObjectForKey:@"NSName"] isEqual:@"_NSMainMenu"]; } return self; } - (BOOL)_isMain { return _main; }
- (id)copyWithZone:(NSZone *)z {
  NSMenu *m = [[[self class] allocWithZone:z] initWithTitle:_title];
  if (!m) return nil;
  // A subclass may have installed its own default items during initialization.
  if ([m->_items count]) [m removeAllItems];
  m->_manual = _manual;
  m.appearance = _appearance;
  for (NSMenuItem *i in _items) {
    NSMenuItem *c = [i copy];
    if (!c) { [m release]; return nil; }
    [m addItem:c];
    [c release];
  }
  return m;
}
- (NSString *)title { return _title; } - (void)setTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; menu_changed(); } - (NSArray *)itemArray { return [NSArray arrayWithArray:_items]; } - (NSInteger)numberOfItems { return (NSInteger)[_items count]; } - (NSMenu *)supermenu { return _super; } - (void)setSupermenu:(NSMenu *)m { _super = m; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (BOOL)autoenablesItems { return !_manual; } - (void)setAutoenablesItems:(BOOL)y { _manual = !y; }
- (void)insertItem:(NSMenuItem *)i atIndex:(NSInteger)n { if (!i || i.menu) [NSException raise:NSInternalInconsistencyException format:@"Item to be inserted into menu already is in another menu"]; [_items insertObject:i atIndex:(NSUInteger)n]; i.menu = self; menu_changed(); } - (void)addItem:(NSMenuItem *)i { [self insertItem:i atIndex:(NSInteger)[_items count]]; }
- (NSMenuItem *)insertItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k atIndex:(NSInteger)n { NSMenuItem *i = [[[NSMenuItem alloc] initWithTitle:t action:a keyEquivalent:k] autorelease]; [self insertItem:i atIndex:n]; return i; } - (NSMenuItem *)addItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k { return [self insertItemWithTitle:t action:a keyEquivalent:k atIndex:(NSInteger)[_items count]]; }
- (void)removeItemAtIndex:(NSInteger)n { ((NSMenuItem *)[_items objectAtIndex:(NSUInteger)n]).menu = nil; [_items removeObjectAtIndex:(NSUInteger)n]; menu_changed(); } - (void)removeItem:(NSMenuItem *)i { NSInteger n = [self indexOfItem:i]; if (n >= 0) [self removeItemAtIndex:n]; } - (void)removeAllItems { while ([_items count]) [self removeItemAtIndex:0]; }
- (NSMenuItem *)itemAtIndex:(NSInteger)n { return [_items objectAtIndex:(NSUInteger)n]; } - (NSInteger)indexOfItemWithRepresentedObject:(id)o { NSInteger n = 0; for (NSMenuItem *i in _items) { id r = [i representedObject]; if (r == o || [r isEqual:o]) return n; n++; } return -1; } - (NSInteger)indexOfItem:(NSMenuItem *)i { NSUInteger n = [_items indexOfObjectIdenticalTo:i]; return n == NSNotFound ? -1 : (NSInteger)n; } - (NSMenuItem *)itemWithTag:(NSInteger)t { for (NSMenuItem *i in _items) if (i.tag == t) return i; return nil; } - (NSMenuItem *)itemWithTitle:(NSString *)t { for (NSMenuItem *i in _items) if ([i.title isEqual:t]) return i; return nil; } - (NSInteger)indexOfItemWithTag:(NSInteger)t { NSMenuItem *i = [self itemWithTag:t]; return i ? [self indexOfItem:i] : -1; } - (NSInteger)indexOfItemWithTitle:(NSString *)t { NSMenuItem *i = [self itemWithTitle:t]; return i ? [self indexOfItem:i] : -1; }
+ (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v { NSWindow *w = [v window] ? [v window] : [e window]; popup_below(m, 0, w, [e locationInWindow]); } + (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v withFont:(NSFont *)f { [self popUpContextMenu:m withEvent:e forView:v]; }
- (BOOL)popUpMenuPositioningItem:(NSMenuItem *)i atLocation:(NSPoint)p inView:(NSView *)v { NSWindow *w = v ? [v window] : [NSApp keyWindow]; NSPoint q = v ? [v convertPoint:p toView:nil] : [w convertPointFromScreen:p]; popup_below(self, 0, w, q); return YES; }
- (void)setSubmenu:(NSMenu *)m forItem:(NSMenuItem *)i { i.submenu = m; } - (void)update { if ([_delegate respondsToSelector:@selector(menuNeedsUpdate:)]) [_delegate performSelector:@selector(menuNeedsUpdate:) withObject:self]; for (NSMenuItem *i in [self itemArray]) [i _validate]; } - (void)itemChanged:(NSMenuItem *)i { menu_changed(); }
- (void)performActionForItemAtIndex:(NSInteger)n { NSMenuItem *i = [self itemAtIndex:n]; [i _validate]; if (!i.enabled) return; [NSApp sendAction:i.action to:i.target from:i]; }
- (BOOL)performKeyEquivalent:(NSEvent *)e {
  NSString *k = [e charactersIgnoringModifiers]; if (![k length]) return NO; NSEventModifierFlags all = NSEventModifierFlagCommand | NSEventModifierFlagOption | NSEventModifierFlagShift | NSEventModifierFlagControl, f = [e modifierFlags] & all; for (NSMenuItem *i in [NSArray arrayWithArray:[self itemArray]]) { if (i.submenu) { if ([i.submenu performKeyEquivalent:e]) return YES; continue; } NSString *q = i.keyEquivalent; if (![q length] || ![[q lowercaseString] isEqual:[k lowercaseString]]) continue; NSEventModifierFlags m = i.keyEquivalentModifierMask & all; if (![q isEqual:[q lowercaseString]]) m |= NSEventModifierFlagShift; if (m != f || i.hidden) continue; [i _validate]; if (!i.enabled) continue; [NSApp sendAction:i.action to:i.target from:i]; menu_changed(); return YES; } return NO;
}
@end
// The menu bar of the desktop: magic number, menus, items. It has no menus
// inside of menus yet, their items stand indented below their title.
static void number(NSMutableData *d, uint32_t n) { [d appendBytes:&n length:4]; }
static void label(NSMutableData *d, NSString *s) { while (strlen([s UTF8String]) > 500) s = [s substringToIndex:[s rangeOfComposedCharacterSequenceAtIndex:[s length] - 1].location]; const char *t = [s UTF8String]; size_t n = strlen(t); number(d, (uint32_t)n); [d appendBytes:t length:n]; [d increaseLengthBy:(4 - n % 4) % 4]; }
static NSString *keys(NSMenuItem *i) { NSString *k = i.keyEquivalent; if (![k length]) return @""; unichar c = [k characterAtIndex:0]; NSEventModifierFlags m = i.keyEquivalentModifierMask; NSMutableString *s = [NSMutableString stringWithString:@"\t"]; if (m & (NSEventModifierFlagCommand | NSEventModifierFlagControl)) [s appendString:@"Ctrl+"]; if (m & NSEventModifierFlagOption) [s appendString:@"Alt+"]; if (m & NSEventModifierFlagShift || ![k isEqual:[k lowercaseString]]) [s appendString:@"Shift+"]; [s appendString:c == '\r' ? @"Enter" : c == 0x7f || c == 8 ? @"Backspace" : c == 27 ? @"Esc" : c == '\t' ? @"Tab" : c == ' ' ? @"Space" : c == NSUpArrowFunctionKey ? @"Up" : c == NSDownArrowFunctionKey ? @"Down" : c == NSLeftArrowFunctionKey ? @"Left" : c == NSRightArrowFunctionKey ? @"Right" : c >= NSF1FunctionKey && c < NSF1FunctionKey + 12 ? [NSString stringWithFormat:@"F%d", c - NSF1FunctionKey + 1] : c >= 0xF700 && c < 0xF900 ? @"" : [k uppercaseString]]; return s; }
static BOOL telling; static uint32_t in_menu; // items of the menu so far; the desktop takes 512
static uint32_t items(NSMutableData *d, NSMenu *m, NSMutableArray *shown, uint32_t level) { uint32_t n = 0; BOOL line = NO; // only between items
  id t = [[m.delegate retain] autorelease]; if (telling && [t respondsToSelector:@selector(menuWillOpen:)]) [t performSelector:@selector(menuWillOpen:) withObject:m]; [m update]; for (NSMenuItem *i in [m itemArray]) { if (i.hidden || [d length] > 60000 || in_menu >= 500) continue; if (i.separatorItem) { line = n > 0; continue; } if (line) { number(d, 0); number(d, 2 | level << 8); label(d, @""); n++; in_menu++; line = NO; } in_menu++; [shown addObject:i]; number(d, (uint32_t)[shown count]); number(d, (!i.enabled ? 1 : 0) | (i.state ? 4 : 0) | (i.submenu ? 8 : 0) | level << 8 | ([shown count] == 1 ? 0x10 : 0)); label(d, [NSString stringWithFormat:@"%@%@", i.title, keys(i)]); n++; if (i.submenu && level < 15) n += items(d, i.submenu, shown, level + 1); } if (telling && [t respondsToSelector:@selector(menuDidClose:)]) [t performSelector:@selector(menuDidClose:) withObject:m]; return n; }
// A menu under the pointer. It is asked for its items when it opens. An item
// with a menu of its own opens that one in the same place.
static NSMutableArray *offered; static NSMenu *popped; static struct { NSInteger window; int x, y; } opened;
static void popup_items(NSMutableString *s, NSMenu *m, int skip) { [m update]; for (NSMenuItem *i in [m itemArray]) { if (skip-- > 0 || i.hidden || [offered count] >= PopupItemLimit) continue; [offered addObject:i]; if ([s length]) [s appendString:@"|"]; if (i.separatorItem) { [s appendString:@"-"]; continue; } if (!i.submenu && !i.enabled) [s appendString:@"\x1d"]; [s appendString:popup_label(i)]; } }
void popup_menu(NSMenu *m, int skip, NSWindow *w, int x, int y) {
  if (!m || !w) return; opened.window = [w windowNumber]; opened.x = x; opened.y = y; id d = [[m.delegate retain] autorelease]; [popped autorelease]; popped = [m retain]; [offered release]; offered = [[NSMutableArray alloc] init]; if ([d respondsToSelector:@selector(menuWillOpen:)]) [d performSelector:@selector(menuWillOpen:) withObject:m]; NSMutableString *s = [NSMutableString string]; asking = YES; popup_items(s, m, skip); asking = NO; if (![offered count]) return;
  NSMutableData *b = [NSMutableData data]; number(b, (uint32_t)x); number(b, (uint32_t)y); const char *t = [s UTF8String]; [b appendBytes:t length:strlen(t)]; display_send(22, (uint32_t)[w windowNumber], [b bytes], [b length]);
}
void popup_below(NSMenu *m, int skip, NSWindow *w, NSPoint p) { popup_menu(m, skip, w, (int)fmax(0, p.x), (int)fmax(0, [[w contentView] frame].size.height + w->_top - p.y)); }
static void popup_used(int n) { if (!n && ![offered count]) return; NSMenu *m = [[popped retain] autorelease]; NSMenuItem *i = n > 0 && (NSUInteger)n <= [offered count] ? [[[offered objectAtIndex:(NSUInteger)n - 1] retain] autorelease] : nil; if ([m.delegate respondsToSelector:@selector(menuDidClose:)]) [m.delegate performSelector:@selector(menuDidClose:) withObject:m]; if (i.submenu) { popup_menu(i.submenu, 0, [NSApp windowWithWindowNumber:opened.window], opened.x, opened.y); return; } [offered release]; offered = nil; if (i && !i.separatorItem && i.enabled) { [NSApp sendAction:i.action to:i.target from:i]; menu_changed(); } }
// As on macOS the program waits until the menu is gone. Clicks and keys belong to the menu.
static void track_popup(NSMenu *m, NSWindow *w, NSPoint p) {
  popup_below(m, 0, w, p);
  while (display.online && [offered count] && [w isVisible]) @autoreleasepool {
    NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:0.05] inMode:NSEventTrackingRunLoopMode dequeue:YES];
    if (!e) continue;
    const NSEventType t = [e type];
    // The window gets no click while the menu is there, so it is gone.
    if (t == NSEventTypeLeftMouseDown || t == NSEventTypeRightMouseDown) { popup_used(0); [NSApp postEvent:e atStart:YES]; }
    else if (t != NSEventTypeKeyDown && t != NSEventTypeKeyUp && !((1ull << t) & (NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp | NSEventMaskLeftMouseDragged | NSEventMaskMouseMoved | NSEventMaskScrollWheel))) [NSApp sendEvent:e];
  }
}
void popup_wait(NSMenu *m, NSWindow *w, NSPoint p) {
  // A nested menu in the same window shares the outer focus change.
  for (PopupFocus *outer = tracking; outer; outer = outer->previous) {
    if (outer->owner == w) { track_popup(m, w, p); return; }
  }
  PopupFocus focus = { [w retain], NO, tracking };
  tracking = &focus;
  @try {
    track_popup(m, w, p);
  } @finally {
    tracking = focus.previous;
    [w autorelease];
    // An outside click may have moved focus elsewhere for good.
    if (focus.lost) [w _key:NO];
  }
}
static void send_menu(BOOL always) {
  // While its interface is loaded, a program may show a question. Its menus are not ready then.
  if (nibs_loading) return;
  static NSData *last;
  NSMenu *m = [NSApp mainMenu]; if (!m) return; NSMutableData *d = [NSMutableData data]; NSMutableArray *shown = [NSMutableArray array]; asking = YES; telling = !always && opening; if (!always) opening = NO; number(d, 0x4D454E55); number(d, 0); uint32_t n = 0; for (NSMenuItem *i in [m itemArray]) { if (!i.submenu || i.hidden) continue; NSString *t = [i.submenu.title length] ? i.submenu.title : i.title; if (!n) { NSString *own = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleName"]; t = [own isKindOfClass:[NSString class]] && [own length] ? own : [t length] ? t : [[NSProcessInfo processInfo] processName]; } label(d, t); NSUInteger at = [d length]; number(d, 0); in_menu = 0; uint32_t k = items(d, i.submenu, shown, 0); [d replaceBytesInRange:NSMakeRange(at, 4) withBytes:&k]; n++; } [d replaceBytesInRange:NSMakeRange(4, 4) withBytes:&n]; asking = telling = NO;
  NSApplication *a = NSApp; [a->_shown release]; a->_shown = [shown retain]; if (!always && [d isEqualToData:last]) return; [last release]; last = [d copy]; for (NSWindow *w in open_windows()) if (w->_exists && [w canBecomeKeyWindow]) display_send(MESSAGE_MENU, (uint32_t)[w windowNumber], [d bytes], [d length]);
}

// ---- Clipboard
NSInteger clipboard_changes; NSString *clipboard_arrived(void) { NSString *s = [copied autorelease]; copied = nil; return s; }
BOOL NSApplicationLoad(void) { return [NSApplication sharedApplication] != nil; }
