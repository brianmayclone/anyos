// Events of AppKit and those of CoreGraphics.
#import <AppKit/AppKit.h>
#include <CoreGraphics/CGEvent.h>
#include <dlfcn.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
// An error goes from a view over its window to the application, and each may change it.
@interface NSResponder (Errors)
- (BOOL)presentError:(NSError *)e;
- (void)presentError:(NSError *)e modalForWindow:(NSWindow *)w delegate:(id)d didPresentSelector:(SEL)s contextInfo:(void *)x;
@end
@interface Pane : NSView @end
@implementation Pane
- (NSError *)willPresentError:(NSError *)e { return [NSError errorWithDomain:e.domain code:e.code + 1 userInfo:nil]; }
@end
@interface Judge : NSObject <NSApplicationDelegate> { @public NSInteger seen, told; } @end
@implementation Judge
- (NSError *)application:(NSApplication *)a willPresentError:(NSError *)e { seen = e.code; return [NSError errorWithDomain:NSCocoaErrorDomain code:3072 userInfo:nil]; }
- (void)presented:(BOOL)y context:(void *)x { told = y ? -1 : *(int *)x; }
@end
static void errors(void) {
    Judge *j = [Judge new]; NSApp.delegate = j; Pane *p = [[Pane alloc] initWithFrame:NSMakeRect(0, 0, 10, 10)]; NSError *e = [NSError errorWithDomain:@"test" code:7 userInfo:nil]; int number = 5;
    CHECK(![p presentError:e] && j->seen == 8); j->seen = 0;
    [p presentError:e modalForWindow:nil delegate:j didPresentSelector:@selector(presented:context:) contextInfo:&number]; CHECK(j->seen == 8 && j->told == 5);
    NSApp.delegate = nil;
}
// GTK programs run their own loop within applicationDidFinishLaunching: and only
// take clicks once the program is active. The launch ends with the first turn.
@interface Looper : NSObject <NSApplicationDelegate> { @public BOOL before, within; int told; } @end
@implementation Looper
- (void)applicationDidFinishLaunching:(NSNotification *)n { before = NSApp.isActive; [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:NSDate.distantPast inMode:NSDefaultRunLoopMode dequeue:YES]; within = NSApp.isActive; }
- (void)applicationDidBecomeActive:(NSNotification *)n { told++; }
@end
static void launch(void) { Looper *l = [Looper new]; NSApp.delegate = l; l->before = YES; [NSApp finishLaunching]; CHECK(l->before && !l->told);
    [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:NSDate.distantPast inMode:NSDefaultRunLoopMode dequeue:YES]; CHECK(!l->before && l->within && l->told == 1); NSApp.delegate = nil; }
