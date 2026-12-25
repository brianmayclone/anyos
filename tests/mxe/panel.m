// File dialogs. Without arguments: checks that need no desktop. With "window":
// buttons that open them, used by tests/compat/mxe_panel.py.
#import <AppKit/AppKit.h>
#include <stdio.h>
#include <stdlib.h>

#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
@interface NSSavePanel (Private)
- (NSArray *)_extensions; - (uint32_t)_wishes;
@end

@interface Opener : NSObject { @public NSString *folder; NSWindow *window; int turns; }
@end
@implementation Opener
- (void)tell:(NSString *)what panel:(NSSavePanel *)p code:(NSModalResponse)r { NSArray *u = r != NSModalResponseOK ? @[] : [p isKindOfClass:NSOpenPanel.class] ? ((NSOpenPanel *)p).URLs : @[p.URL]; printf("%s %ld: %s.\n", what.UTF8String, (long)r, [[u valueForKey:@"lastPathComponent"] componentsJoinedByString:@" "].UTF8String); fflush(stdout); }
- (void)open:(id)s { NSOpenPanel *p = NSOpenPanel.openPanel; p.directoryURL = [NSURL fileURLWithPath:folder]; p.allowsMultipleSelection = YES; p.allowedFileTypes = @[@"public.png"]; p.message = @"Take some pictures"; p.prompt = @"Take"; [self tell:@"open" panel:p code:[p runModal]]; }
- (void)folder:(id)s { NSOpenPanel *p = NSOpenPanel.openPanel; p.directoryURL = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:@"in"]]; p.canChooseFiles = NO; p.canChooseDirectories = YES; [p beginSheetModalForWindow:window completionHandler:^(NSModalResponse r) { [self tell:@"folder" panel:p code:r]; }]; }
- (void)save:(id)s { NSSavePanel *p = NSSavePanel.savePanel; p.directoryURL = [NSURL fileURLWithPath:folder]; p.allowedFileTypes = @[@"png"]; p.nameFieldStringValue = @"a"; [self tell:@"save" panel:p code:[p runModal]]; }
- (void)close:(id)s { NSOpenPanel *p = NSOpenPanel.openPanel; turns = 0; NSTimer *t = [NSTimer scheduledTimerWithTimeInterval:.1 repeats:YES block:^(NSTimer *x) { if (++self->turns < 25) return; [x invalidate]; printf("closed by the program after %d turns\n", self->turns); [p cancel:nil]; }]; (void)t; [p beginSheetModalForWindow:window completionHandler:^(NSModalResponse r) { [self tell:@"sheet" panel:p code:r]; }]; }
@end

// A program that places a dialog reads the frame when it hears of the new size.
static void grown(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 200, 300, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
  w.releasedWhenClosed = NO; const CGFloat top = NSMaxY(w.frame); __block int heard = 0; __block CGFloat seen = 0;
  id o = [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowDidResizeNotification object:w queue:nil usingBlock:^(NSNotification *n) { heard++; seen = NSMaxY([n.object frame]); }];
  [w setContentSize:NSMakeSize(300, 160)]; CHECK(heard == 1 && seen == top && w.frame.origin.y == 140);
  [[NSNotificationCenter defaultCenter] removeObserver:o]; [w close];
}

