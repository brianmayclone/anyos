// Small, independent ARM64 framework checks. Run under an isolated MXE host.
#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#include "../../system/mxe/small/AudioToolbox/converter.h"
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static dispatch_time_t deadline(void) {
    return dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC);
}

static int gcd(void) {
    dispatch_queue_t queue = dispatch_queue_create("mxe.test.serial", DISPATCH_QUEUE_SERIAL);
    dispatch_group_t group = dispatch_group_create();
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    if (!queue || !group || !done) return 11;
    __block int order = 0;
    for (int i = 1; i <= 4; i++) {
        dispatch_group_async(group, queue, ^{ order = order * 10 + i; });
    }
    dispatch_group_notify(group, queue, ^{ dispatch_semaphore_signal(done); });
    if (dispatch_semaphore_wait(done, deadline())) return 12;
    if (order != 1234) return 13;
    return 0;
}

// Serve one request inside the same private loopback namespace.
static int session(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in addr = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof addr;
    if (fd < 0 || bind(fd, (struct sockaddr *)&addr, len) || listen(fd, 1) ||
        getsockname(fd, (struct sockaddr *)&addr, &len)) return 21;
    dispatch_async(dispatch_get_global_queue(0, 0), ^{
        int client = accept(fd, NULL, NULL);
        close(fd);
        if (client < 0) return;
        char request[2048];
        size_t used = 0;
        while (used < sizeof request - 1) {
            ssize_t n = read(client, request + used, sizeof request - 1 - used);
            if (n <= 0) break;
            used += n;
            request[used] = 0;
            if (strstr(request, "\r\n\r\n")) {
                if (!strncmp(request, "GET /probe ", 11)) {
                    const char reply[] = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n42";
                    write(client, reply, sizeof reply - 1);
                }
                break;
            }
        }
        close(client);
    });
    NSString *url = [NSString stringWithFormat:@"http://127.0.0.1:%d/probe", ntohs(addr.sin_port)];
    __block int result = 0;
    [[NSURLSession.sharedSession dataTaskWithURL:[NSURL URLWithString:url]
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            int ok = !error && [(NSHTTPURLResponse *)response statusCode] == 200 &&
                     data.length == 2 && !memcmp(data.bytes, "42", 2);
            __atomic_store_n(&result, ok ? 1 : -1, __ATOMIC_RELEASE);
        }] resume];
    for (int i = 0; i < 500; i++) {
        int status = __atomic_load_n(&result, __ATOMIC_ACQUIRE);
        if (status) return status > 0 ? 0 : 22;
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
    }
    return 23;
}

// No desktop is connected. AppKit should report cancellation exactly once.
static int panel(void) {
    [NSApplication sharedApplication];
    NSOpenPanel *open = NSOpenPanel.openPanel;
    open.directoryURL = [NSURL fileURLWithPath:@"/tmp"];
    open.allowedFileTypes = @[@"txt"];
    open.allowsMultipleSelection = YES;
    if (!open.allowsMultipleSelection || ![open.allowedFileTypes.firstObject isEqual:@"txt"]) return 31;
    __block int answers = 0;
    [open beginWithCompletionHandler:^(NSModalResponse result) {
        answers += result == NSModalResponseCancel ? 1 : 100;
    }];
    if (!open.visible || answers) return 32;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
    if (answers != 1 || open.visible || open.URLs.count) return 33;
    NSSavePanel *save = NSSavePanel.savePanel;
    save.nameFieldStringValue = @"report.txt";
    if (![save.nameFieldStringValue isEqual:@"report.txt"]) return 34;
    if ([save runModal] != NSModalResponseCancel || save.visible || save.URL) return 35;
    return 0;
}

// Only run on the disposable desktop image with /picker/input.txt.
static int picker(void) {
    [NSApplication sharedApplication];
    NSURL *folder = [NSURL fileURLWithPath:@"/picker"];
    NSOpenPanel *open = NSOpenPanel.openPanel;
    open.directoryURL = folder;
    open.allowedFileTypes = @[@"txt"];
    if ([open runModal] != NSModalResponseOK) return 41;
    if (![open.URL.path isEqual:@"/picker/input.txt"]) return 42;
    NSSavePanel *save = NSSavePanel.savePanel;
    save.directoryURL = folder;
    save.nameFieldStringValue = @"report.txt";
    if ([save runModal] != NSModalResponseOK) return 43;
    if (![save.URL.path isEqual:@"/picker/report.txt"]) return 44;
    return 0;
}

// The outline and table hold weak references to this shared data source.
@interface Catalog : NSObject <NSTableViewDataSource, NSTableViewDelegate, NSOutlineViewDataSource>
@property (nonatomic, copy) NSArray<NSString *> *names;
@property (nonatomic) NSInteger changes;
@end

@implementation Catalog
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table { return self.names.count; }
- (id)tableView:(NSTableView *)table objectValueForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    return self.names[row];
}
- (void)tableViewSelectionDidChange:(NSNotification *)note { self.changes++; }
- (NSInteger)outlineView:(NSOutlineView *)outline numberOfChildrenOfItem:(id)item {
    return item == nil ? 2 : ([item isEqual:@"Samples"] ? self.names.count : 0);
}
- (id)outlineView:(NSOutlineView *)outline child:(NSInteger)index ofItem:(id)item {
    if (!item) return index == 0 ? @"Samples" : @"Archive";
    return self.names[index];
}
- (BOOL)outlineView:(NSOutlineView *)outline isItemExpandable:(id)item {
    return [item isEqual:@"Samples"];
}
- (id)outlineView:(NSOutlineView *)outline objectValueForTableColumn:(NSTableColumn *)column byItem:(id)item {
    return item;
}
@end

@interface ScrollingRows : NSObject <NSTableViewDataSource, NSTableViewDelegate>
@property NSInteger count;
@end

@implementation ScrollingRows
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table { return self.count ?: 100; }
- (NSView *)tableView:(NSTableView *)table viewForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    NSTableCellView *cell = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 320, 20)];
    cell.textField = [NSTextField labelWithString:[NSString stringWithFormat:@"Item %ld", (long)row]];
    cell.textField.frame = NSMakeRect(4, 0, 150, 20);
    [cell addSubview:cell.textField];
    NSTextField *status = [NSTextField labelWithString:@"Available"];
    status.frame = NSMakeRect(180, 0, 120, 20);
    [cell addSubview:status];
    return cell;
}
@end

