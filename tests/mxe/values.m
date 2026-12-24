// Controls for values, cells on their own, tabs, promised files and progress.
#import <AppKit/AppKit.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("values: line %d: %s\n", __LINE__, #c); } } while (0)

@interface NSCell (Settings)
@property BOOL sendsActionOnEndEditing, allowsMixedState;
@property (readonly) NSInteger nextState;
@end
@interface NSWindow (Keys)
- (void)recalculateKeyViewLoop;
@end
@interface Writer : NSObject <NSFilePromiseProviderDelegate>
@end
@implementation Writer
- (NSString *)filePromiseProvider:(NSFilePromiseProvider *)p fileNameForType:(NSString *)t { return @"../note.txt"; }
- (void)filePromiseProvider:(NSFilePromiseProvider *)p writePromiseToURL:(NSURL *)u completionHandler:(void (^)(NSError *))b {
    [@"kept" writeToURL:u atomically:YES encoding:NSUTF8StringEncoding error:NULL];
    b(nil);
}
@end

int main(void) { @autoreleasepool {
    [NSApplication sharedApplication];
    NSLevelIndicator *l = [[NSLevelIndicator alloc] initWithFrame:NSMakeRect(0, 0, 50, 18)];
    l.maxValue = 10; l.doubleValue = 4;
    CHECK(l.minValue == 0 && l.maxValue == 10 && l.doubleValue == 4);

    NSPathControl *p = [[NSPathControl alloc] initWithFrame:NSMakeRect(0, 0, 50, 18)];
    p.URL = [NSURL fileURLWithPath:@"/Users/Shared"];
    CHECK([p.URL.path isEqual:@"/Users/Shared"] && p.intrinsicContentSize.width > 60);

    NSTokenField *t = [[NSTokenField alloc] initWithFrame:NSMakeRect(0, 0, 50, 18)];
    t.objectValue = @[@"one", @"two words"];
    CHECK([t.stringValue isEqual:@"one, two words"]);
    t.stringValue = @"a,, b ,c";
    CHECK([t.objectValue isEqual:(@[@"a", @"b", @"c"])]);

    NSTextFieldCell *c = [[NSTextFieldCell alloc] initTextCell:@"x"];
    c.sendsActionOnEndEditing = YES; c.lineBreakMode = NSLineBreakByTruncatingMiddle;
    CHECK(c.sendsActionOnEndEditing && !c.wraps && ((NSCell *)[c copy]).lineBreakMode == NSLineBreakByTruncatingMiddle);
    c.wraps = YES;
    CHECK(c.lineBreakMode == NSLineBreakByWordWrapping && c.nextState == NSControlStateValueOn);
    c.allowsMixedState = YES;
    CHECK(c.nextState == NSControlStateValueMixed);
    NSButton *b = [NSButton checkboxWithTitle:@"b" target:nil action:NULL];
    b.cell.allowsMixedState = YES;
    CHECK(b.allowsMixedState);

    NSTabView *tabs = [[NSTabView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)];
    for (NSString *n in @[@"1", @"2", @"3"]) {
        NSTabViewItem *i = [[NSTabViewItem alloc] initWithIdentifier:n];
        i.view = [NSView new];
        [tabs addTabViewItem:i];
    }
    CHECK([tabs indexOfTabViewItemWithIdentifier:@"3"] == 2 && [tabs indexOfTabViewItemWithIdentifier:@"4"] == NSNotFound);
    const CGFloat high = tabs.selectedTabViewItem.view.frame.size.height;
    tabs.tabViewType = NSNoTabsNoBorder;
    CHECK(high < 100 && tabs.selectedTabViewItem.view.frame.size.height == 100);
    [tabs removeTabViewItem:[tabs tabViewItemAtIndex:0]];
    CHECK([tabs.selectedTabViewItem.identifier isEqual:@"2"] && tabs.tabViewItems.count == 2);

    // The tab key goes from the top to the bottom and from the left to the right.
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 100, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
    NSView *low = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 40, 20)], *right = [[NSView alloc] initWithFrame:NSMakeRect(50, 60, 40, 20)], *left = [[NSView alloc] initWithFrame:NSMakeRect(0, 62, 40, 20)];
    for (NSView *v in @[low, right, left]) [w.contentView addSubview:v];
    [w recalculateKeyViewLoop];
    CHECK(w.contentView.nextKeyView == left && left.nextKeyView == right && right.nextKeyView == low && low.nextKeyView == w.contentView);

    // A promised file is written into a folder of its own, whatever its name.
    Writer *writer = [Writer new];
    NSFilePromiseProvider *f = [[NSFilePromiseProvider alloc] initWithFileType:@"public.plain-text" delegate:writer];
    NSURL *u = [NSURL URLWithString:[f pasteboardPropertyListForType:NSPasteboardTypeFileURL]];
    CHECK([u.path hasPrefix:NSTemporaryDirectory()] && [u.lastPathComponent isEqual:@"note.txt"]);
    CHECK([[NSString stringWithContentsOfURL:u encoding:NSUTF8StringEncoding error:NULL] isEqual:@"kept"]);
    [NSFileManager.defaultManager removeItemAtURL:u.URLByDeletingLastPathComponent error:NULL];

    NSProgress *all = [NSProgress progressWithTotalUnitCount:4], *part = [NSProgress progressWithTotalUnitCount:10 parent:all pendingUnitCount:2];
    part.completedUnitCount = 5;
    CHECK(all.fractionCompleted == .25);
    part.completedUnitCount = 10;
    CHECK(all.completedUnitCount == 2 && part.isFinished && !all.isFinished);
    NSProgress *open = [NSProgress progressWithTotalUnitCount:3 parent:all pendingUnitCount:1];
    [all cancel];
    CHECK(all.isCancelled && open.isCancelled && !part.isCancelled);

    NSString *here = NSTemporaryDirectory();
    NSData *mark = [[NSURL fileURLWithPath:here] bookmarkDataWithOptions:0 includingResourceValuesForKeys:nil relativeToURL:nil error:NULL];
    BOOL stale = YES;
    NSURL *back = [NSURL URLByResolvingBookmarkData:mark options:0 relativeToURL:nil bookmarkDataIsStale:&stale error:NULL];
    CHECK(mark && !stale && [back.path isEqual:[NSURL fileURLWithPath:here].path]);
    printf("values: %d checks, %d failures\n", checks, failures);
    return failures != 0;
} }
