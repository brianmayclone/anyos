// AppKit. Without arguments: checks that need no desktop. With "window": a
// small application, used by tests/compat/mxe_appkit.py.
#import <objc/runtime.h>
#import <AppKit/AppKit.h>
#include <dlfcn.h>
#include <malloc/malloc.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("FAILED line %d: %s\n", __LINE__, #c); } } while (0)
#define NEAR(a, b) CHECK(fabs((double)(a) - (double)(b)) < .01)

@interface Flipped : NSView
@end
@implementation Flipped
- (BOOL)isFlipped { return YES; }
@end
@interface Target : NSObject
@property int count; @property (strong) id last;
@end
@implementation Target
- (void)hit:(id)s { self.count++; self.last = s; }
- (BOOL)validateMenuItem:(NSMenuItem *)i { return i.tag != 99; }
@end
@interface Area : NSView
@property NSPoint at; @property int downs, drags, ups;
@end
@implementation Area
- (void)drawRect:(NSRect)r { [[NSColor colorWithSRGBRed:.1 green:.4 blue:.9 alpha:1] setFill]; [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:12 yRadius:12] fill]; [[NSColor whiteColor] setFill]; [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(self.at.x - 8, self.at.y - 8, 16, 16)] fill]; [@"Drawn by the program" drawAtPoint:NSMakePoint(14, 10) withAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:14], NSForegroundColorAttributeName: [NSColor whiteColor]}]; }
- (void)mouseDown:(NSEvent *)e { self.downs++; self.at = [self convertPoint:e.locationInWindow fromView:nil]; self.needsDisplay = YES; printf("area down %.0f %.0f clicks %ld\n", self.at.x, self.at.y, (long)e.clickCount); fflush(stdout); }
@end

