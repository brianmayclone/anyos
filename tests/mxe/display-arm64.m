// The guest test validates logical and physical sizes against QEMU and compositor logs.
#import <AppKit/AppKit.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSScreen *screen = NSScreen.mainScreen;
        NSRect visible = screen.visibleFrame;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, 180)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        [window center];
        [window makeKeyAndOrderFront:nil];
        [window display];
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:2.0]];
        printf("MXE screen %.0fx%.0f usable %.0fx%.0f scale %.2f window %.2f\n",
            NSWidth(screen.frame), NSHeight(screen.frame), NSWidth(visible), NSHeight(visible),
            screen.backingScaleFactor, window.backingScaleFactor);
        if (!window.visible || window.backingScaleFactor != screen.backingScaleFactor ||
            !NSContainsRect(screen.frame, visible) || !NSContainsRect(visible, window.frame) ||
            !NSEqualSizes(window.contentView.bounds.size, NSMakeSize(300, 180))) return 180;
        [window close];
        puts("PASS display");
        return 0;
    }
}