static int scrollTable(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 260)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSScrollView *list = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 60, 320, 200)];
    list.hasVerticalScroller = YES;
    [window.contentView addSubview:list];
    __attribute__((objc_precise_lifetime)) ScrollingRows *rows = [ScrollingRows new];
    NSTableView *table = [[NSTableView alloc] initWithFrame:list.bounds];
    [table addTableColumn:[[NSTableColumn alloc] initWithIdentifier:@"item"]];
    table.headerView = nil;
    table.rowHeight = 20;
    table.intercellSpacing = NSZeroSize;
    table.dataSource = rows;
    table.delegate = rows;
    list.documentView = table;
    [table reloadData];
    NSScrollView *strip = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 320, 60)];
    strip.hasHorizontalScroller = YES;
    strip.documentView = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 960, 60)];
    [window.contentView addSubview:strip];
    [window makeKeyAndOrderFront:nil];
    [window.contentView layoutSubtreeIfNeeded];
    [window display];
    NSScroller *vertical = list.verticalScroller, *horizontal = strip.horizontalScroller;
    if (!vertical || !horizontal || list.horizontalScroller || strip.verticalScroller ||
        fabs(vertical.knobProportion - .1) > .001 || fabs(horizontal.knobProportion - 1./3) > .001) return 131;
    [table selectRowIndexes:[NSIndexSet indexSetWithIndex:99] byExtendingSelection:NO];
    [table scrollRowToVisible:99];
    [strip.contentView scrollToPoint:NSMakePoint(320, 0)];
    [strip reflectScrolledClipView:strip.contentView];
    [window.contentView layoutSubtreeIfNeeded];
    NSTableCellView *last = (NSTableCellView *)[table viewAtColumn:0 row:99 makeIfNecessary:NO];
    if (![last.textField.stringValue isEqual:@"Item 99"] || !NSContainsRect(list.documentVisibleRect, [table rectOfRow:99]) ||
        strip.documentVisibleRect.origin.x != 320) return 132;
    if (vertical.doubleValue != 1 || horizontal.doubleValue != .5) return 133;
    [table scrollRowToVisible:0];
    [window.contentView layoutSubtreeIfNeeded];
    if (table.selectedRow != 99 || vertical.doubleValue != 0 || list.documentVisibleRect.origin.y != 0) return 134;
    [window close];
    return 0;
}

static BOOL awaitInput(const char *marker, BOOL (^done)(void)) {
    puts(marker);
    fflush(stdout);
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:12];
    while (!done() && end.timeIntervalSinceNow > 0) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
    return done();
}

// A tall document in one pane must track selection without moving the other pane.
static int largeInput(void) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 640, 200);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSSplitView *split = [[NSSplitView alloc] initWithFrame:frame];
    split.vertical = YES;
    NSScrollView *list = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 320, 200)];
    list.hasVerticalScroller = YES;
    NSView *detail = [[NSView alloc] initWithFrame:list.frame];
    [split addSubview:list];
    [split addSubview:detail];
    [window.contentView addSubview:split];
    [split adjustSubviews];
    __attribute__((objc_precise_lifetime)) ScrollingRows *rows = [ScrollingRows new];
    rows.count = 1000;
    NSTableView *table = [[NSTableView alloc] initWithFrame:list.bounds];
    [table addTableColumn:[[NSTableColumn alloc] initWithIdentifier:@"item"]];
    table.headerView = nil;
    table.rowHeight = 20;
    table.intercellSpacing = NSZeroSize;
    table.dataSource = rows;
    table.delegate = rows;
    list.documentView = table;
    [table reloadData];
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:table];
    [window display];
    NSRect right = detail.frame;
    if (!awaitInput("large ready", ^BOOL{ return table.selectedRow == 999; })) return 220;
    if (!NSContainsRect(list.documentVisibleRect, [table rectOfRow:999]) ||
        list.verticalScroller.doubleValue != 1) return 221;
    if (!awaitInput("large bottom", ^BOOL{ return table.selectedRow == 998; })) return 222;
    if (!awaitInput("large previous", ^BOOL{ return table.selectedRow == 0; })) return 223;
    if (list.documentVisibleRect.origin.y || list.verticalScroller.doubleValue ||
        !NSEqualRects(right, detail.frame)) return 224;
    [window close];
    return 0;
}

@interface SortSource : NSObject <NSTableViewDataSource, NSOutlineViewDataSource>
@property (copy) NSArray<NSMutableDictionary *> *rows;
@property (copy) NSArray<NSSortDescriptor *> *previous;
@property NSInteger changes, edits;
@end
@implementation SortSource
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table { return self.rows.count; }
- (id)tableView:(NSTableView *)table objectValueForTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    return self.rows[row][column.identifier];
}
- (void)tableView:(NSTableView *)table setObjectValue:(id)value forTableColumn:(NSTableColumn *)column row:(NSInteger)row {
    [self changeItem:self.rows[row] key:column.identifier value:value in:table];
}
// Keep model identity across reordering. A row number alone would edit the
// wrong record if the user sorted the table before choosing Undo.
- (void)changeItem:(NSMutableDictionary *)item key:(NSString *)key value:(id)value in:(NSTableView *)table {
    id before = item[key];
    __weak NSTableView *weakTable = table;
    [table.undoManager registerUndoWithTarget:self handler:^(SortSource *source) {
        [source changeItem:item key:key value:before in:weakTable];
        [weakTable reloadData];
    }];
    item[key] = value;
    self.edits++;
}
- (NSInteger)outlineView:(NSOutlineView *)outline numberOfChildrenOfItem:(id)item {
    return !item ? 1 : [item isEqual:@"Samples"] ? self.rows.count : 0;
}
- (BOOL)outlineView:(NSOutlineView *)outline isItemExpandable:(id)item { return [item isEqual:@"Samples"]; }
- (id)outlineView:(NSOutlineView *)outline child:(NSInteger)index ofItem:(id)item {
    return item ? self.rows[index] : @"Samples";
}
- (id)outlineView:(NSOutlineView *)outline objectValueForTableColumn:(NSTableColumn *)column byItem:(id)item {
    if ([item isEqual:@"Samples"]) return [column.identifier isEqual:@"Name"] ? item : nil;
    return item[column.identifier];
}
- (void)outlineView:(NSOutlineView *)outline setObjectValue:(id)value forTableColumn:(NSTableColumn *)column byItem:(id)item {
    [self changeItem:item key:column.identifier value:value in:outline];
}
- (void)outlineView:(NSOutlineView *)outline sortDescriptorsDidChange:(NSArray *)old {
    [self tableView:outline sortDescriptorsDidChange:old];
}
- (void)tableView:(NSTableView *)table sortDescriptorsDidChange:(NSArray *)old {
    self.previous = old;
    self.rows = [self.rows sortedArrayUsingDescriptors:table.sortDescriptors];
    [table reloadData];
    self.changes++;
}
@end

