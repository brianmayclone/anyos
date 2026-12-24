// Dragging and pasteboards. Without arguments: checks that need no desktop. With
// "window": a view that takes files and gives one away, and a table that takes
// them between its rows, used by tests/compat/mxe_drag.py.
#import <AppKit/AppKit.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; printf("FAIL %d: %s\n", __LINE__, #__VA_ARGS__); } } while (0)
static void say(NSString *s) { printf("%s\n", s.UTF8String); fflush(stdout); }

@interface Keeper : NSObject
@property int asked;
@end
@implementation Keeper
- (void)pasteboard:(NSPasteboard *)p provideDataForType:(NSString *)t { self.asked++; [p setString:@"late" forType:t]; }
- (void)pasteboard:(NSPasteboard *)p item:(NSPasteboardItem *)i provideDataForType:(NSString *)t { self.asked++; [i setString:[@"of " stringByAppendingString:t] forType:t]; }
@end

static void pasteboards(void) {
  NSPasteboard *p = [NSPasteboard pasteboardWithUniqueName]; NSURL *a = [NSURL fileURLWithPath:@"/tmp/a b.txt"], *b = [NSURL fileURLWithPath:@"/tmp/ä.txt"];
  [p clearContents]; CHECK([p writeObjects:@[a, b]]); CHECK(p.pasteboardItems.count == 2);
  NSArray *f = [p propertyListForType:NSFilenamesPboardType]; CHECK([f isEqual:(@[@"/tmp/a b.txt", @"/tmp/ä.txt"])]); if (f.count == 2) printf("%lu %s\n", (unsigned long)[f[1] length], [f[1] UTF8String]); else puts(f.description.UTF8String);
  CHECK([[p readObjectsForClasses:@[NSURL.class] options:nil] isEqual:(@[a, b])]); CHECK([p.types containsObject:NSFilenamesPboardType]);
  CHECK([[p stringForType:NSPasteboardTypeFileURL] isEqual:a.absoluteString]);
  [p clearContents]; CHECK(p.types.count == 0 && ![p dataForType:NSFilenamesPboardType]); CHECK([p setPropertyList:@[@"/x", @"/y"] forType:NSFilenamesPboardType]); CHECK(p.pasteboardItems.count == 2);
  CHECK([[p.pasteboardItems[1] stringForType:NSPasteboardTypeFileURL] isEqual:@"file:///y"]);
  Keeper *k = [Keeper new]; [p declareTypes:@[NSPasteboardTypeString] owner:k]; CHECK(k.asked == 0 && [p.types containsObject:NSPasteboardTypeString]); CHECK([[p stringForType:NSPasteboardTypeString] isEqual:@"late"]); [p stringForType:NSPasteboardTypeString]; CHECK(k.asked == 1);
  NSPasteboardItem *i = [NSPasteboardItem new]; [i setDataProvider:k forTypes:@[@"org.test.a", @"org.test.b"]]; [p clearContents]; CHECK([p writeObjects:@[i]]); CHECK(k.asked == 1 && i.types.count == 2); CHECK([[p stringForType:@"org.test.b"] isEqual:@"of org.test.b"]); CHECK(k.asked == 2);
  NSPasteboard *q = [NSPasteboard pasteboardWithUniqueName]; CHECK([q writeObjects:p.pasteboardItems]); CHECK([[q stringForType:@"org.test.a"] isEqual:@"of org.test.a"]); CHECK(p.pasteboardItems.count == 1);
  [p clearContents]; [p writeObjects:@[@"see http://x.org"]]; CHECK([[p readObjectsForClasses:@[NSString.class] options:nil] isEqual:@[@"see http://x.org"]]); CHECK(![p canReadObjectForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}]);
  NSInteger n = p.changeCount; [p clearContents]; CHECK(p.changeCount > n);
}