static uint32_t pixel(const uint8_t *p, int x, int y) { uint32_t v; memcpy(&v, p + (y * 40 + x) * 4, 4); return v; }
static void geometry(void) {
  NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)]; Flipped *f = [[Flipped alloc] initWithFrame:NSMakeRect(10, 20, 100, 60)]; NSView *in = [[NSView alloc] initWithFrame:NSMakeRect(5, 7, 30, 10)]; [root addSubview:f]; [f addSubview:in];
  NSPoint p = [in convertPoint:NSMakePoint(0, 0) toView:root]; NEAR(p.x, 15); NEAR(p.y, 20 + 60 - 7 - 10); p = [in convertPoint:p fromView:root]; NEAR(p.x, 0); NEAR(p.y, 0);
  NSRect r = [f convertRect:NSMakeRect(0, 0, 10, 10) toView:root]; NEAR(r.origin.x, 10); NEAR(r.origin.y, 70); NEAR(r.size.height, 10);
  CHECK([root hitTest:NSMakePoint(16, 65)] == in); CHECK([root hitTest:NSMakePoint(100, 30)] == f); CHECK([root hitTest:NSMakePoint(190, 90)] == root); CHECK([root hitTest:NSMakePoint(300, 90)] == nil); f.hidden = YES; CHECK([root hitTest:NSMakePoint(16, 65)] == root); CHECK(in.hiddenOrHasHiddenAncestor); f.hidden = NO;
  f.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin; [root setFrameSize:NSMakeSize(300, 150)]; NEAR(f.frame.size.width, 200); NEAR(f.frame.origin.x, 10); NEAR(f.frame.origin.y, 70); NEAR(f.frame.size.height, 60);
  NSView *c = [[NSView alloc] initWithFrame:NSMakeRect(100, 0, 100, 20)]; c.autoresizingMask = NSViewMinXMargin | NSViewMaxXMargin; [root addSubview:c]; [root setFrameSize:NSMakeSize(500, 150)]; NEAR(c.frame.origin.x, 200); NEAR(c.frame.size.width, 100);
  CHECK(in.superview == f && f.nextResponder == root); [in removeFromSuperview]; CHECK(in.superview == nil && f.subviews.count == 0); BOOL raised = NO; [f addSubview:in]; @try { [in addSubview:root]; } @catch (NSException *x) { raised = YES; } CHECK(raised);
  [root setBoundsOrigin:NSMakePoint(50, 0)]; p = [root convertPoint:NSMakePoint(50, 0) toView:nil]; NEAR(p.x, 0);
}
static void drawing(void) {
  uint8_t *b = calloc(40 * 40, 4); CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(b, 40, 40, 8, 160, s, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little); CGColorSpaceRelease(s); [NSGraphicsContext saveGraphicsState]; NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:c flipped:NO];
  [[NSColor redColor] set]; NSRectFill(NSMakeRect(0, 0, 40, 10)); CHECK(pixel(b, 5, 35) == 0xffff0000); CHECK(pixel(b, 5, 5) == 0); [[NSColor greenColor] setFill]; NSBezierPath *p = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(10, 15, 20, 20)]; [p fill]; CHECK(pixel(b, 20, 15) == 0xff00ff00); CHECK(pixel(b, 10, 5) == 0); CHECK([p containsPoint:NSMakePoint(20, 25)]); CHECK(![p containsPoint:NSMakePoint(11, 16)]);
  [NSGraphicsContext saveGraphicsState]; NSRectClip(NSMakeRect(0, 0, 5, 5)); [[NSColor blueColor] setFill]; NSRectFill(NSMakeRect(0, 0, 40, 40)); [NSGraphicsContext restoreGraphicsState]; CHECK(pixel(b, 2, 38) == 0xff0000ff); CHECK(pixel(b, 8, 38) == 0xffff0000);
  NSGradient *g = [[NSGradient alloc] initWithStartingColor:[NSColor blackColor] endingColor:[NSColor whiteColor]]; [g drawInRect:NSMakeRect(0, 0, 40, 40) angle:0]; CHECK((pixel(b, 1, 20) & 255) < 20 && (pixel(b, 38, 20) & 255) > 235);
  memset(b, 0, 6400); [@"M" drawAtPoint:NSMakePoint(2, 2) withAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:30], NSForegroundColorAttributeName: [NSColor redColor]}]; int red = 0, low = 40, high = 0; for (int y = 0; y < 40; y++) for (int x = 0; x < 40; x++) if (pixel(b, x, y) == 0xffff0000) { red++; if (y < low) low = y; if (y > high) high = y; } CHECK(red > 60); CHECK(high - low > 15 && high < 38);
  [NSGraphicsContext restoreGraphicsState]; CHECK(NSGraphicsContext.currentContext == nil); CGContextRelease(c); free(b);
  NSSize one = [@"Text" sizeWithAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:13]}], two = [@"Text\nText" sizeWithAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:13]}]; CHECK(one.width > 20 && one.width < 40); CHECK(two.height > one.height * 1.8 && two.width == one.width);
  NSColor *k = [NSColor colorWithCalibratedHue:1 / 3. saturation:1 brightness:1 alpha:1]; NEAR(k.greenComponent, 1); NEAR(k.redComponent, 0); NEAR(k.hueComponent, 1 / 3.); NEAR([[NSColor blackColor] blendedColorWithFraction:.25 ofColor:[NSColor whiteColor]].redComponent, .25); CHECK([[NSColor labelColor] isEqual:[NSColor labelColor]]); NSData *d = [NSKeyedArchiver archivedDataWithRootObject:k requiringSecureCoding:NO error:NULL]; CHECK(d && [[NSKeyedUnarchiver unarchivedObjectOfClass:[NSColor class] fromData:d error:NULL] greenComponent] > .99);
  NSMutableParagraphStyle *m = [[NSMutableParagraphStyle alloc] init]; m.alignment = NSTextAlignmentRight; m.lineSpacing = 4; m.lineBreakMode = NSLineBreakByTruncatingTail; CHECK(m.alignment == NSTextAlignmentRight && m.lineBreakMode == NSLineBreakByTruncatingTail); NEAR(m.lineSpacing, 4); CHECK([NSParagraphStyle defaultParagraphStyle].lineSpacing == 0); CHECK([[NSFont boldSystemFontOfSize:12].familyName isEqual:@"Inter"]); CHECK([NSFont userFixedPitchFontOfSize:12].fixedPitch);
}
static NSEvent *key(NSString *k, NSEventModifierFlags f) { return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:f timestamp:0 windowNumber:0 context:nil characters:k charactersIgnoringModifiers:k isARepeat:NO keyCode:0]; }
// SWT does this with the menus of the program and keeps a pointer in the new variable.
static void menu_of_a_toolkit(void) {
  Class own = objc_allocateClassPair([NSMenu class], "ToolkitMenu", 0);
  CHECK(class_addIvar(own, "handle", sizeof(void *), 3, "^v")); objc_registerClassPair(own);
  NSMenu *m = [[NSMenu alloc] initWithTitle:@"Room"];
  CHECK(malloc_size((__bridge void *)m) >= class_getInstanceSize(own));
  object_setClass(m, own); CHECK([m.title isEqual:@"Room"] && [m isKindOfClass:[NSMenu class]]);
}
static void rest(void) {
  Target *t = [Target new]; NSMenu *bar = [[NSMenu alloc] initWithTitle:@""], *file = [[NSMenu alloc] initWithTitle:@"File"]; NSMenuItem *top = [bar addItemWithTitle:@"File" action:NULL keyEquivalent:@""]; top.submenu = file; NSMenuItem *o = [file addItemWithTitle:@"Open" action:@selector(hit:) keyEquivalent:@"o"], *n = [file addItemWithTitle:@"No" action:@selector(hit:) keyEquivalent:@"n"], *S = [file addItemWithTitle:@"Save as" action:@selector(hit:) keyEquivalent:@"S"]; o.target = n.target = S.target = t; n.tag = 99; [file addItem:[NSMenuItem separatorItem]];
  CHECK(o.preferredImageVisibility == NSMenuItemImageVisibilityAutomatic);
  o.preferredImageVisibility = NSMenuItemImageVisibilityVisible;
  NSMenuItem *copy = [o copy];
  CHECK(copy.preferredImageVisibility == NSMenuItemImageVisibilityVisible);
  o.preferredImageVisibility = NSMenuItemImageVisibilityHidden;
  CHECK(o.preferredImageVisibility == NSMenuItemImageVisibilityHidden && !o.hidden);
  CHECK(copy.preferredImageVisibility == NSMenuItemImageVisibilityVisible);
  // A submenu knows the menu above it only as long as it hangs there.
  NSMenu *sub = [[NSMenu alloc] initWithTitle:@"Sub"]; __weak NSMenu *gone;
  @autoreleasepool {
    NSMenu *up = [[NSMenu alloc] initWithTitle:@"Up"]; NSMenuItem *holder = [up addItemWithTitle:@"Sub" action:NULL keyEquivalent:@""]; gone = up;
    holder.submenu = sub; CHECK(sub.supermenu == up); holder.submenu = nil; CHECK(!sub.supermenu);
    holder.submenu = sub; [up removeItem:holder]; CHECK(!sub.supermenu); [up addItem:holder]; CHECK(sub.supermenu == up);
  }
  CHECK(!gone && !sub.supermenu);
  CHECK(file.numberOfItems == 4 && file.supermenu == bar); [file update]; CHECK(o.enabled && !n.enabled); CHECK([bar performKeyEquivalent:key(@"o", NSEventModifierFlagCommand)] && t.count == 1 && t.last == o); CHECK(![bar performKeyEquivalent:key(@"n", NSEventModifierFlagCommand)]); CHECK(![bar performKeyEquivalent:key(@"o", 0)]); CHECK([bar performKeyEquivalent:key(@"s", NSEventModifierFlagCommand | NSEventModifierFlagShift)] && t.last == S);
  NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)]; NSButton *a = [NSButton radioButtonWithTitle:@"A" target:t action:@selector(hit:)], *b = [NSButton radioButtonWithTitle:@"B" target:t action:@selector(hit:)]; [v addSubview:a]; [v addSubview:b]; [a performClick:nil]; CHECK(a.state == 1); [b performClick:nil]; CHECK(a.state == 0 && b.state == 1 && t.last == b); NSButton *x = [NSButton checkboxWithTitle:@"X" target:t action:@selector(hit:)]; [x performClick:nil]; CHECK(x.state == 1); [x performClick:nil]; CHECK(x.state == 0); int before = t.count; x.enabled = NO; [x performClick:nil]; CHECK(t.count == before);
  NSTextField *f = [NSTextField textFieldWithString:@"12.5"]; NEAR(f.doubleValue, 12.5); f.integerValue = 7; CHECK([f.stringValue isEqual:@"7"]); CHECK(f.editable && !([NSTextField labelWithString:@"x"].editable)); NSSlider *s = [NSSlider sliderWithValue:20 minValue:0 maxValue:10 target:nil action:NULL]; NEAR(s.doubleValue, 10);
  NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 100, 30) pullsDown:NO]; [p addItemsWithTitles:@[@"One", @"Two", @"Three"]]; CHECK(p.indexOfSelectedItem == 0); [p selectItemWithTitle:@"Three"]; CHECK([p.titleOfSelectedItem isEqual:@"Three"]); [p removeItemAtIndex:2]; CHECK(p.indexOfSelectedItem == 1);
  NSPasteboard *q = [NSPasteboard pasteboardWithName:@"test"]; NSInteger c = [q clearContents]; [q setString:@"häß" forType:NSPasteboardTypeString]; CHECK([[q stringForType:NSPasteboardTypeString] isEqual:@"häß"]); CHECK([q clearContents] > c && ![q stringForType:NSPasteboardTypeString]);
}