static int sortInput(BOOL tree) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 320, 180);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [edit addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    NSApp.mainMenu = bar;
    SortSource *source = [SortSource new];
    source.rows = @[@{@"Name":@"C", @"Count":@2}.mutableCopy, @{@"Name":@"A", @"Count":@10}.mutableCopy,
                    @{@"Name":@"B", @"Count":@2}.mutableCopy];
    NSOutlineView *outline = tree ? [[NSOutlineView alloc] initWithFrame:frame] : nil;
    NSTableView *table = outline ?: [[NSTableView alloc] initWithFrame:frame];
    table.rowHeight = 20;
    table.intercellSpacing = NSZeroSize;
    for (NSString *key in @[@"Name", @"Count"]) {
        NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:key];
        column.title = key;
        column.width = 160;
        column.editable = [key isEqual:@"Name"];
        column.sortDescriptorPrototype = [NSSortDescriptor sortDescriptorWithKey:key ascending:YES];
        [table addTableColumn:column];
    }
    outline.outlineTableColumn = table.tableColumns.firstObject;
    table.dataSource = source;
    [window.contentView addSubview:table];
    [table reloadData];
    if (tree) [outline expandItem:[outline itemAtRow:0]];
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 160, NSMidY(screen) + 118)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!awaitInput("sort ready", ^BOOL{ return source.changes == 1; })) return 200;
    if (![[source.rows valueForKey:@"Name"] isEqual:@[@"A",@"B",@"C"]] || source.previous.count ||
        !table.sortDescriptors.firstObject.ascending) return 201;
    if (!awaitInput("sort ascending", ^BOOL{ return source.changes == 2; })) return 202;
    if (![[source.rows valueForKey:@"Name"] isEqual:@[@"C",@"B",@"A"]] ||
        !source.previous.firstObject.ascending || table.sortDescriptors.firstObject.ascending) return 203;
    if (!awaitInput("sort descending", ^BOOL{ return source.changes == 3; })) return 204;
    // Numeric 2 precedes 10, with descending names breaking the tie.
    if (![[source.rows valueForKey:@"Name"] isEqual:@[@"C",@"B",@"A"]] ||
        ![[table.sortDescriptors valueForKey:@"key"] isEqual:@[@"Count", @"Name"]] ||
        !table.sortDescriptors.firstObject.ascending || table.sortDescriptors.lastObject.ascending) return 205;
    if (!awaitInput("sort numeric", ^BOOL{ return source.changes == 4; })) return 206;
    if (![[source.rows valueForKey:@"Name"] isEqual:@[@"A",@"C",@"B"]] ||
        table.sortDescriptors.firstObject.ascending || table.sortDescriptors.count != 2) return 207;
    NSInteger first = tree ? 1 : 0;
    if (!awaitInput("sort complete", ^BOOL{ return table.selectedRow == first; })) return 208;
    if (!awaitInput("row selected", ^BOOL{ return table.selectedRow == first + 1; })) return 209;
    if (tree && [outline itemAtRow:table.selectedRow] != source.rows[1]) return 210;
    if (!awaitInput("row keyboard", ^BOOL{ return source.edits == 1; })) return 211;
    if (![[source.rows valueForKey:@"Name"] isEqual:@[@"A",@"oak",@"B"]] ||
        ![source.rows[1][@"Count"] isEqual:@2]) {
        printf("cell mismatch: expected oak, got %s\n", [source.rows[1][@"Name"] UTF8String]);
        fflush(stdout);
        return 212;
    }
    if (!awaitInput("row undo", ^BOOL{ return source.edits == 2; }) ||
        ![[source.rows valueForKey:@"Name"] isEqual:@[@"A",@"C",@"B"]] || !window.undoManager.canRedo) return 225;
    if (!awaitInput("row redo", ^BOOL{ return source.edits == 3; }) ||
        ![[source.rows valueForKey:@"Name"] isEqual:@[@"A",@"oak",@"B"]]) return 226;
    [window.undoManager removeAllActionsWithTarget:source];
    [window close];
    return 0;
}

@interface ResizeObserver : NSObject <NSWindowDelegate>
@property NSUInteger count;
@end
@implementation ResizeObserver
- (void)windowDidResize:(NSNotification *)note { self.count++; }
@end

// The guest compositor resizes this window. The child has four fixed margins.
static int resizeInput(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 240)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    ResizeObserver *observer = [ResizeObserver new];
    window.delegate = observer;
    NSView *root = window.contentView;
    NSView *child = [NSView new];
    child.translatesAutoresizingMaskIntoConstraints = NO;
    [root addSubview:child];
    [NSLayoutConstraint activateConstraints:@[
        [child.leftAnchor constraintEqualToAnchor:root.leftAnchor constant:12],
        [child.rightAnchor constraintEqualToAnchor:root.rightAnchor constant:-12],
        [child.topAnchor constraintEqualToAnchor:root.topAnchor constant:16],
        [child.bottomAnchor constraintEqualToAnchor:root.bottomAnchor constant:-16]
    ]];
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 180, NSMidY(screen) + 148)];
    [window makeKeyAndOrderFront:nil];
    [root layoutSubtreeIfNeeded];
    [window display];
    if (!NSEqualRects(child.frame, NSInsetRect(root.bounds, 12, 16))) return 150;
    observer.count = 0;
    if (!awaitInput("resize ready", ^BOOL{
        return observer.count > 0 && NSWidth(root.bounds) >= 430 && NSHeight(root.bounds) >= 290 &&
            NSEqualRects(child.frame, NSInsetRect(root.bounds, 12, 16));
    })) {
        fprintf(stderr, "resize events %lu content %.0fx%.0f child %.0fx%.0f\n", (unsigned long)observer.count,
            NSWidth(root.bounds), NSHeight(root.bounds), NSWidth(child.frame), NSHeight(child.frame));
        return 151;
    }
    printf("resize complete %.0fx%.0f child %.0fx%.0f\n", NSWidth(root.bounds), NSHeight(root.bounds),
           NSWidth(child.frame), NSHeight(child.frame));
    fflush(stdout);
    window.delegate = nil;
    [window close];
    return 0;
}

// Only on an isolated guest disk. Verify the panel URLs by reading and writing data.
static int panelInput(void) {
    [NSApplication sharedApplication];
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Copy the sample file?";
    [alert addButtonWithTitle:@"Copy"];
    [alert addButtonWithTitle:@"Cancel"];
    puts("guest alert ready");
    fflush(stdout);
    if ([alert runModal] != NSAlertSecondButtonReturn) return 152;
    puts("guest alert canceled");
    fflush(stdout);
    if ([alert runModal] != NSAlertFirstButtonReturn) return 153;

    NSURL *folder = [NSURL fileURLWithPath:@"/picker"];
    NSOpenPanel *open = NSOpenPanel.openPanel;
    open.directoryURL = folder;
    open.allowedFileTypes = @[@"txt"];
    if ([open runModal] != NSModalResponseCancel || open.URL || open.URLs.count) return 154;
    puts("guest open canceled");
    fflush(stdout);
    if ([open runModal] != NSModalResponseOK || ![open.URL.path isEqual:@"/picker/input.txt"]) return 155;
    NSData *sample = [NSData dataWithContentsOfURL:open.URL options:0 error:NULL];
    if (![sample isEqual:[@"input" dataUsingEncoding:NSUTF8StringEncoding]]) return 156;
    NSSavePanel *save = NSSavePanel.savePanel;
    save.directoryURL = folder;
    save.nameFieldStringValue = @"copy.txt";
    if ([save runModal] != NSModalResponseOK || ![save.URL.path isEqual:@"/picker/copy.txt"]) return 157;
    if ([[NSFileManager defaultManager] fileExistsAtPath:save.URL.path] ||
        ![sample writeToURL:save.URL options:NSDataWritingAtomic error:NULL]) return 158;
    if (![sample isEqual:[NSData dataWithContentsOfURL:save.URL options:0 error:NULL]]) return 159;
    return 0;
}

@interface PaneActions : NSObject <NSSplitViewDelegate>
@property NSInteger steps, constraints;
@end
@implementation PaneActions
- (CGFloat)splitView:(NSSplitView *)split constrainMaxCoordinate:(CGFloat)limit ofSubviewAt:(NSInteger)index {
    self.constraints++;
    return MIN(limit, 220);
}
- (void)first:(id)sender { self.steps = self.steps == 0 ? 1 : -1; }
- (void)second:(id)sender { self.steps = self.steps == 1 ? 2 : -1; }
@end