int main(int argc, char **argv) { @autoreleasepool {
  if (argc > 1) {
    // A program may replace itself after its first window. The new one gets a connection too.
    if (argc == 2) {
      [NSApplication sharedApplication]; NSWindow *first = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 290, 200, 80) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; first.releasedWhenClosed = NO; [first makeKeyAndOrderFront:nil]; [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.5]];
      execv(NSBundle.mainBundle.executablePath.fileSystemRepresentation, (char *[]){argv[0], argv[1], "again", NULL}); perror("execv"); return 1;
    }
    [NSApplication sharedApplication]; Opener *o = [Opener new]; o->folder = [NSTemporaryDirectory() stringByAppendingPathComponent:@"panel"]; NSFileManager *f = NSFileManager.defaultManager; [f createDirectoryAtPath:[o->folder stringByAppendingPathComponent:@"in"] withIntermediateDirectories:YES attributes:nil error:NULL]; for (NSString *n in @[@"a.png", @"b.PNG", @"c.txt", @".d.png"]) [[NSData dataWithBytes:"x" length:1] writeToFile:[o->folder stringByAppendingPathComponent:n] atomically:NO];
    NSWindow *w = o->window = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 290, 420, 120) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; w.title = @"Files"; w.releasedWhenClosed = NO; NSString *titles[] = {@"Open", @"Folder", @"Save", @"Close"}; SEL what[] = {@selector(open:), @selector(folder:), @selector(save:), @selector(close:)};
    for (int i = 0; i < 4; i++) { NSButton *b = [NSButton buttonWithTitle:titles[i] target:o action:what[i]]; b.frame = NSMakeRect(15 + 100 * i, 16, 90, 28); [w.contentView addSubview:b]; } [w makeKeyAndOrderFront:nil]; printf("panels ready\n"); fflush(stdout); [NSApp run]; return 0;
  }
  // The first window connects to the desktop. These checks need none, also if there is one.
  unsetenv("MXE_DISPLAY");
  NSOpenPanel *p = NSOpenPanel.openPanel; CHECK(p.canChooseFiles && !p.canChooseDirectories && !p.allowsMultipleSelection && p.URLs.count == 0 && !p.URL && p.resolvesAliases && p.canCreateDirectories && [p.prompt isEqual:@""]); CHECK(p._wishes == 1); p.canChooseDirectories = p.allowsMultipleSelection = YES; CHECK(p._wishes == 7); p.canChooseFiles = NO; CHECK(p._wishes == 6);
  CHECK(p._extensions.count == 0); p.allowedFileTypes = @[@"org.bittorrent.torrent", @"torrent", @"public.jpeg", @".x", @"public.unknown"]; CHECK([p._extensions isEqual:(@[@"torrent", @"jpg", @"jpeg", @"x"])]); p.allowedFileTypes = nil; CHECK(!p.allowedFileTypes && p._extensions.count == 0);
  NSSavePanel *s = NSSavePanel.savePanel; CHECK(s._wishes == 9 && ![s isKindOfClass:NSOpenPanel.class]); s.nameFieldStringValue = @"a"; s.requiredFileType = @"png"; CHECK([s._extensions isEqual:@[@"png"]] && [s.requiredFileType isEqual:@"png"] && [s.nameFieldStringValue isEqual:@"a"]); s.allowsOtherFileTypes = YES; CHECK(s._extensions.count == 0);
  // Nobody can answer without a desktop.
  [NSApplication sharedApplication];
  // Qt asks every window while a dialog is open, and shows the dialog before it makes it modal.
  @autoreleasepool {
    NSWindow *main = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES]; NSPanel *ask = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 100, 50) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES], *more = [[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, 50, 50) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
    main.releasedWhenClosed = ask.releasedWhenClosed = more.releasedWhenClosed = NO; CHECK(!main.worksWhenModal && !ask.worksWhenModal); ask.worksWhenModal = YES; CHECK(ask.worksWhenModal);
    NSModalSession a = [NSApp beginModalSessionForWindow:ask]; CHECK(NSApp.modalWindow == ask); NSModalSession b = [NSApp beginModalSessionForWindow:more]; CHECK(NSApp.modalWindow == more); [NSApp endModalSession:b]; CHECK(NSApp.modalWindow == ask); [NSApp endModalSession:a]; CHECK(!NSApp.modalWindow);
  }
  CHECK([s runModal] == NSModalResponseCancel && !s.visible && !s.URL); __block int answers = 0; [p beginWithCompletionHandler:^(NSModalResponse r) { answers += r == NSModalResponseCancel ? 1 : 100; }]; CHECK(p.visible && !answers); [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]]; CHECK(answers == 1 && !p.visible);
  // An event of another kind stays in the queue and must not hold up a question without waiting.
  [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:7 data1:0 data2:0] atStart:NO];
  CHECK(![NSApp nextEventMatchingMask:NSEventMaskKeyDown untilDate:nil inMode:NSDefaultRunLoopMode dequeue:NO]); CHECK(![NSApp nextEventMatchingMask:NSEventMaskKeyDown untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSDefaultRunLoopMode dequeue:YES]);
  CHECK([NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSDefaultRunLoopMode dequeue:YES].subtype == 7);
  // Timers and other threads post events too, while the program waits for one.
  for (int k = 0; k < 2; k++) {
    void (^post)(void) = ^{ [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:8 + k data1:0 data2:0] atStart:YES]; };
    if (k) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_global_queue(0, 0), post); else [NSTimer scheduledTimerWithTimeInterval:.1 repeats:NO block:^(NSTimer *t) { post(); }];
    NSDate *from = [NSDate date]; NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:8] inMode:NSDefaultRunLoopMode dequeue:YES]; CHECK(e.subtype == 8 + k && -from.timeIntervalSinceNow < 6);
  }
  grown();
  printf("panel: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