@interface Demo : NSObject <NSApplicationDelegate, NSWindowDelegate>
@property (strong) NSWindow *window; @property (strong) NSTextField *field, *label; @property (strong) Area *area;
@end
@implementation Demo
#define SAY(...) do { printf(__VA_ARGS__); putchar('\n'); fflush(stdout); } while (0)
- (void)applicationDidFinishLaunching:(NSNotification *)n {
  NSMenu *bar = [NSMenu new], *app = [[NSMenu alloc] initWithTitle:@"Demo"], *edit = [[NSMenu alloc] initWithTitle:@"Edit"]; [bar addItemWithTitle:@"Demo" action:NULL keyEquivalent:@""].submenu = app; [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit; [app addItemWithTitle:@"Ask" action:@selector(ask:) keyEquivalent:@"k"].target = self; [app addItem:[NSMenuItem separatorItem]]; [app addItemWithTitle:@"Quit" action:@selector(terminate:) keyEquivalent:@"q"]; [edit addItemWithTitle:@"Mark" action:@selector(mark:) keyEquivalent:@"m"].target = self; NSApp.mainMenu = bar;
  self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 460, 300) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO]; NSWindow *w = self.window; w.title = @"AppKit on anyOS"; w.delegate = self; w.releasedWhenClosed = NO; NSView *v = w.contentView;
  self.area = [[Area alloc] initWithFrame:NSMakeRect(20, 180, 420, 100)]; self.area.at = NSMakePoint(200, 60); self.area.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable; [v addSubview:self.area];
  self.field = [NSTextField textFieldWithString:@""]; self.field.placeholderString = @"Name"; self.field.frame = NSMakeRect(20, 130, 200, 30); self.field.delegate = self; self.field.target = self; self.field.action = @selector(entered:); [v addSubview:self.field];
  NSButton *b = [NSButton checkboxWithTitle:@"Check" target:self action:@selector(check:)]; b.frame = NSMakeRect(240, 134, 100, 22); [v addSubview:b]; NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(340, 130, 100, 30) pullsDown:NO]; [p addItemsWithTitles:@[@"One", @"Two", @"Three"]]; p.target = self; p.action = @selector(pick:); [v addSubview:p];
  NSSlider *s = [NSSlider sliderWithValue:2 minValue:0 maxValue:10 target:self action:@selector(slide:)]; s.frame = NSMakeRect(20, 90, 200, 24); [v addSubview:s]; self.label = [NSTextField labelWithString:@"Nothing yet"]; self.label.frame = NSMakeRect(240, 92, 200, 20); [v addSubview:self.label];
  NSButton *g = [NSButton buttonWithTitle:@"Greet" target:self action:@selector(greet:)]; g.frame = NSMakeRect(340, 20, 100, 30); g.autoresizingMask = NSViewMinXMargin; [v addSubview:g]; NSButton *k = [NSButton buttonWithTitle:@"Ask" target:self action:@selector(ask:)]; k.frame = NSMakeRect(230, 20, 100, 30); k.autoresizingMask = NSViewMinXMargin; [v addSubview:k];
  [w center]; [w makeKeyAndOrderFront:nil]; SAY("demo ready");
}
- (void)greet:(id)s { self.label.stringValue = [NSString stringWithFormat:@"Hello %@", self.field.stringValue]; SAY("greet %s", self.label.stringValue.UTF8String); }
- (void)check:(NSButton *)s { SAY("check %ld", (long)s.state); }
- (void)pick:(NSPopUpButton *)s { SAY("pick %s", s.titleOfSelectedItem.UTF8String); }
- (void)slide:(NSSlider *)s { SAY("slide %.1f", s.doubleValue); }
- (void)entered:(id)s { SAY("entered %s", self.field.stringValue.UTF8String); }
- (void)mark:(id)s { SAY("mark"); }
- (void)controlTextDidChange:(NSNotification *)n { SAY("text %s", self.field.stringValue.UTF8String); }
- (void)ask:(id)s { NSAlert *a = [NSAlert new]; a.messageText = @"Keep the changes?"; a.informativeText = @"This text is long enough that it has to be broken into two lines of the message."; [a addButtonWithTitle:@"Keep"]; [a addButtonWithTitle:@"Cancel"]; SAY("answer %ld", (long)[a runModal]); }
- (void)windowDidResize:(NSNotification *)n { SAY("size %.0f %.0f area %.0f", self.window.frame.size.width, self.window.frame.size.height, self.area.frame.size.width); }
- (void)windowDidBecomeKey:(NSNotification *)n { SAY("key"); }
- (BOOL)windowShouldClose:(NSWindow *)w { SAY("should close"); return YES; }
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)a { return YES; }
- (void)applicationWillTerminate:(NSNotification *)n { SAY("goodbye"); }
@end