static int paneInput(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 240)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    __attribute__((objc_precise_lifetime)) Catalog *catalog = [Catalog new];
    catalog.names = @[@"Granite", @"Basalt", @"Marble"];
    NSOutlineView *outline = [[NSOutlineView alloc] initWithFrame:NSMakeRect(0, 120, 360, 120)];
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"name"];
    [outline addTableColumn:column];
    outline.outlineTableColumn = column;
    outline.headerView = nil;
    outline.dataSource = catalog;
    [outline reloadData];
    [window.contentView addSubview:outline];
    NSSplitView *split = [[NSSplitView alloc] initWithFrame:NSMakeRect(0, 0, 360, 120)];
    split.vertical = YES;
    NSView *left = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 177, 120)];
    NSView *right = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 177, 120)];
    [split addSubview:left];
    [split addSubview:right];
    [window.contentView addSubview:split];
    [split adjustSubviews];

    PaneActions *actions = [PaneActions new];
    split.delegate = actions;
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Pane"];
    [bar addItemWithTitle:@"Pane" action:NULL keyEquivalent:@""].submenu = menu;
    [menu addItemWithTitle:@"Next" action:@selector(first:) keyEquivalent:@"k"].target = actions;
    NSMenuItem *previous = [menu addItemWithTitle:@"Previous" action:@selector(second:) keyEquivalent:@"k"];
    previous.keyEquivalentModifierMask = NSEventModifierFlagCommand | NSEventModifierFlagShift;
    previous.target = actions;
    menu.autoenablesItems = NO;
    previous.enabled = NO;
    NSApp.mainMenu = bar;

    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 180, NSMidY(screen) + 148)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    id root = [outline itemAtRow:0];
    if (!awaitInput("panes ready", ^BOOL{ return [outline isItemExpanded:root] && outline.numberOfRows == 5; })) return 140;
    if (!awaitInput("panes expanded", ^BOOL{ return outline.selectedRow == 1; })) return 141;
    if (![[outline itemAtRow:outline.selectedRow] isEqual:@"Granite"]) return 142;
    if (!awaitInput("panes selected", ^BOOL{ return outline.selectedRow == 2; })) return 149;
    id child = [outline itemAtRow:outline.selectedRow];
    if (![child isEqual:@"Basalt"] || [outline parentForItem:child] != root) return 150;
    if (!awaitInput("panes keyboard", ^BOOL{ return ![outline isItemExpanded:root] && outline.numberOfRows == 2; })) return 143;
    if (NSWidth(left.frame) != 177 || NSWidth(right.frame) != 177) return 144;
    if (!awaitInput("panes collapsed", ^BOOL{ return actions.constraints > 0 && NSWidth(left.frame) == 220; })) return 145;
    if (NSMinX(right.frame) != NSMaxX(left.frame) + split.dividerThickness ||
        NSMaxX(right.frame) != NSWidth(split.bounds) || NSWidth(right.frame) != 134) return 146;
    if (!awaitInput("panes resized", ^BOOL{ return actions.steps == 1; })) return 147;
    previous.enabled = YES;
    if (!awaitInput("panes command", ^BOOL{ return actions.steps == 2; })) return 148;
    [window close];
    return 0;
}

static int tables(void) {
    NSApplication *app = [NSApplication sharedApplication];
    [app finishLaunching];
    __attribute__((objc_precise_lifetime)) Catalog *catalog = [Catalog new];
    catalog.names = @[@"Granite", @"Basalt", @"Marble"];
    NSTableView *table = [[NSTableView alloc] initWithFrame:NSMakeRect(10, 10, 200, 150)];
    NSOutlineView *outline = [[NSOutlineView alloc] initWithFrame:NSMakeRect(220, 10, 200, 150)];
    for (NSTableView *view in @[table, outline]) {
        NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"name"];
        column.title = view == table ? @"Name" : @"Folders";
        column.width = 190;
        [view addTableColumn:column];
    }
    table.delegate = catalog;
    table.dataSource = catalog;
    table.allowsMultipleSelection = YES;
    [table reloadData];
    if (table.numberOfRows != 3 || table.numberOfColumns != 1 || table.selectedRow != -1) return 51;
    [table selectRowIndexes:[NSIndexSet indexSetWithIndex:0] byExtendingSelection:NO];
    [table selectRowIndexes:[NSIndexSet indexSetWithIndex:2] byExtendingSelection:YES];
    if (table.numberOfSelectedRows != 2 || ![table isRowSelected:2] || catalog.changes != 2) return 52;
    [table deselectAll:nil];
    if (table.selectedRow != -1 || catalog.changes != 3) return 53;

    outline.outlineTableColumn = [outline tableColumnWithIdentifier:@"name"];
    outline.dataSource = catalog;
    [outline reloadData];
    id root = [outline itemAtRow:0];
    id archive = [outline itemAtRow:1];
    if (outline.numberOfRows != 2 || ![outline isExpandable:root] || [outline isExpandable:archive]) return 54;
    [outline selectRowIndexes:[NSIndexSet indexSetWithIndex:1] byExtendingSelection:NO];
    [outline expandItem:root];
    if (outline.numberOfRows != 5 || [outline itemAtRow:outline.selectedRow] != archive) return 55;
    id child = [outline itemAtRow:2];
    if (![child isEqual:@"Basalt"] || [outline levelForRow:2] != 1 || [outline parentForItem:child] != root) return 56;
    [outline collapseItem:root];
    if (outline.numberOfRows != 2 || [outline rowForItem:child] != -1 || outline.selectedRow != 1) return 57;
    [outline expandItem:root];

    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 430, 170)
                          styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    window.title = @"ARM64 Catalog";
    [window.contentView addSubview:table];
    [window.contentView addSubview:outline];
    [window center];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!window.visible || table.window != window || outline.window != window) return 58;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.5]];
    [window close];
    return 0;
}

// Expose the payload only to a destination in this process.
@interface SampleSource : NSView <NSDraggingSource, NSToolbarDelegate>
@property BOOL began, finished;
@property NSDragOperation operation;
@property NSInteger actions;
@end

@implementation SampleSource
- (NSArray *)toolbarDefaultItemIdentifiers:(NSToolbar *)bar { return @[@"Copy"]; }
- (NSToolbarItem *)toolbar:(NSToolbar *)bar itemForItemIdentifier:(NSString *)identifier
        willBeInsertedIntoToolbar:(BOOL)inserted {
    NSToolbarItem *item = [[NSToolbarItem alloc] initWithItemIdentifier:identifier];
    item.label = identifier;
    item.target = self;
    item.action = @selector(copySample:);
    return item;
}
- (void)copySample:(id)sender { self.actions++; }
- (void)drawRect:(NSRect)rect { [NSColor.systemTealColor set]; NSRectFill(self.bounds); }
- (void)mouseDragged:(NSEvent *)event {
    if (self.began) return;
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:@"Basalt"];
    self.began = [self beginDraggingSessionWithItems:@[item] event:event source:self] != nil;
    if (self.began) { puts("local drag began"); fflush(stdout); }
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
        sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return context == NSDraggingContextWithinApplication ? NSDragOperationCopy : NSDragOperationNone;
}
- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point operation:(NSDragOperation)op {
    self.operation = op;
    self.finished = YES;
}
@end

@interface SampleTarget : NSView
@property (nonatomic, assign) SampleSource *source;
@property NSInteger drops;
@end

@implementation SampleTarget
- (void)drawRect:(NSRect)rect { [NSColor.systemOrangeColor set]; NSRectFill(self.bounds); }
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)info {
    if (info.draggingSource != self.source) return NSDragOperationNone;
    puts("local drag entered");
    fflush(stdout);
    return NSDragOperationCopy;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
    if (info.draggingDestinationWindow != self.window || info.draggingSource != self.source ||
        ![[info.draggingPasteboard stringForType:NSPasteboardTypeString] isEqual:@"Basalt"]) return NO;
    self.drops++;
    return YES;
}
@end