// Programs may give up their delegates and targets: the references become empty.
static void gone(void) {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 50, 50) styleMask:0 backing:NSBackingStoreBuffered defer:YES]; w.releasedWhenClosed = NO; NSButton *b = [NSButton new]; NSTableView *t = [NSTableView new]; NSMenuItem *i = [NSMenuItem new];
    @autoreleasepool { id l = [Looper new]; NSApp.delegate = l; w.delegate = l; b.target = l; t.delegate = l; t.dataSource = l; i.target = l; CHECK(NSApp.delegate == l && w.delegate == l && b.target == l && t.delegate == l && t.dataSource == l && i.target == l); }
    CHECK(!NSApp.delegate && !w.delegate && !b.target && !t.delegate && !t.dataSource && !i.target);
}
static void zoom(void) {
    NSRect small = NSMakeRect(100, 100, 300, 200); NSWindow *w = [[NSWindow alloc] initWithContentRect:small styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:YES]; w.releasedWhenClosed = NO; small = w.frame;
    CHECK(!w.isZoomed); [w zoom:nil]; CHECK(w.isZoomed && NSEqualRects(w.frame, NSScreen.mainScreen.visibleFrame)); [w zoom:nil]; CHECK(!w.isZoomed && NSEqualRects(w.frame, small));
}
// A browser asks an event for its window when the page has answered, and the window may be gone by then.
static void outlived(void) {
    NSEvent *key, *click; __weak NSWindow *seen; NSInteger number;
    @autoreleasepool {
        NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 50, 50) styleMask:0 backing:NSBackingStoreBuffered defer:YES]; w.releasedWhenClosed = NO; [w orderFront:nil]; seen = w; number = w.windowNumber;
        key = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:1 windowNumber:number context:nil characters:@"q" charactersIgnoringModifiers:@"q" isARepeat:NO keyCode:12];
        click = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:NSMakePoint(5, 5) modifierFlags:0 timestamp:1 windowNumber:number context:nil eventNumber:0 clickCount:1 pressure:1];
        CHECK(number > 0 && key.window == w && click.window == w); [w close];
    }
    CHECK(!seen && !key.window && !click.window && key.windowNumber == number); [NSApp sendEvent:key]; [NSApp sendEvent:click]; CHECK(click.CGEvent != NULL);
}
// Before the first deferred post, events already waiting must reach the modal window.
@interface EventPanel : NSPanel
@property (strong) NSEvent *received;
@end
@implementation EventPanel
- (void)sendEvent:(NSEvent *)event {
    if (event.type == NSEventTypeKeyDown || event.type == NSEventTypeApplicationDefined) self.received = event;
    else [super sendEvent:event];
}
@end
static void waitingEvents(void) {
    EventPanel *panel = [[EventPanel alloc] initWithContentRect:NSMakeRect(0, 0, 90, 90) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    panel.releasedWhenClosed = NO;
    [panel orderFront:nil];
    NSEvent *key = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil characters:@"q" charactersIgnoringModifiers:@"q" isARepeat:NO keyCode:12];
    NSEvent *app = [NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:1 windowNumber:panel.windowNumber context:nil subtype:6 data1:0 data2:0];
    for (NSEvent *event in @[key, app]) {
        panel.received = nil;
        [NSApp postEvent:event atStart:YES];
        NSModalSession session = [NSApp beginModalSessionForWindow:panel];
        CHECK([NSApp runModalSession:session] == NSModalResponseContinue);
        CHECK(panel.received == event);
        [NSApp endModalSession:session];
    }
    [panel close];
}
int main(void) { @autoreleasepool {
    [NSApplication sharedApplication]; errors(); launch(); gone(); zoom(); outlived();
    NSEvent *e = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagShift timestamp:12.5 windowNumber:0 context:nil characters:@"\u00c4" charactersIgnoringModifiers:@"\u00c4" isARepeat:YES keyCode:39];
    CGEventRef c = e.CGEvent; UniChar text[4]; unsigned long n = 0; CGEventKeyboardGetUnicodeString(c, 4, &n, text);
    CHECK(CFGetTypeID(c) == CGEventGetTypeID() && CGEventGetType(c) == kCGEventKeyDown && CGEventGetFlags(c) == kCGEventFlagMaskShift && CGEventGetTimestamp(c) == 12500000000);
    CHECK(n == 1 && text[0] == 0xc4 && CGEventGetIntegerValueField(c, kCGKeyboardEventKeycode) == 39 && CGEventGetIntegerValueField(c, kCGKeyboardEventAutorepeat) == 1);
    NSEvent *back = [NSEvent eventWithCGEvent:c]; CHECK(back.type == e.type && back.keyCode == 39 && [back.characters isEqual:@"\u00c4"] && back.isARepeat);
    CGEventRef copy = CGEventCreateCopy(c); CGEventSetFlags(copy, kCGEventFlagMaskCommand); CHECK(CGEventGetFlags(c) == kCGEventFlagMaskShift && CGEventGetFlags(copy) == kCGEventFlagMaskCommand); CFRelease(copy);
    CGEventRef key = CGEventCreateKeyboardEvent(NULL, 36, true); CHECK([[NSEvent eventWithCGEvent:key].characters isEqual:@"\r"]); CFRelease(key);
    key = CGEventCreateKeyboardEvent(NULL, 126, false); back = [NSEvent eventWithCGEvent:key]; CHECK(back.type == NSEventTypeKeyUp && [back.characters characterAtIndex:0] == NSUpArrowFunctionKey); CFRelease(key);
    key = CGEventCreateKeyboardEvent(NULL, 49, true); CGEventSetFlags(key, kCGEventFlagMaskCommand); back = [NSEvent eventWithCGEvent:key]; CHECK(back.modifierFlags & NSEventModifierFlagCommand && back.characters); CFRelease(key);
    CGEventRef mouse = CGEventCreateMouseEvent(NULL, kCGEventLeftMouseDown, CGPointMake(30, 40), 0); CGEventSetIntegerValueField(mouse, kCGMouseEventClickState, 2); back = [NSEvent eventWithCGEvent:mouse];
    CHECK(back.type == NSEventTypeLeftMouseDown && back.clickCount == 2 && back.locationInWindow.x == 30); CGPoint p = CGEventGetLocation(back.CGEvent); CHECK(p.x == 30 && p.y == 40); CFRelease(mouse);
    CHECK(![NSEvent eventWithCGEvent:NULL] && CGEventGetFlags(NULL) == 0);
    waitingEvents();
    // A turn of a modal session leaves the event that a block posts to end the next wait.
    NSPanel *asks = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 90, 90) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; NSModalSession turn = [NSApp beginModalSessionForWindow:asks];
    dispatch_async(dispatch_get_main_queue(), ^{ [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:7 data1:0 data2:0] atStart:NO]; });
    CHECK([NSApp runModalSession:turn] == NSModalResponseContinue);
    NSEvent *(^next)(double, BOOL) = ^(double s, BOOL take) { return [NSApp nextEventMatchingMask:(1ull << NSEventTypeApplicationDefined) untilDate:[NSDate dateWithTimeIntervalSinceNow:s] inMode:NSModalPanelRunLoopMode dequeue:take]; };
    CHECK(next(2, NO).subtype == 7); [NSApp runModalSession:turn]; CHECK(!next(0, YES)); [NSApp endModalSession:turn];
    // Keys that are held, as Carbon tells them.
    void (*hold)(unsigned, bool) = dlsym(RTLD_DEFAULT, "MXEHoldKey"), (*flags)(uint64_t) = dlsym(RTLD_DEFAULT, "MXEHoldModifiers"), (*release)(void) = dlsym(RTLD_DEFAULT, "MXEReleaseKeys");
    void (*keys)(uint8_t *) = dlsym(dlopen("/System/Library/Frameworks/Carbon.framework/Carbon", RTLD_LAZY), "GetKeys"); uint8_t down[16];
    hold(49, true); flags(NSEventModifierFlagShift); keys(down); CHECK(down[6] == 2 && down[7] == 1); hold(49, false); keys(down); CHECK(down[6] == 0 && down[7] == 1); release(); keys(down); CHECK(down[7] == 0);
    printf("events: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