// Programs with toolkits of their own ask Carbon which character a key has.
// Writes down what the keys mean.
@interface Listener : NSView { @public NSMutableString *heard; } @end
@implementation Listener
- (void)doCommandBySelector:(SEL)s { [heard appendFormat:@"%@ ", NSStringFromSelector(s)]; }
- (void)insertText:(id)t { [heard appendFormat:@"'%@' ", t]; }
@end
static BOOL means(unichar c, NSEventModifierFlags f, NSString *what) {
  Listener *l = [Listener new]; l->heard = [NSMutableString string]; [l interpretKeyEvents:@[key([NSString stringWithCharacters:&c length:1], f)]];
  BOOL same = [l->heard isEqual:what.length ? [what stringByAppendingString:@" "] : what]; if (!same) printf("key %x with %lx: %s\n", c, (unsigned long)f, l->heard.UTF8String); return same;
}
static void commands(void) {
  NSControl *c = [NSTextField textFieldWithString:@""]; BOOL first = c.acceptsFirstResponder; c.refusesFirstResponder = YES; CHECK(first && !c.acceptsFirstResponder && c.refusesFirstResponder);
  enum { S = NSEventModifierFlagShift, C = NSEventModifierFlagControl, O = NSEventModifierFlagOption, M = NSEventModifierFlagCommand };
  CHECK(means(NSUpArrowFunctionKey, 0, @"moveUp:") && means(NSUpArrowFunctionKey, S, @"moveUpAndModifySelection:") && means(NSUpArrowFunctionKey, M, @"moveToBeginningOfDocument:") && means(NSDownArrowFunctionKey, M | S, @"moveToEndOfDocumentAndModifySelection:"));
  CHECK(means(NSLeftArrowFunctionKey, O, @"moveWordLeft:") && means(NSRightArrowFunctionKey, M, @"moveToRightEndOfLine:") && means(NSUpArrowFunctionKey, O | S, @"moveBackwardAndModifySelection: moveToBeginningOfParagraphAndModifySelection:"));
  CHECK(means(0x7f, 0, @"deleteBackward:") && means(0x7f, S, @"deleteBackward:") && means(0x7f, O, @"deleteWordBackward:") && means(0x7f, M, @"deleteToBeginningOfLine:") && means('\t', S, @"insertBacktab:") && means('\r', 0, @"insertNewline:"));
  CHECK(means('a', C, @"moveToBeginningOfParagraph:") && means('k', C, @"deleteToEndOfParagraph:") && means('q', C, @"noop:") && means('A', S, @"'A'") && means('a', 0, @"'a'") && means('a', M, @""));
}
// The views of SWT look for shortcuts themselves: its menus know them only while they are open.
@interface KeyProbe : NSView @property NSEventModifierFlags seen; @end
@implementation KeyProbe
- (BOOL)acceptsFirstResponder { return YES; }
- (void)keyDown:(NSEvent *)e { self.seen = e.modifierFlags; }
@end
@interface SWTKeyProbe : KeyProbe @end
@implementation SWTKeyProbe @end
static NSEventModifierFlags pressed(KeyProbe *v, NSString *k, unsigned short code) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 90, 60) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
  w.releasedWhenClosed = NO; w.contentView = v; CHECK([w makeFirstResponder:v]);
  [NSApp sendEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand timestamp:0 windowNumber:w.windowNumber context:nil characters:k charactersIgnoringModifiers:k isARepeat:NO keyCode:code]];
  [w close]; return v.seen;
}
static void shortcuts_of_a_toolkit(void) {
  CHECK(pressed([KeyProbe new], @"s", 1) == NSEventModifierFlagControl);
  CHECK(pressed([SWTKeyProbe new], @"s", 1) == NSEventModifierFlagCommand);
}
static NSEvent *keyDownWithCode(UInt16 code, NSString *text) {
  return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil characters:text charactersIgnoringModifiers:text isARepeat:NO keyCode:code];
}
static void keyboard(void) {
  void *c = dlopen("/System/Library/Frameworks/Carbon.framework/Carbon", RTLD_NOW); CHECK(c != NULL); if (!c) return;
  CFTypeRef (*current)(void) = dlsym(c, "TISCopyCurrentKeyboardLayoutInputSource"); void *(*get)(CFTypeRef, CFStringRef) = dlsym(c, "TISGetInputSourceProperty"); CFStringRef *data = dlsym(c, "kTISPropertyUnicodeKeyLayoutData"), *name = dlsym(c, "kTISPropertyLocalizedName");
  OSStatus (*translate)(const void *, UInt16, UInt16, UInt32, UInt32, UInt32, UInt32 *, unsigned long, unsigned long *, UniChar *) = dlsym(c, "UCKeyTranslate"); CHECK(current && get && data && name && translate); if (!current || !get || !data || !name || !translate) return;
  CFTypeRef s = current(); CFDataRef d = get(s, *data); NSString *n = (__bridge NSString *)get(s, *name); CHECK(d != NULL); if (!d) return; const void *l = CFDataGetBytePtr(d);
  static UniChar out[4]; static unsigned long count; unichar (^key)(UInt16, UInt32) = ^unichar(UInt16 k, UInt32 m) { UInt32 dead = 0; count = 9; return translate(l, k, 0, m, 40, 1, &dead, 4, &count, out) == 0 && count == 1 && !dead ? out[0] : 0; };
  CHECK(key(0, 0) == 'a' || [n isEqual:@"French"]); CHECK(key(1, 2) == 'S'); CHECK(key(1, 4) == 'S'); CHECK(key(1, 0x10) == ('s' & 31)); CHECK(key(49, 0) == ' '); CHECK(key(36, 0) == 13); CHECK(key(123, 0) == 28); CHECK(key(83, 0) == '1');
  if ([n isEqual:@"German"]) { CHECK(key(16, 0) == 'z' && key(6, 2) == 'Y'); CHECK(key(12, 8) == '@'); CHECK(key(33, 2) == 0xDC); CHECK(key(10, 0) == '<'); } else { CHECK([n length] > 0); CHECK(key(18, 0) == '1' || [n isEqual:@"French"]); CHECK(key(43, 0) == ',' || [n isEqual:@"French"]); CHECK(key(127, 0) == 0 && count == 0); }
  static const struct { NSEventModifierFlags flags; UInt32 carbon; } cases[] = {
    {NSEventModifierFlagShift | NSEventModifierFlagCommand, 3}, {NSEventModifierFlagControl, 0x10},
    {NSEventModifierFlagShift | NSEventModifierFlagOption, 0x0a}, {0, 0}, {NSEventModifierFlagCapsLock, 4}
  };
  for (int i = 0; i < 2; i++) {
    UInt16 code = i ? 3 : 9;
    unichar plain = key(code, 0);
    NSEvent *event = keyDownWithCode(code, [NSString stringWithCharacters:&plain length:1]);
    for (size_t j = 0; j < sizeof cases / sizeof *cases; j++) {
      unichar expected = key(code, cases[j].carbon);
      NSString *actual = [event charactersByApplyingModifiers:cases[j].flags];
      CHECK(expected && actual.length == 1 && [actual characterAtIndex:0] == expected);
    }
  }
  NSEvent *mouse = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSZeroPoint modifierFlags:0
      timestamp:0 windowNumber:0 context:nil eventNumber:0 clickCount:1 pressure:1];
  CHECK(![mouse charactersByApplyingModifiers:0]);
  CHECK([[keyDownWithCode(48, @"\t") charactersByApplyingModifiers:NSEventModifierFlagShift] isEqual:@"\x19"]);
  CHECK([[keyDownWithCode(48, @"\x19") charactersByApplyingModifiers:0] isEqual:@"\t"]);
  NSEvent *unknown = keyDownWithCode(127, @"X");
  CHECK(!key(127, 0) && !count && [[unknown charactersByApplyingModifiers:0] isEqual:@"X"]);
  CFBundleRef b = CFBundleGetBundleWithIdentifier(CFSTR("com.apple.Carbon")); CHECK(b != NULL); if (b) { CHECK(CFBundleGetFunctionPointerForName(b, CFSTR("TISGetInputSourceProperty")) == (void *)get); CHECK(CFBundleGetDataPointerForName(b, CFSTR("kTISPropertyUnicodeKeyLayoutData")) == (void *)data); }
  CHECK(translate(l, 0, 0, 0, 40, 0, NULL, 0, &count, NULL) != 0); CHECK(translate(NULL, 0, 0, 0, 40, 0, NULL, 4, &count, out) != 0); CFRelease(s);
}

// Rust programs ask for protocols by name, so none may be missing because AppKit has no use of its own for it.
static void protocols(void) {
  for (NSString *n in @[@"NSDraggingSource", @"NSDraggingDestination", @"NSWindowDelegate", @"NSApplicationDelegate", @"NSTableViewDataSource", @"NSCopying", @"NSLocking", @"CALayerDelegate"]) { Protocol *p = NSProtocolFromString(n); CHECK(p && [NSStringFromProtocol(p) isEqual:n]); if (!p) SAY("%s", n.UTF8String); }
  Protocol *p = NSProtocolFromString(@"NSTextInputClient"); CHECK(p && protocol_getMethodDescription(p, @selector(insertText:replacementRange:), YES, YES).name != NULL);
}
int main(int argc, const char **argv) { @autoreleasepool {
  if (argc > 1 && !strcmp(argv[1], "window")) { static Demo *d; d = [Demo new]; [NSApplication sharedApplication].delegate = d; [NSApp run]; return 0; }
  [NSApplication sharedApplication]; geometry(); drawing(); rest(); menu_of_a_toolkit(); shortcuts_of_a_toolkit(); keyboard(); commands(); protocols(); printf("%d checks, %d failures\n", checks, failures); return failures != 0;
} }