// The destination only accepts the source in this process. No general pasteboard.
static int windowInput(BOOL sameWindow) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 280, 240);
    NSRect sourceFrame = sameWindow ? NSMakeRect(0, 0, 600, 240) : frame;
    NSWindow *source = [[NSWindow alloc] initWithContentRect:sourceFrame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    NSWindow *destination = sameWindow ? source : [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    source.releasedWhenClosed = destination.releasedWhenClosed = NO;
    source.title = @"Samples";
    if (!sameWindow) destination.title = @"Collection";
    SampleSource *sample = [[SampleSource alloc] initWithFrame:NSMakeRect(0, 0, 280, 200)];
    [source.contentView addSubview:sample];
    NSToolbar *toolbar = [[NSToolbar alloc] initWithIdentifier:@"SampleTools"];
    toolbar.delegate = sample;
    source.toolbar = toolbar;
    NSTabView *tabs = [[NSTabView alloc] initWithFrame:NSOffsetRect(frame, sameWindow ? 320 : 0, 0)];
    NSTabViewItem *overview = [[NSTabViewItem alloc] initWithIdentifier:@"overview"];
    overview.label = @"Overview";
    overview.view = [[NSView alloc] initWithFrame:tabs.contentRect];
    NSTabViewItem *inbox = [[NSTabViewItem alloc] initWithIdentifier:@"inbox"];
    inbox.label = @"Inbox";
    SampleTarget *target = [[SampleTarget alloc] initWithFrame:tabs.contentRect];
    target.source = sample;
    [target registerForDraggedTypes:@[NSPasteboardTypeString]];
    inbox.view = target;
    [tabs addTabViewItem:overview];
    [tabs addTabViewItem:inbox];
    [destination.contentView addSubview:tabs];
    NSRect screen = NSScreen.mainScreen.frame;
    [source setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 300, NSMidY(screen) + 148)];
    if (!sameWindow) {
        [destination setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) + 20, NSMidY(screen) + 148)];
        [destination makeKeyAndOrderFront:nil];
    }
    [source makeKeyAndOrderFront:nil];
    if (!sameWindow) [destination display];
    [source display];
    if (!source.visible || !destination.visible || tabs.selectedTabViewItem != overview ||
        (source.windowNumber == destination.windowNumber) != sameWindow || !toolbar.visible || target.window) return 160;
    if (!awaitInput("windows ready", ^BOOL{ return sample.actions == 1; })) return 161;
    if (!awaitInput("toolbar clicked", ^BOOL{ return tabs.selectedTabViewItem == inbox && destination.keyWindow; })) return 162;
    if (target.window != destination || overview.view.window) return 163;
    if (!awaitInput("inbox opened", ^BOOL{ return sample.finished && target.drops == 1; })) return 164;
    if (sample.operation != NSDragOperationCopy || sample.actions != 1) return 165;
    if (!sameWindow) [source close];
    if (source.visible != sameWindow || !destination.visible) return 166;
    if (!awaitInput(sameWindow ? "local drop complete" : "source closed", ^BOOL{ return tabs.selectedTabViewItem == overview && destination.keyWindow; })) return 167;
    if (target.window || overview.view.window != destination) return 168;
    if (sameWindow && !awaitInput("overview restored", ^BOOL{ return sample.actions == 2; })) return 169;
    [destination close];
    return 0;
}

static int split(BOOL drag) {
    NSApplication *app = [NSApplication sharedApplication];
    [app finishLaunching];
    NSRect frame = NSMakeRect(0, 0, 640, 300);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
                          backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    window.title = @"Drag from teal to orange";
    NSSplitView *view = [[NSSplitView alloc] initWithFrame:frame];
    view.vertical = YES;
    SampleSource *left = [[SampleSource alloc] initWithFrame:NSMakeRect(0, 0, 200, 300)];
    SampleTarget *right = [[SampleTarget alloc] initWithFrame:NSMakeRect(0, 0, 434, 300)];
    right.source = left;
    [right registerForDraggedTypes:@[NSPasteboardTypeString]];
    [view addSubview:left];
    [view addSubview:right];
    [window.contentView addSubview:view];
    [view adjustSubviews];
    if (NSWidth(left.frame) != 200) return 61;
    [view setPosition:317 ofDividerAtIndex:0];
    if (NSWidth(left.frame) != 317 || NSMinX(right.frame) != 317 + view.dividerThickness ||
        NSMaxX(right.frame) != NSWidth(view.bounds)) return 62;
    NSToolbar *bar = [[NSToolbar alloc] initWithIdentifier:@"Samples"];
    bar.delegate = left;
    window.toolbar = bar;
    if (bar.items.count != 1 || ![bar.items[0].itemIdentifier isEqual:@"Copy"]) return 63;
    [bar insertItemWithItemIdentifier:NSToolbarFlexibleSpaceItemIdentifier atIndex:0];
    if (bar.items.count != 2 || bar.items[1].toolbar != bar) return 64;
    [bar removeItemAtIndex:0];
    NSToolbarItem *button = bar.items.firstObject;
    if (bar.items.count != 1 || ![app sendAction:button.action to:button.target from:button] ||
        left.actions != 1) return 65;
    [window center];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!window.visible || !bar.visible || ![bar.visibleItems containsObject:button]) return 66;
    if (drag) {
        puts("local drag ready");
        fflush(stdout);
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:20];
        while (!left.finished && end.timeIntervalSinceNow > 0) {
            // Drag callbacks can run without returning a mouse event.
            NSDate *tick = [NSDate dateWithTimeIntervalSinceNow:.1];
            NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny untilDate:tick
                             inMode:NSDefaultRunLoopMode dequeue:YES];
            if (event) [app sendEvent:event];
        }
    }
    if (drag && (!left.finished || left.operation != NSDragOperationCopy || right.drops != 1)) return 67;
    [window close];
    return 0;
}

// NSWindow used to resize already released content when discarding its toolbar.
// Drain the pool before reporting success so dealloc runs inside the test.
static int toolbarClose(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 100)
                            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.toolbar = [[NSToolbar alloc] initWithIdentifier:@"CloseTest"];
        [window makeKeyAndOrderFront:nil];
        if (!window.toolbar.visible || !window.visible) return 68;
        [window close];
    }
    return 0;
}

@interface NotesDocument : NSDocument
@property (copy) NSString *text;
@end

@implementation NotesDocument
- (void)makeWindowControllers {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 350, 190)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
    window.title = self.displayName;
    [self addWindowController:[[NSWindowController alloc] initWithWindow:window]];
}
- (NSData *)dataOfType:(NSString *)type error:(NSError **)error {
    return [self.text dataUsingEncoding:NSUTF8StringEncoding];
}
- (BOOL)readFromData:(NSData *)data ofType:(NSString *)type error:(NSError **)error {
    self.text = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return self.text != nil;
}
- (void)replace:(NSString *)value {
    [self.undoManager registerUndoWithTarget:self selector:@selector(replace:) object:self.text];
    self.text = value;
}
- (void)undo:(id)sender { [self.undoManager undo]; }
- (void)redo:(id)sender { [self.undoManager redo]; }
@end

