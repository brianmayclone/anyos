// Small, independent ARM64 framework checks. Run under an isolated MXE host.
#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
#include <stdio.h>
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

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        int result = 2;
        if (!strcmp(argv[1], "gcd")) result = gcd();
        if (!strcmp(argv[1], "session")) result = session();
        if (!strcmp(argv[1], "panel")) result = panel();
        if (!strcmp(argv[1], "picker")) result = picker();
        if (!strcmp(argv[1], "tables")) result = tables();
        if (!result) printf("PASS %s\n", argv[1]);
        return result;
    }
}
