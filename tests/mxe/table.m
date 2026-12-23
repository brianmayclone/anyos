// Tables and trees. Without arguments: checks that need no desktop. With
// "window": a table and a tree, used by tests/compat/mxe_table.py.
#import <AppKit/AppKit.h>
#include <objc/message.h>
#include <stdio.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

@interface People : NSObject <NSTableViewDataSource, NSTableViewDelegate>
@property (strong) NSMutableArray<NSMutableDictionary *> *rows;
@property int changes, refused, sorts, doubles, clicks;
@property BOOL quiet;
@end
@implementation People
- (instancetype)init { if ((self = [super init])) { self.rows = [NSMutableArray array]; for (NSArray *a in @[@[@"Bärbel", @31, @YES], @[@"Anton", @7, @NO], @[@"Clara", @120, @YES]]) [self.rows addObject:[@{@"name": a[0], @"age": a[1], @"on": a[2]} mutableCopy]]; for (int i = 1; i <= 30; i++) [self.rows addObject:[@{@"name": [NSString stringWithFormat:@"Row %02d", i], @"age": @(200 + i), @"on": @NO} mutableCopy]]; } return self; }
- (NSInteger)numberOfRowsInTableView:(NSTableView *)t { return (NSInteger)self.rows.count; }
- (id)tableView:(NSTableView *)t objectValueForTableColumn:(NSTableColumn *)c row:(NSInteger)r { return self.rows[(NSUInteger)r][c.identifier]; }
- (void)tableView:(NSTableView *)t setObjectValue:(id)v forTableColumn:(NSTableColumn *)c row:(NSInteger)r { self.rows[(NSUInteger)r][c.identifier] = v; if (!self.quiet) { printf("set %s of %ld to %s\n", c.identifier.UTF8String, (long)r, [v description].UTF8String); fflush(stdout); } }
- (void)tableView:(NSTableView *)t sortDescriptorsDidChange:(NSArray *)o { self.sorts++; [self.rows sortUsingDescriptors:t.sortDescriptors]; [t reloadData]; if (!self.quiet) { printf("first %s\n", [self.rows[0][@"name"] UTF8String]); fflush(stdout); } }
- (BOOL)tableView:(NSTableView *)t shouldSelectRow:(NSInteger)r { if (r == 4) { self.refused++; return NO; } return YES; }
- (void)tableViewSelectionDidChange:(NSNotification *)n { NSTableView *t = n.object; self.changes++; if (!self.quiet) { printf("selected %ld of %ld\n", (long)t.selectedRow, (long)t.numberOfSelectedRows); fflush(stdout); } }
- (void)click:(NSTableView *)t { self.clicks++; }
- (void)open:(NSTableView *)t { self.doubles++; if (!self.quiet) { printf("open %ld\n", (long)t.clickedRow); fflush(stdout); } }
@end

@interface Files : NSObject <NSOutlineViewDataSource, NSOutlineViewDelegate>
@property (strong) NSArray *roots;
@property BOOL quiet; @property int opened;
@end
@implementation Files
- (instancetype)init { if ((self = [super init])) self.roots = @[@{@"name": @"Documents", @"in": @[@{@"name": @"Letter"}, @{@"name": @"Old", @"in": @[@{@"name": @"Draft"}]}]}, @{@"name": @"Music", @"in": @[@{@"name": @"Song"}]}, @{@"name": @"Readme"}]; return self; }
- (NSArray *)in:(NSDictionary *)i { return i ? i[@"in"] : self.roots; }
- (NSInteger)outlineView:(NSOutlineView *)o numberOfChildrenOfItem:(id)i { return (NSInteger)[self in:i].count; }
- (id)outlineView:(NSOutlineView *)o child:(NSInteger)n ofItem:(id)i { return [self in:i][(NSUInteger)n]; }
- (BOOL)outlineView:(NSOutlineView *)o isItemExpandable:(id)i { return i[@"in"] != nil; }
// The views of the cells come from the program here.
- (NSView *)outlineView:(NSOutlineView *)o viewForTableColumn:(NSTableColumn *)c item:(id)i { NSTableCellView *v = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 100, 17)]; NSTextField *f = [NSTextField labelWithString:i[@"name"]]; [v addSubview:f]; v.textField = f; return v; }
- (void)outlineViewItemDidExpand:(NSNotification *)n { self.opened++; if (!self.quiet) { printf("expanded %s\n", [n.userInfo[@"NSObject"][@"name"] UTF8String]); fflush(stdout); } }
- (void)outlineViewItemDidCollapse:(NSNotification *)n { if (!self.quiet) { printf("collapsed %s\n", [n.userInfo[@"NSObject"][@"name"] UTF8String]); fflush(stdout); } }
- (void)outlineViewSelectionDidChange:(NSNotification *)n { NSOutlineView *o = n.object; if (!self.quiet) { printf("item %s\n", [[o itemAtRow:o.selectedRow][@"name"] UTF8String]); fflush(stdout); } }
@end