static void answerPrompt(BOOL interactive, BOOL save) {
    if (interactive) {
        puts(save ? "prompt save" : "prompt cancel");
        fflush(stdout);
        return;
    }
    NSTimer *timer = [NSTimer timerWithTimeInterval:.05 repeats:NO block:^(NSTimer *timer) {
        [NSApp stopModalWithCode:save ? NSAlertFirstButtonReturn : NSAlertSecondButtonReturn];
    }];
    [[NSRunLoop mainRunLoop] addTimer:timer forMode:NSModalPanelRunLoopMode];
}

static int documentWindow(BOOL interactive) {
    [NSApplication sharedApplication];
    char path[] = "/tmp/mxe-window-XXXXXX";
    int fd = mkstemp(path);
    if (fd < 0) return 100;
    close(fd);
    NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSString *type = @"public.plain-text";
    NotesDocument *doc = [[NotesDocument alloc] initWithType:type error:NULL];
    doc.fileURL = url;
    doc.text = @"original";
    if (![doc writeToURL:url ofType:type error:NULL]) return 101;
    NSDocumentController *manager = NSDocumentController.sharedDocumentController;
    [manager addDocument:doc];
    [doc makeWindowControllers];
    [doc showWindows];
    NSWindowController *controller = doc.windowControllers.firstObject;
    NSWindow *window = controller.window;
    if (controller.document != doc || !window.visible) return 102;
    doc.text = @"edited";
    [doc updateChangeCount:NSChangeDone];
    answerPrompt(interactive, NO);
    [window performClose:nil];
    if (!window.visible || !doc.documentEdited || [manager documentForURL:url] != doc) return 103;
    NotesDocument *disk = [[NotesDocument alloc] initWithContentsOfURL:url ofType:type error:NULL];
    if (![disk.text isEqual:@"original"]) return 104;
    answerPrompt(interactive, YES);
    [window performClose:nil];
    if (window.visible || doc.documentEdited || controller.document || doc.windowControllers.count ||
        manager.documents.count) return 105;
    NotesDocument *again = [[NotesDocument alloc] initWithContentsOfURL:url ofType:type error:NULL];
    unlink(path);
    if (![again.text isEqual:@"edited"] || again.documentEdited) return 106;
    [manager addDocument:again];
    [again makeWindowControllers];
    [again showWindows];
    NSWindow *second = again.windowControllers.firstObject.window;
    if (!second.visible || second == window) return 107;
    [second performClose:nil];
    if (second.visible || manager.documents.count) return 108;
    return 0;
}

// Run only in the private namespace or a headless guest without clipboard sharing.
static int textClipboard(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 140)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextView *view = [[NSTextView alloc] initWithFrame:window.contentView.bounds];
    [window.contentView addSubview:view];
    [window makeKeyAndOrderFront:nil];
    NSString *piece = @"Björk 🎹";
    NSString *original = [NSString stringWithFormat:@"A %@ Z", piece];
    view.string = original;
    NSRange selection = NSMakeRange(2, piece.length);
    view.selectedRange = selection;
    if (!NSEqualRanges(view.selectedRange, selection)) return 110;
    [view copy:nil];
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    if (![[board stringForType:NSPasteboardTypeString] isEqual:piece] ||
        ![view.string isEqual:original]) return 111;
    [view cut:nil];
    if (![view.string isEqual:@"A  Z"] || !NSEqualRanges(view.selectedRange, NSMakeRange(2, 0))) return 112;
    [view paste:nil];
    if (![view.string isEqual:original] ||
        !NSEqualRanges(view.selectedRange, NSMakeRange(NSMaxRange(selection), 0))) return 113;
    [view selectAll:nil];
    [view paste:nil];
    if (![view.string isEqual:piece]) return 114;
    view.editable = NO;
    [view selectAll:nil];
    [view cut:nil];
    if (![view.string isEqual:piece]) return 115;
    [board clearContents];
    [window close];
    return 0;
}

static NSEvent *shortcut(NSEventModifierFlags flags) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags
            timestamp:0 windowNumber:0 context:nil characters:@"z" charactersIgnoringModifiers:@"z"
            isARepeat:NO keyCode:6];
}

static BOOL waitForText(NSTextView *view, NSString *expected, const char *marker) {
    return awaitInput(marker, ^BOOL{ return [view.string isEqual:expected]; });
}

// QEMU-only, with an isolated guest clipboard. The desktop text area owns
// selection during a drag. Verify it by pasting over one keyboard-selected letter.
static int editorInput(void) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 360, 200);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextView *view = [[NSTextView alloc] initWithFrame:frame];
    view.string = @"Björk";
    view.allowsUndo = YES;
    [window.contentView addSubview:view];
    window.initialFirstResponder = view;
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    NSApp.mainMenu = bar;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 180, NSMidY(screen) + 100)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!waitForText(view, @"Björkjörk", "editor input ready")) {
        fprintf(stderr, "paste result: %s\n", view.string.UTF8String);
        return 137;
    }
    if (!waitForText(view, @"Björk", "editor input pasted")) return 138;
    [window close];
    return 0;
}

// QEMU-only. Exercise the desktop clipboard in both directions without host sharing.
@interface FieldPasteTarget : NSObject
@property NSInteger calls;
@end
@implementation FieldPasteTarget
- (void)submit:(id)sender { self.calls++; }
@end

// Let the native field consume Ctrl+C. No focus change, further key-down
// or copy from the AppKit side should be necessary to read the result.
static int fieldSync(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 100)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 32, 280, 36)];
    [window.contentView addSubview:field];
    window.initialFirstResponder = field;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 160, NSMidY(screen) + 78)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    int result = 0;
    for (NSString *sample in @[@"Sample", @"ΩMünchen 🎹終", @"cut ß"]) {
        BOOL cut = [sample hasPrefix:@"cut "];
        field.stringValue = sample;
        [board clearContents];
        NSInteger before = board.changeCount;
        const char *label = cut ? "cut" : [sample isEqual:@"Sample"] ? "ascii" : "unicode";
        printf("field sync %s ready\n", label);
        fflush(stdout);
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:5];
        while ((board.changeCount == before || (cut && field.stringValue.length)) && end.timeIntervalSinceNow > 0) {
            NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                untilDate:[NSDate dateWithTimeIntervalSinceNow:.05] inMode:NSDefaultRunLoopMode dequeue:YES];
            if (event) [NSApp sendEvent:event];
        }
        BOOL valid = board.changeCount > before && [field.stringValue isEqual:(cut ? @"" : sample)] &&
            [[board stringForType:NSPasteboardTypeString] isEqual:sample] &&
            [[board dataForType:NSPasteboardTypeString] isEqual:[sample dataUsingEncoding:NSUTF8StringEncoding]];
        if (!valid) result = 235;
        printf("field sync %s %s\n", label, valid ? "ok" : "missing");
        fflush(stdout);
    }
    [board clearContents];
    [window close];
    return result;
}

