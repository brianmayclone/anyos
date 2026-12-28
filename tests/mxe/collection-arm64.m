#import <AppKit/AppKit.h>
#include <stdio.h>
#include <string.h>

@interface Items : NSObject <NSCollectionViewDataSource, NSPopoverDelegate>
@property NSInteger count, opened, chosen, shown, closed;
@end
@implementation Items
- (NSInteger)numberOfSectionsInCollectionView:(NSCollectionView *)view { return 2; }
- (NSInteger)collectionView:(NSCollectionView *)view numberOfItemsInSection:(NSInteger)section {
    return section ? self.count : 3;
}
- (NSCollectionViewItem *)collectionView:(NSCollectionView *)view itemForRepresentedObjectAtIndexPath:(NSIndexPath *)path {
    NSCollectionViewItem *item = [NSCollectionViewItem new];
    item.representedObject = path;
    item.view = [NSView new];
    NSTextField *label = [NSTextField labelWithString:[NSString stringWithFormat:@"Item %ld.%ld",
        (long)path.section, (long)path.item]];
    label.frame = NSMakeRect(0, 0, 100, 20);
    [item.view addSubview:label];
    return item;
}
- (void)menuWillOpen:(NSMenu *)menu { self.opened++; }
- (void)inspect:(id)sender { self.chosen++; }
- (void)popoverDidShow:(NSNotification *)note { self.shown++; }
- (void)popoverDidClose:(NSNotification *)note { self.closed++; }
@end

static BOOL waitFor(const char *marker, BOOL (^done)(void)) {
    puts(marker);
    fflush(stdout);
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:10];
    while (!done() && end.timeIntervalSinceNow > 0) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
    return done();
}

static int check(BOOL interactive) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 360, 240);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    Items *source = [Items new];
    source.count = 2;
    NSCollectionView *grid = [[NSCollectionView alloc] initWithFrame:frame];
    grid.minItemSize = NSMakeSize(120, 80);
    grid.dataSource = source;
    grid.selectable = YES;
    [window.contentView addSubview:grid];
    [grid reloadData];
    [grid layoutSubtreeIfNeeded];
    NSIndexPath *first = [NSIndexPath indexPathForItem:1 inSection:0];
    NSIndexPath *last = [NSIndexPath indexPathForItem:1 inSection:1];
    NSCollectionViewItem *item = [grid itemAtIndexPath:last];
    if (grid.numberOfSections != 2 || [grid numberOfItemsInSection:0] != 3 ||
        ![item.representedObject isEqual:last] || ![[grid indexPathForItem:item] isEqual:last] ||
        !NSEqualRects(item.view.frame, NSMakeRect(120, 80, 120, 80))) return 170;
    if (![[grid indexPathForItemAtPoint:NSMakePoint(180, 120)] isEqual:last]) return 171;
    grid.allowsMultipleSelection = YES;
    grid.selectionIndexPaths = [NSSet setWithObjects:first, last, nil];
    if (!item.selected || ![grid itemAtIndexPath:first].selected) return 172;
    source.count = 1;
    [grid reloadData];
    [grid layoutSubtreeIfNeeded];
    if (item.view.superview || item.selected || [grid itemAtIndexPath:last] ||
        grid.selectionIndexPaths.count != 1 || ![grid itemAtIndexPath:first].selected) return 173;
    grid.selectionIndexPaths = [NSSet set];
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Options"];
    menu.delegate = source;
    [menu addItemWithTitle:@"Inspect" action:@selector(inspect:) keyEquivalent:@""].target = source;
    grid.menu = menu;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 180, NSMidY(screen) + 148)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (interactive) {
        if (!waitFor("collection ready", ^BOOL{ return [grid itemAtIndexPath:first].selected; })) return 174;
        if (!waitFor("collection selected", ^BOOL{ return source.opened == 1; })) return 175;
        if (!waitFor("context opened", ^BOOL{ return source.chosen == 1; })) return 176;
    }
    NSPopover *popover = [NSPopover new];
    popover.delegate = source;
    NSViewController *content = [NSViewController new];
    content.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 160, 90)];
    popover.contentViewController = content;
    [popover showRelativeToRect:[grid itemAtIndexPath:first].view.frame ofView:grid preferredEdge:NSMaxYEdge];
    if (!popover.shown || source.shown != 1 || !content.view.window.visible || content.view.window == window) return 177;
    if (interactive) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.7]];
    [popover performClose:nil];
    if (popover.shown || source.closed != 1 || !window.visible) return 178;
    [window close];
    return 0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        int status = check(!strcmp(argv[1], "collection-input"));
        if (!status) printf("PASS %s\n", argv[1]);
        return status;
    }
}