@interface Target : NSView <NSDraggingSource>
@property NSPoint down;
@property BOOL old;
@end
@implementation Target
- (void)drawRect:(NSRect)r { [(self.old ? NSColor.systemOrangeColor : NSColor.systemTealColor) set]; NSRectFill(self.bounds); }
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)i { NSPoint p = [self convertPoint:i.draggingLocation fromView:nil]; say([NSString stringWithFormat:@"entered %d,%d mask %lu own %d", (int)p.x, (int)p.y, (unsigned long)(i.draggingSourceOperationMask & 0xffff), i.draggingSource != nil]); return NSDragOperationCopy; }
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)i { return [self convertPoint:i.draggingLocation fromView:nil].x < 20 ? NSDragOperationNone : NSDragOperationCopy; }
- (void)draggingExited:(id<NSDraggingInfo>)i { say(@"exited"); }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)i { NSPasteboard *p = i.draggingPasteboard; NSArray *f = [p propertyListForType:NSFilenamesPboardType]; say([NSString stringWithFormat:@"dropped %@", f ? [f componentsJoinedByString:@"|"] : [p stringForType:NSPasteboardTypeString]]); return YES; }
- (void)mouseDown:(NSEvent *)e { self.down = e.locationInWindow; }
- (void)mouseUp:(NSEvent *)e { say(@"up"); }
- (void)mouseDragged:(NSEvent *)e {
  if (hypot(e.locationInWindow.x - self.down.x, e.locationInWindow.y - self.down.y) < 6) return; NSImage *m = [NSImage imageWithSize:NSMakeSize(64, 32) flipped:NO drawingHandler:^BOOL(NSRect r) { [NSColor.systemPinkColor set]; NSRectFill(r); return YES; }];
  NSURL *f = [NSURL fileURLWithPath:@"/Users/Shared/mxe/given.txt"]; NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
  if (self.old) { NSPasteboard *b = [NSPasteboard pasteboardWithName:NSPasteboardNameDrag]; [b clearContents]; [b writeObjects:@[@"old text"]]; [self dragImage:m at:p offset:NSZeroSize event:e pasteboard:b source:self slideBack:YES]; say(@"dragImage returned"); return; }
  NSDraggingItem *i = [[NSDraggingItem alloc] initWithPasteboardWriter:f]; [i setDraggingFrame:NSMakeRect(p.x - 32, p.y - 16, 64, 32) contents:m]; if ([self beginDraggingSessionWithItems:@[i] event:e source:self]) say(@"began");
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)s sourceOperationMaskForDraggingContext:(NSDraggingContext)c { return NSDragOperationCopy; }
- (void)draggingSession:(NSDraggingSession *)s endedAtPoint:(NSPoint)p operation:(NSDragOperation)o { say([NSString stringWithFormat:@"ended %lu", (unsigned long)o]); }
@end

@interface List : NSObject <NSTableViewDataSource, NSTableViewDelegate>
@property (strong) NSMutableArray<NSString *> *rows;
@end
@implementation List
- (NSInteger)numberOfRowsInTableView:(NSTableView *)t { return (NSInteger)self.rows.count; }
- (NSView *)tableView:(NSTableView *)t viewForTableColumn:(NSTableColumn *)c row:(NSInteger)r { NSTableCellView *v = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 200, 30)]; for (int k = 0; k < 2; k++) { NSTextField *f = [NSTextField labelWithString:k ? @"row" : self.rows[(NSUInteger)r]]; f.frame = NSMakeRect(8 + 90 * k, 6, 80, 18); [v addSubview:f]; } return v; }
- (CGFloat)tableView:(NSTableView *)t heightOfRow:(NSInteger)r { return 38; }
- (id)tableView:(NSTableView *)t pasteboardWriterForRow:(NSInteger)r { return self.rows[(NSUInteger)r]; }
- (NSDragOperation)tableView:(NSTableView *)t validateDrop:(id<NSDraggingInfo>)i proposedRow:(NSInteger)r proposedDropOperation:(NSTableViewDropOperation)o { if (o == NSTableViewDropOn) [t setDropRow:r dropOperation:NSTableViewDropAbove]; return i.draggingSource == t ? NSDragOperationMove : NSDragOperationCopy; }
- (BOOL)tableView:(NSTableView *)t acceptDrop:(id<NSDraggingInfo>)i row:(NSInteger)r dropOperation:(NSTableViewDropOperation)o {
  NSString *s = [i.draggingPasteboard stringForType:NSPasteboardTypeString], *f = [[i.draggingPasteboard propertyListForType:NSFilenamesPboardType] firstObject]; if (i.draggingSource == t) { NSUInteger was = [self.rows indexOfObject:s]; [self.rows removeObjectAtIndex:was]; if (r > (NSInteger)was) r--; } else s = f ? f.lastPathComponent : s;
  [self.rows insertObject:s atIndex:(NSUInteger)r]; [t reloadData]; say([@"rows " stringByAppendingString:[self.rows componentsJoinedByString:@" "]]); return YES;
}
@end

int main(int argc, char **argv) { @autoreleasepool {
  if (argc < 2) { pasteboards(); printf("drag: %d checks, %d failures\n", checks, failures); return failures != 0; }
  [NSApplication sharedApplication]; NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(500, 300, 420, 260) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; w.title = @"MXE Drag";
  Target *a = [[Target alloc] initWithFrame:NSMakeRect(10, 140, 180, 110)], *b = [[Target alloc] initWithFrame:NSMakeRect(10, 10, 180, 110)]; b.old = YES; [a registerForDraggedTypes:@[NSPasteboardTypeFileURL, NSPasteboardTypeString]]; [w.contentView addSubview:a]; [w.contentView addSubview:b];
  NSScrollView *s = [[NSScrollView alloc] initWithFrame:NSMakeRect(200, 10, 210, 240)]; NSTableView *t = [[NSTableView alloc] initWithFrame:NSMakeRect(0, 0, 200, 240)]; t.headerView = nil; NSTableColumn *c = [[NSTableColumn alloc] initWithIdentifier:@"a"]; c.width = 200; [t addTableColumn:c]; static List *l; l = [List new]; l.rows = [@[@"one", @"two", @"three"] mutableCopy]; t.dataSource = l; t.delegate = l; [t registerForDraggedTypes:@[NSPasteboardTypeString, NSFilenamesPboardType]]; s.documentView = t; [w.contentView addSubview:s];
  [w makeKeyAndOrderFront:nil]; say(@"ready"); [NSApp run];
} return 0; }