// Native text area -> field -> area. LF survives in the pasteboard and
// disappears only when the single-line field accepts the paste.
static int mixedPaste(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 200)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextView *view = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 60, 360, 140)];
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(10, 10, 340, 36)];
    [window.contentView addSubview:view];
    [window.contentView addSubview:field];
    NSString *piece = @"Björk\n🎹終", *flat = @"Björk🎹終";
    NSString *original = @"Ω:Björk\n🎹終!", *cut = @"Ω:!", *joined = @"Ω:Björk🎹終!";
    NSRange selected = NSMakeRange(2, piece.length), caret = NSMakeRange(2, 0);
    view.string = original;
    view.allowsUndo = YES;
    field.stringValue = @"seed";
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [edit addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    NSApp.mainMenu = bar;
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:view];
    view.selectedRange = selected;
    [window display];
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    [board clearContents];
    if (!awaitInput("mixed copy", ^BOOL{ return [[board stringForType:NSPasteboardTypeString] isEqual:piece]; }) ||
        ![view.string isEqual:original] || !NSEqualRanges(view.selectedRange, selected)) return 236;
    // Force a distinct clipboard update for cut of the same selection.
    [board setString:@"sentinel" forType:NSPasteboardTypeString];
    if (!awaitInput("mixed cut", ^BOOL{ return [view.string isEqual:cut] &&
        [[board stringForType:NSPasteboardTypeString] isEqual:piece]; }) ||
        !NSEqualRanges(view.selectedRange, caret)) return 237;
    if (!waitForText(view, original, "mixed undo") || !NSEqualRanges(view.selectedRange, selected)) return 238;
    if (!waitForText(view, cut, "mixed redo") || !NSEqualRanges(view.selectedRange, caret)) return 239;
    [window makeFirstResponder:field];
    if (!awaitInput("mixed field", ^BOOL{ return [field.stringValue isEqual:flat]; })) return 240;
    if (!awaitInput("mixed back", ^BOOL{ return [field.stringValue isEqual:@"seed"]; }) ||
        ![view.string isEqual:cut]) return 241;
    if (!awaitInput("mixed forward", ^BOOL{ return [field.stringValue isEqual:flat]; })) return 242;
    if (!awaitInput("mixed return", ^BOOL{ return [[board stringForType:NSPasteboardTypeString] isEqual:flat]; })) return 243;
    [window makeFirstResponder:view];
    if (!waitForText(view, joined, "mixed paste") ||
        !NSEqualRanges(view.selectedRange, NSMakeRange(2 + flat.length, 0))) return 244;
    if (!waitForText(view, cut, "mixed revert") || !NSEqualRanges(view.selectedRange, caret)) return 245;
    if (!waitForText(view, joined, "mixed repeat") || ![field.stringValue isEqual:flat]) return 246;
    [board clearContents];
    [window close];
    return 0;
}

static int fieldPaste(void) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 100)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 32, 280, 36)];
    FieldPasteTarget *target = [FieldPasteTarget new];
    field.target = target;
    field.action = @selector(submit:);
    NSString *original = @"Ωaßc終", *replacement = @"München 🎹", *edited = @"ΩMünchen 🎹終";
    field.stringValue = original;
    [window.contentView addSubview:field];
    window.initialFirstResponder = field;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 160, NSMidY(screen) + 78)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    [board clearContents];
    if (![board setString:replacement forType:NSPasteboardTypeString]) return 227;
    if (!awaitInput("field paste ready", ^BOOL{ return [field.stringValue isEqual:edited]; })) return 228;
    NSUndoManager *editor = field.undoManager;
    if (target.calls || !editor.canUndo || editor == window.undoManager) return 229;
    if (!awaitInput("field paste undo", ^BOOL{ return [field.stringValue isEqual:original]; }) ||
        editor.canUndo || !editor.canRedo || target.calls) return 230;
    if (!awaitInput("field paste redo", ^BOOL{ return [field.stringValue isEqual:edited]; }) ||
        !editor.canUndo || editor.canRedo || target.calls) return 231;
    // Copy the entire native widget and paste it at the end. This verifies
    // both the desktop's actual text and its clipboard independently of AppKit.
    NSString *twice = [edited stringByAppendingString:edited];
    if (!awaitInput("field paste copy", ^BOOL{ return [field.stringValue isEqual:twice]; }) ||
        target.calls) return 232;
    if (!awaitInput("field paste restore", ^BOOL{ return [field.stringValue isEqual:edited]; }) ||
        target.calls) return 234;
    if (!awaitInput("field paste submit", ^BOOL{ return target.calls == 1; }) ||
        ![field.stringValue isEqual:edited] || editor.canUndo || field.undoManager != window.undoManager) return 233;
    [board clearContents];
    [window close];
    return 0;
}

static int pasteWindows(void) {
    [NSApplication sharedApplication];
    NSRect frame = NSMakeRect(0, 0, 260, 160);
    NSRect screen = NSScreen.mainScreen.frame;
    NSWindow *source = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    NSWindow *target = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    source.releasedWhenClosed = target.releasedWhenClosed = NO;
    source.title = @"Copy";
    target.title = @"Paste";
    [source setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 280, NSMidY(screen) + 108)];
    [target setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) + 20, NSMidY(screen) + 108)];
    NSTextView *left = [[NSTextView alloc] initWithFrame:frame];
    NSTextView *right = [[NSTextView alloc] initWithFrame:frame];
    NSString *sample = @"Björk 🎹";
    left.string = sample;
    [source.contentView addSubview:left];
    [target.contentView addSubview:right];
    [target makeKeyAndOrderFront:nil];
    [source makeKeyAndOrderFront:nil];
    [target display];
    [source display];
    NSPasteboard *board = [NSPasteboard generalPasteboard];
    [board clearContents];
    if (!awaitInput("paste windows ready", ^BOOL{
        return target.keyWindow && [[board stringForType:NSPasteboardTypeString] isEqual:sample];
    })) return 213;
    if (!waitForText(right, sample, "paste windows copied")) return 214;
    if (![left.string isEqual:sample] || source.keyWindow) return 215;
    [target close];
    [board clearContents];
    NSString *replacement = @"München";
    if (![board setString:replacement forType:NSPasteboardTypeString]) return 216;
    if (!waitForText(left, replacement, "paste windows return")) return 217;
    if (!source.keyWindow || target.visible) return 218;
    [board clearContents];
    [source close];
    return 0;
}