static NSTableView *table(People *p) {
  NSTableView *t = [[NSTableView alloc] initWithFrame:NSMakeRect(0, 0, 300, 200)]; NSArray *k = @[@"name", @"age", @"on"], *n = @[@"Name", @"Age", @"On"]; int w[] = {130, 60, 50};
  for (NSUInteger i = 0; i < 3; i++) { NSTableColumn *c = [[NSTableColumn alloc] initWithIdentifier:k[i]]; c.title = n[i]; c.width = w[i]; c.minWidth = 20; if (i < 2) c.sortDescriptorPrototype = [NSSortDescriptor sortDescriptorWithKey:k[i] ascending:YES]; if (i == 1) { c.editable = NO; [c.dataCell setAlignment:NSTextAlignmentRight]; } if (i == 2) c.dataCell = [NSButtonCell new]; [t addTableColumn:c]; }
  t.dataSource = p; t.delegate = p; t.target = p; t.action = @selector(click:); t.doubleAction = @selector(open:); t.allowsMultipleSelection = YES; return t;
}
static NSOutlineView *tree(Files *f) { NSOutlineView *o = [[NSOutlineView alloc] initWithFrame:NSMakeRect(0, 0, 180, 200)]; NSTableColumn *c = [[NSTableColumn alloc] initWithIdentifier:@"name"]; c.title = @"File"; [o addTableColumn:c]; o.outlineTableColumn = c; o.headerView = nil; o.dataSource = f; o.delegate = f; [o reloadData]; return o; }

// What the desktop reports: the text is order, triangle, column, rows, cell.
typedef struct { int32_t kind; uint32_t window; int32_t v[6]; } Event;
static void use(NSTableView *t, int what, int row, NSString *text) { Event e = {11, 0, {what, row}}; ((void (*)(id, SEL, const Event *, id))objc_msgSend)(t, NSSelectorFromString(@"_used:text:"), &e, text); }
enum { CLICK = 1, CHANGE, SUBMIT };

