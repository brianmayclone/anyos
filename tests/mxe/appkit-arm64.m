// Exits 0 when AppKit can show and close a window. A desktop is optional.
#import <AppKit/AppKit.h>
#include <stdio.h>

int main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app finishLaunching];
        NSWindow *window = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(0, 0, 320, 100)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                        backing:NSBackingStoreBuffered defer:NO];
        if (!app || !window) return 21;
        window.releasedWhenClosed = NO;
        window.title = @"MXE on ARM64";
        NSTextField *label = [NSTextField labelWithString:@"Hello from AppKit on anyOS"];
        label.frame = NSMakeRect(24, 36, 272, 28);
        [window.contentView addSubview:label];
        [window center];
        [window makeKeyAndOrderFront:nil];
        [window display];
        if (!window.visible || label.superview != window.contentView) return 22;

        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:2.0];
        while (window.visible && [end timeIntervalSinceNow] > 0) {
            NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny untilDate:end
                                                 inMode:NSDefaultRunLoopMode dequeue:YES];
            if (!event) break;
            [app sendEvent:event];
        }
        if (window.visible) [window close];
        if (window.visible) return 23;
        puts("MXE AppKit ARM64 OK");
    }
    return 0;
}