static int textUndo(BOOL interactive) {
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 540, 190)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextView *view = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 98, 180)];
    [window.contentView addSubview:view];
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:view];
    NSString *original = @"An editor wraps several short words onto the next line.";
    view.string = original;
    NSSize narrow = [view.layoutManager usedRectForTextContainer:view.textContainer].size;
    [view setFrameSize:NSMakeSize(530, 180)];
    NSSize wide = [view.layoutManager usedRectForTextContainer:view.textContainer].size;
    if (wide.height <= 0 || narrow.height < 2 * wide.height || narrow.width > 99 ||
        ![view.string isEqual:original]) return 120;

    NSUndoManager *undo = view.undoManager;
    if (!undo || undo != window.undoManager) return 121;
    undo.groupsByEvent = NO;
    NSRange range = [original rangeOfString:@"editor"];
    view.selectedRange = range;
    view.allowsUndo = YES;
    [view.textStorage addAttribute:NSForegroundColorAttributeName value:NSColor.redColor range:range];
    [undo beginUndoGrouping];
    [view insertText:@"🎹"];
    [undo endUndoGrouping];
    NSString *edited = @"An 🎹 wraps several short words onto the next line.";
    if (![view.string isEqual:edited] || !undo.canUndo) return 122;

    // Dispatch to the Edit submenu via the application's responder chain.
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    NSMenuItem *back = [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [edit addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    NSApp.mainMenu = bar;
    if (interactive) {
        [window display];
        if (!waitForText(view, original, "menu undo ready")) return 129;
        if (!waitForText(view, edited, "menu redo ready")) return 130;
        [window close];
        return 0;
    }
    back.enabled = NO;
    edit.autoenablesItems = NO;
    [NSApp sendEvent:shortcut(NSEventModifierFlagCommand)];
    if (![view.string isEqual:edited]) return 123;
    back.enabled = YES;
    [NSApp sendEvent:shortcut(NSEventModifierFlagCommand)];
    if (![view.string isEqual:original] || !NSEqualRanges(view.selectedRange, range) || !undo.canRedo) return 124;
    if (![[view.textStorage attribute:NSForegroundColorAttributeName atIndex:range.location
                       effectiveRange:NULL] isEqual:NSColor.redColor]) return 125;
    [NSApp sendEvent:shortcut(NSEventModifierFlagCommand | NSEventModifierFlagShift)];
    if (![view.string isEqual:edited] || !NSEqualRanges(view.selectedRange, NSMakeRange(5, 0))) return 126;
    view.string = @"new text";
    if (undo.canUndo || undo.canRedo) return 127;
    view.allowsUndo = NO;
    [view insertText:@"plain "];
    if (undo.canUndo || ![view.string isEqual:@"plain new text"]) return 128;
    [window close];
    return 0;
}

// Only run with a private /tmp or a disposable guest disk.
static int document(void) {
    [NSApplication sharedApplication];
    char path[] = "/tmp/mxe-notes-XXXXXX";
    int fd = mkstemp(path);
    if (fd < 0) return 70;
    close(fd);
    NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSString *type = @"public.plain-text";
    NSError *error = nil;
    NotesDocument *draft = [[NotesDocument alloc] initWithType:type error:&error];
    draft.text = @"Björk";
    if (![draft writeToURL:url ofType:type error:&error]) { unlink(path); return 71; }
    NotesDocument *doc = [[NotesDocument alloc] initWithContentsOfURL:url ofType:type error:&error];
    unlink(path);
    if (!doc || ![doc.text isEqual:draft.text] || ![doc.fileType isEqual:type] ||
        ![doc.displayName isEqual:url.lastPathComponent] || doc.documentEdited) return 72;
    if ([[NotesDocument alloc] initWithContentsOfURL:url ofType:type error:&error] || !error) return 73;
    NSDocumentController *controller = NSDocumentController.sharedDocumentController;
    [controller addDocument:doc];
    [controller addDocument:doc];
    if (controller.documents.count != 1 || [controller documentForURL:url] != doc) return 74;
    NSUndoManager *undo = doc.undoManager;
    undo.groupsByEvent = NO;
    [undo beginUndoGrouping];
    [doc replace:@"One"];
    [doc replace:@"Two"];
    [undo setActionName:@"Replace"];
    [undo endUndoGrouping];
    if (!doc.documentEdited || !undo.canUndo || ![undo.undoActionName isEqual:@"Replace"]) return 75;

    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    NSMenuItem *back = [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    NSMenuItem *forward = [edit addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    back.target = forward.target = doc;
    if ([bar performKeyEquivalent:shortcut(0)]) return 76;
    if (![bar performKeyEquivalent:shortcut(NSEventModifierFlagCommand)] || ![doc.text isEqual:draft.text] ||
        doc.documentEdited || !undo.canRedo) return 77;
    if (![bar performKeyEquivalent:shortcut(NSEventModifierFlagCommand | NSEventModifierFlagShift)] ||
        ![doc.text isEqual:@"Two"] || !doc.documentEdited) return 78;
    [doc close];
    if (controller.documents.count || undo.canUndo) return 79;
    return 0;
}

// A 10 ms, 1 kHz test signal. No device, output queue, file or audio unit.
extern UInt64 AudioGetCurrentHostTime(void);
extern UInt64 AudioConvertHostTimeToNanos(UInt64);
extern UInt64 AudioConvertNanosToHostTime(UInt64);
extern OSStatus AudioConverterConvertBuffer(Converter *, UInt32, const void *, UInt32 *, void *);

static int audio(void) {
    enum { frames = 480 };
    UInt64 start = AudioGetCurrentHostTime();
    UInt64 ticks = AudioConvertNanosToHostTime(10000000);
    UInt64 duration = AudioConvertHostTimeToNanos(ticks);
    if (!ticks || duration < 9999000 || duration > 10001000) return 81;
    Format mono = floats(48000, 1, false);
    Format stereo = {48000, 'lpcm', SIGNED | PACKED, 4, 1, 4, 2, 16, 0};
    float input[frames];
    for (int i = 0; i < frames; ++i) input[i] = .25f * sinf(i * (float)M_PI / 24);
    SInt16 output[frames * 2] = {0};
    Converter *converter = NULL;
    if (AudioConverterNew(&mono, &stereo, &converter)) return 82;
    UInt32 bytes = sizeof output;
    OSStatus status = AudioConverterConvertBuffer(converter, sizeof input, input, &bytes, output);
    if (AudioConverterDispose(converter) || status || bytes != sizeof output) return 83;
    if (output[12 * 2] != 8192 || output[36 * 2] != -8192) return 84;
    for (int i = 0; i < frames; ++i) {
        if (output[2 * i] != output[2 * i + 1] ||
            fabsf(output[2 * i] - input[i] * 32768.f) > 1.f) return 85;
    }
    if (AudioGetCurrentHostTime() < start) return 86;
    return 0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        int result = 2;
        if (!strcmp(argv[1], "gcd")) result = gcd();
        if (!strcmp(argv[1], "session")) result = session();
        if (!strcmp(argv[1], "panel")) result = panel();
        if (!strcmp(argv[1], "picker")) result = picker();
        if (!strcmp(argv[1], "scroll-table")) result = scrollTable();
        if (!strcmp(argv[1], "tables")) result = tables();
        if (!strcmp(argv[1], "split")) result = split(NO);
        if (!strcmp(argv[1], "drag")) result = split(YES);
        if (!strcmp(argv[1], "toolbar-close")) result = toolbarClose();
        if (!strcmp(argv[1], "document")) result = document();
        if (!strcmp(argv[1], "doc-window")) result = documentWindow(NO);
        if (!strcmp(argv[1], "doc-prompt")) result = documentWindow(YES);
        if (!strcmp(argv[1], "text-clipboard")) result = textClipboard();
        if (!strcmp(argv[1], "resize-input")) result = resizeInput();
        if (!strcmp(argv[1], "panel-input")) result = panelInput();
        if (!strcmp(argv[1], "window-input")) result = windowInput(NO);
        if (!strcmp(argv[1], "tab-drop")) result = windowInput(YES);
        if (!strcmp(argv[1], "large-input")) result = largeInput();
        if (!strcmp(argv[1], "sort-input")) result = sortInput(NO);
        if (!strcmp(argv[1], "outline-sort")) result = sortInput(YES);
        if (!strcmp(argv[1], "pane-input")) result = paneInput();
        if (!strcmp(argv[1], "field-sync")) result = fieldSync();
        if (!strcmp(argv[1], "mixed-paste")) result = mixedPaste();
        if (!strcmp(argv[1], "field-paste")) result = fieldPaste();
        if (!strcmp(argv[1], "paste-windows")) result = pasteWindows();
        if (!strcmp(argv[1], "editor-input")) result = editorInput();
        if (!strcmp(argv[1], "text-undo")) result = textUndo(NO);
        if (!strcmp(argv[1], "menu-keys")) result = textUndo(YES);
        if (!strcmp(argv[1], "audio")) result = audio();
        if (!result) printf("PASS %s\n", argv[1]);
        return result;
    }
}