static void tables(void) {
  static People *p; p = [People new]; p.quiet = YES; NSTableView *t = table(p);
  CHECK(t.numberOfRows == 33 && t.numberOfColumns == 3 && t.selectedRow == -1); CHECK([t columnWithIdentifier:@"age"] == 1 && [t columnWithIdentifier:@"x"] == -1); CHECK([t tableColumnWithIdentifier:@"on"].tableView == t);
  [t selectRowIndexes:[NSIndexSet indexSetWithIndex:2] byExtendingSelection:NO]; CHECK(t.selectedRow == 2 && p.changes == 1); [t selectRowIndexes:[NSIndexSet indexSetWithIndex:5] byExtendingSelection:YES]; CHECK(t.numberOfSelectedRows == 2 && p.changes == 2); [t selectRowIndexes:[NSIndexSet indexSetWithIndex:99] byExtendingSelection:YES]; CHECK(t.numberOfSelectedRows == 2 && p.changes == 2);
  [p.rows removeObjectAtIndex:0]; [t removeRowsAtIndexes:[NSIndexSet indexSetWithIndex:0] withAnimation:0]; CHECK(t.numberOfRows == 32 && [t isRowSelected:1] && [t isRowSelected:4] && p.changes == 2);
  [t deselectAll:nil]; CHECK(t.selectedRow == -1 && p.changes == 3);
  use(t, CHANGE, 1, @"-1 -1 0 1-1,\x1e"); CHECK(t.selectedRow == 1 && p.changes == 4); use(t, CLICK, 1, @"-1 -1 0 1-1,\x1e"); CHECK(p.clicks == 1 && t.clickedRow == 1 && t.clickedColumn == 0 && p.changes == 4);
  use(t, CHANGE, 4, @"-1 -1 0 4-4,\x1e"); CHECK(p.refused == 1 && t.selectedRow == 1); use(t, CHANGE, 3, @"-1 -1 0 0-3,\x1e"); CHECK(t.numberOfSelectedRows == 4); use(t, CHANGE, 3, @"-1 -1 0 0-3000000,\x1e"); CHECK(t.numberOfSelectedRows <= 4); use(t, CHANGE, 3, @"nonsense"); CHECK(t.numberOfSelectedRows <= 4);
  use(t, CHANGE, 0, @"5 -1 0 \x1e"); CHECK(p.sorts == 1 && [p.rows[0][@"name"] isEqual:@"Anton"]); use(t, CHANGE, 0, @"6 -1 0 \x1e"); CHECK(p.sorts == 2 && [p.rows[0][@"name"] isEqual:@"Row 30"]); CHECK(t.sortDescriptors.count == 1 && !t.sortDescriptors[0].ascending); int clicks = p.clicks; use(t, CLICK, 0, @"6 -1 0 \x1e"); CHECK(p.clicks == clicks); use(t, CLICK, 0, @"6 -1 2 \x1e"); CHECK([p.rows[0][@"on"] boolValue]);
  use(t, SUBMIT, 0, @"6 -1 1 \x1e""231"); CHECK(p.doubles == 1); t.rowHeight = 28; CHECK([t rowAtPoint:NSMakePoint(5, 28 + 30 * 2 + 1)] == 2 && NSEqualRects([t rectOfRow:2], NSMakeRect(0, 28 + 60, 300, 30)) && [t rowAtPoint:NSMakePoint(5, 3)] == -1);
  NSScrollView *s = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 250, 120)]; s.documentView = t; CHECK(s.documentView == t && NSEqualSizes(t.frame.size, NSMakeSize(250, 120))); [s setFrameSize:NSMakeSize(400, 300)]; CHECK(NSEqualSizes(t.frame.size, NSMakeSize(400, 300)));
}
static void trees(void) {
  static Files *f; f = [Files new]; f.quiet = YES; NSOutlineView *o = tree(f); id documents = f.roots[0], old = documents[@"in"][1];
  CHECK(o.numberOfRows == 3 && [o levelForRow:0] == 0 && [o isExpandable:documents] && ![o isExpandable:f.roots[2]]); [o selectRowIndexes:[NSIndexSet indexSetWithIndex:1] byExtendingSelection:NO];
  use(o, CHANGE, 0, @"-1 0 0 1-1,\x1e"); CHECK(o.numberOfRows == 5 && f.opened == 1 && [o isItemExpanded:documents]); CHECK([o itemAtRow:o.selectedRow] == f.roots[1] && o.selectedRow == 3); CHECK([o levelForItem:old] == 1 && [o parentForItem:old] == documents && [o childIndexForItem:old] == 1 && [o rowForItem:old] == 2);
  [o expandItem:nil expandChildren:YES]; CHECK(o.numberOfRows == 7 && [o levelForRow:3] == 2); [o collapseItem:documents]; CHECK(o.numberOfRows == 4 && o.selectedRow == 1 && [o rowForItem:old] == -1); [o expandItem:documents]; CHECK(o.numberOfRows == 7); // what was open inside stays open
  [o expandItem:f.roots[2]]; CHECK(![o isItemExpanded:f.roots[2]]);
}

@interface Demo : NSObject <NSApplicationDelegate>
@property (strong) NSWindow *window; @property (strong) People *people; @property (strong) Files *files;
@end
@implementation Demo
- (NSScrollView *)scroll:(NSView *)v at:(NSRect)r { NSScrollView *s = [[NSScrollView alloc] initWithFrame:r]; s.documentView = v; [self.window.contentView addSubview:s]; return s; }
- (void)applicationDidFinishLaunching:(NSNotification *)n {
  self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 540, 260) styleMask:15 backing:NSBackingStoreBuffered defer:NO]; self.window.title = @"Tables"; self.people = [People new]; self.files = [Files new];
  [self scroll:table(self.people) at:NSMakeRect(10, 10, 320, 240)]; [self scroll:tree(self.files) at:NSMakeRect(340, 10, 190, 240)]; [self.window center]; [self.window makeKeyAndOrderFront:nil]; puts("tables ready"); fflush(stdout);
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)a { return YES; }
@end

int main(int argc, char **argv) { @autoreleasepool {
  static Demo *d; [NSApplication sharedApplication]; if (argc > 1) { d = [Demo new]; NSApp.delegate = d; [NSApp run]; return 0; }
  tables(); trees(); printf("%d checks, %d failures\n", checks, failures); return failures != 0;
} }
