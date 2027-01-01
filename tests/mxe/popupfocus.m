// Click Choose, pick an item, then click the other window. The menu must
// never take the key window away from the owner, even briefly.
#import <AppKit/AppKit.h>
#include <stdio.h>

@interface PopupFocus : NSObject <NSApplicationDelegate, NSWindowDelegate> {
    NSWindow *owner, *other;
    NSPopUpButtonCell *cell;
    int losses, actions;
}
@end

@implementation PopupFocus
- (void)report:(const char *)phase {
    printf("popup %s key=%d other=%d losses=%d actions=%d\n", phase,
           owner.isKeyWindow && NSApp.keyWindow == owner,
           other.isKeyWindow && NSApp.keyWindow == other, losses, actions);
    fflush(stdout);
}
- (NSWindow *)window:(NSString *)title x:(CGFloat)x {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 240, 120)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
    w.title = title;
    w.releasedWhenClosed = NO;
    [w setFrameTopLeftPoint:NSMakePoint(x, NSScreen.mainScreen.frame.size.height - 120)];
    return w;
}
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    other = [self window:@"Other" x:400];
    owner = [self window:@"Popup focus" x:80];
    other.delegate = self;
    owner.delegate = self;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Choices"];
    menu.delegate = self;
    for (NSString *title in @[@"One", @"Two", @"Three"])
        [menu addItemWithTitle:title action:@selector(pick:) keyEquivalent:@""].target = self;
    cell = [[NSPopUpButtonCell alloc] initTextCell:@"" pullsDown:NO];
    cell.menu = menu;
    [cell selectItemAtIndex:0];
    NSButton *button = [NSButton buttonWithTitle:@"Choose" target:self action:@selector(choose:)];
    button.frame = NSMakeRect(30, 30, 180, 60);
    [owner.contentView addSubview:button];
    [other orderFront:nil];
    [owner makeKeyAndOrderFront:nil];
    [self report:"ready"];
}
- (void)choose:(NSButton *)button {
    losses = actions = 0;
    [self report:"begin"];
    [cell performClickWithFrame:button.frame inView:owner.contentView];
    [self report:"returned"];
}
- (void)menuWillOpen:(NSMenu *)menu { [self report:"open"]; }
- (void)menuDidClose:(NSMenu *)menu { [self report:"close"]; }
- (void)pick:(NSMenuItem *)item {
    actions++;
    [self report:item.title.UTF8String];
}
- (void)windowDidResignKey:(NSNotification *)note {
    if (note.object == owner) { losses++; [self report:"resign"]; }
}
- (void)windowDidBecomeKey:(NSNotification *)note {
    [self report:note.object == owner ? "owner" : "other"];
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)sender { return YES; }
@end

int main(void) {
    @autoreleasepool {
        static PopupFocus *probe;
        probe = [PopupFocus new];
        [NSApplication sharedApplication].delegate = probe;
        [NSApp run];
    }
    return 0;
}
