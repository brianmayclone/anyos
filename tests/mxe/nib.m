// Interface files. The test writes one by itself, so that it needs no file of
// another program.
#import <AppKit/AppKit.h>
#include <stdio.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

// ---- Writer of the compact format

@interface Ref : NSObject
@property NSUInteger at;
@end
@implementation Ref
@end
static NSMutableArray *objects; // class, key, value, key, value, ...
static Ref *ref(NSUInteger i) { Ref *r = [Ref new]; r.at = i; return r; }
static Ref *add(NSArray *o) { [objects addObject:[o mutableCopy]]; return ref(objects.count - 1); }
static Ref *text(NSString *s) { return add(@[@"NSString", @"NS.bytes", [s dataUsingEncoding:NSUTF8StringEncoding]]); }
static Ref *list(NSString *type, NSArray *members) { NSMutableArray *o = [NSMutableArray arrayWithObject:type]; for (id m in members) { [o addObject:@"UINibEncoderEmptyKey"]; [o addObject:m]; } return add(o); }
static void set(Ref *r, NSString *k, id v) { [objects[r.at] addObject:k]; [objects[r.at] addObject:v]; }
static void word(NSMutableData *d, NSUInteger v) { uint32_t x = (uint32_t)v; [d appendBytes:&x length:4]; }
static void number(NSMutableData *d, NSUInteger v) { do { uint8_t c = v & 127; v >>= 7; if (!v) c |= 128; [d appendBytes:&c length:1]; } while (v); }
static NSUInteger place(NSMutableArray *names, NSString *n) { NSUInteger i = [names indexOfObject:n]; if (i == NSNotFound) { i = names.count; [names addObject:n]; } return i; }
static NSData *archive(void) {
  NSMutableArray *keys = [NSMutableArray array], *classes = [NSMutableArray array]; NSMutableData *o = [NSMutableData data], *k = [NSMutableData data], *v = [NSMutableData data], *c = [NSMutableData data]; NSUInteger values = 0;
  for (NSArray *x in objects) {
    number(o, place(classes, x[0])); number(o, values); number(o, x.count / 2); values += x.count / 2;
    for (NSUInteger i = 1; i < x.count; i += 2) {
      id w = x[i + 1]; number(v, place(keys, x[i])); uint8_t kind;
      if ([w isKindOfClass:[Ref class]]) { kind = 10; [v appendBytes:&kind length:1]; word(v, [w at]); }
      else if ([w isKindOfClass:[NSData class]]) { kind = 8; [v appendBytes:&kind length:1]; number(v, [w length]); [v appendData:w]; }
      else if ([w isKindOfClass:[NSNull class]]) { kind = 9; [v appendBytes:&kind length:1]; }
      else if (!strcmp([w objCType], "d")) { kind = 7; double n = [w doubleValue]; [v appendBytes:&kind length:1]; [v appendBytes:&n length:8]; }
      else { kind = 2; [v appendBytes:&kind length:1]; word(v, (NSUInteger)[w longLongValue]); }
    }
  }
  for (NSString *s in keys) { number(k, s.length); [k appendBytes:s.UTF8String length:s.length]; }
  for (NSString *s in classes) { number(c, s.length + 1); number(c, 0); [c appendBytes:s.UTF8String length:s.length + 1]; }
  NSMutableData *all = [NSMutableData dataWithBytes:"NIBArchive" length:10]; word(all, 1); word(all, 9); NSUInteger at = 50;
  word(all, objects.count); word(all, at); at += o.length; word(all, keys.count); word(all, at); at += k.length; word(all, values); word(all, at); at += v.length; word(all, classes.count); word(all, at);
  [all appendData:o]; [all appendData:k]; [all appendData:v]; [all appendData:c]; return all;
}

// The same objects as a keyed archive, the format for older systems.
extern const struct __CFKeyedArchiverUID *_CFKeyedArchiverUIDCreate(CFAllocatorRef a, uint32_t n);
static id uid(NSUInteger n) { return CFBridgingRelease((CFTypeRef)_CFKeyedArchiverUIDCreate(NULL, (uint32_t)n)); }
static NSData *keyed(void) {
  NSMutableArray *all = [NSMutableArray arrayWithObject:@"$null"], *classes = [NSMutableArray array]; NSDictionary *top = nil;
  for (NSArray *x in objects) {
    if ([x[0] isEqual:@"NSString"]) { [all addObject:[[NSString alloc] initWithData:x[2] encoding:NSUTF8StringEncoding]]; continue; }
    NSMutableDictionary *d = [NSMutableDictionary dictionary]; NSMutableArray *members = [NSMutableArray array]; if ([x[0] hasSuffix:@"Array"]) d[@"NS.objects"] = members;
    for (NSUInteger i = 1; i < x.count; i += 2) { id v = x[i + 1]; if ([v isKindOfClass:[Ref class]]) v = uid([v at] + 1); else if (v == NSNull.null) v = uid(0); if ([x[i] isEqual:@"UINibEncoderEmptyKey"]) [members addObject:v]; else d[x[i]] = v; }
    if (!top) top = [d copy]; d[@"$class"] = uid(objects.count + 1 + place(classes, x[0])); [all addObject:d];
  }
  for (NSString *n in classes) [all addObject:@{@"$classname": n, @"$classes": @[n, @"NSObject"]}];
  return [NSPropertyListSerialization dataWithPropertyList:@{@"$archiver": @"NSKeyedArchiver", @"$version": @100000, @"$top": top, @"$objects": all} format:NSPropertyListBinaryFormat_v1_0 options:0 error:NULL];
}

// ---- The classes the file names

@interface Panel : NSView
@end
@implementation Panel
@end
@interface Controller : NSObject
@property (strong) NSWindow *window;
@property (assign) NSTextField *field;
@property (assign) Panel *panel;
@property int awake, pressed;
@end
@interface Loading : NSWindowController @property int times; @end
@implementation Loading - (void)loadWindow { self.times++; } @end
@implementation Controller
- (void)awakeFromNib { self.awake++; CHECK(self.window && self.field); }
- (void)press:(id)s { self.pressed++; }
@end

static Ref *view(NSString *type, NSString *frame, Ref *cell) { Ref *r = add(@[type, @"NSFrame", text(frame), @"NSvFlags", @0x100]); if (cell) set(r, @"NSCell", cell); return r; }
static NSData *file(void) {
  objects = [NSMutableArray array]; Ref *root = add(@[@"NSObject"]), *data = add(@[@"NSIBObjectData"]), *owner = add(@[@"NSCustomObject", @"NSClassName", text(@"Controller")]); set(root, @"IB.objectdata", data);
  Ref *button = view(@"NSButton", @"{{20, 20}, {90, 30}}", add(@[@"NSButtonCell", @"NSCellFlags", @0x04000000, @"NSButtonFlags", @0x00800000, @"NSAuxButtonType", @7, @"NSContents", text(@"Press")]));
  Ref *check = view(@"NSButton", @"{{20, 60}, {90, 20}}", add(@[@"NSButtonCell", @"NSCellFlags", @((int32_t)0x80000000), @"NSAuxButtonType", @3, @"NSContents", text(@"Check")]));
  Ref *field = view(@"NSTextField", @"{{20, 90}, {200, 24}}", add(@[@"NSTextFieldCell", @"NSCellFlags", @0x10600000, @"NSContents", text(@"Grüße"), @"NSPlaceholderString", text(@"Name")]));
  Ref *off = view(@"NSTextField", @"{{20, 120}, {200, 24}}", add(@[@"NSTextFieldCell", @"NSCellFlags", @0x20000000, @"NSContents", text(@"Off")]));
  Ref *menu = add(@[@"NSMenu", @"NSTitle", text(@"")]), *second = add(@[@"NSMenuItem", @"NSTitle", text(@"Second"), @"NSTag", @7]);
  // An item can have a picture only, and then has no title.
  set(menu, @"NSMenuItems", list(@"NSArray", @[add(@[@"NSMenuItem", @"NSTitle", text(@"First")]), second, add(@[@"NSMenuItem"])]));
  Ref *popup = view(@"NSPopUpButton", @"{{120, 20}, {120, 30}}", add(@[@"NSPopUpButtonCell", @"NSMenu", menu, @"NSMenuItem", second]));
  Ref *stepper = view(@"NSStepper", @"{{250, 20}, {20, 30}}", add(@[@"NSStepperCell", @"NSValue", @4.0, @"NSMinValue", @1.0, @"NSMaxValue", @9.0, @"NSIncrement", @2.0]));
  Ref *parts = view(@"NSSegmentedControl", @"{{250, 60}, {120, 24}}", add(@[@"NSSegmentedCell", @"NSSelectedSegment", @1, @"NSSegmentImages", list(@"NSArray", @[add(@[@"NSSegmentItem", @"NSSegmentItemLabel", text(@"A")]), add(@[@"NSSegmentItem", @"NSSegmentItemLabel", text(@"B")])])]));
  Ref *one = add(@[@"NSTabViewItem", @"NSLabel", text(@"One"), @"NSView", view(@"NSView", @"{{0, 0}, {10, 10}}", nil)]), *two = add(@[@"NSTabViewItem", @"NSLabel", text(@"Two"), @"NSView", view(@"NSView", @"{{0, 0}, {10, 10}}", nil)]);
  Ref *tabs = view(@"NSTabView", @"{{20, 150}, {200, 100}}", nil); set(tabs, @"NSTabViewItems", list(@"NSMutableArray", @[one, two])); set(tabs, @"NSSelectedTabViewItem", two);
  Ref *panel = add(@[@"NSCustomView", @"NSClassName", text(@"Panel"), @"NSFrame", text(@"{{250, 150}, {60, 50}}"), @"NSvFlags", @0x112]);
  Ref *strange = view(@"NSNobodyKnowsThisView", @"{{320, 150}, {30, 30}}", nil);
  Ref *matrix = view(@"NSMatrix", @"{{220, 210}, {170, 60}}", nil);
  NSMutableArray *cells = [NSMutableArray array];
  for (int i = 0; i < 6; i++)
    [cells addObject:add(@[@"NSButtonCell", @"NSTag", @(21 + i), @"NSContents", text(@"Option")])];
  set(matrix, @"NSCells", list(@"NSArray", cells));
  set(matrix, @"NSNumRows", @2); set(matrix, @"NSNumCols", @3);
  set(matrix, @"NSSelectedRow", @1); set(matrix, @"NSSelectedCol", @0);
  Ref *content = view(@"NSView", @"{{0, 0}, {400, 300}}", nil); set(content, @"NSSubviews", list(@"NSArray", @[button, check, field, off, popup, stepper, parts, tabs, panel, strange, matrix]));
  Ref *window = add(@[@"NSWindowTemplate", @"NSWindowClass", text(@"NSWindow"), @"NSWindowTitle", text(@"From a file"), @"NSWindowStyleMask", @15, @"NSWindowRect", text(@"{{100, 100}, {400, 300}}"), @"NSWTFlags", @0x40000000, @"NSWindowView", content]);
  Ref *defaults = add(@[@"NSUserDefaultsController"]); NSMutableArray *links = [NSMutableArray array];
  for (NSArray *l in @[@[@"window", window], @[@"field", field], @[@"panel", panel], @[@"noSuchOutlet", panel]]) [links addObject:add(@[@"NSNibOutletConnector", @"NSSource", owner, @"NSDestination", l[1], @"NSLabel", text(l[0])])];
  [links addObject:add(@[@"NSNibControlConnector", @"NSSource", button, @"NSDestination", owner, @"NSLabel", text(@"press:")])];
  [links addObject:add(@[@"NSNibBindingConnector", @"NSSource", check, @"NSDestination", defaults, @"NSBinding", text(@"value"), @"NSKeyPath", text(@"values.MXENibCheck")])];
  set(data, @"NSRoot", owner); set(data, @"NSConnections", list(@"NSArray", links)); set(data, @"NSObjectsKeys", list(@"NSArray", @[window, content, button])); set(data, @"NSObjectsValues", list(@"NSArray", @[owner, window, content])); return archive();
}

static BOOL onlySelected(NSMatrix *matrix, NSInteger tag) {
  for (NSInteger i = 0; i < 6; i++) {
    NSCell *cell = [matrix cellAtRow:i / 3 column:i % 3];
    if (![cell isKindOfClass:[NSButtonCell class]] || cell.tag != 21 + i ||
        cell.state != (cell.tag == tag ? NSControlStateValueOn : NSControlStateValueOff)) return NO;
  }
  return YES;
}

static void matrixSelection(NSMatrix *matrix) {
  CHECK(matrix.numberOfRows == 2 && matrix.numberOfColumns == 3);
  CHECK(matrix.selectedRow == 1 && matrix.selectedColumn == 0);
  CHECK(matrix.selectedCell == [matrix cellAtRow:1 column:0] && onlySelected(matrix, 24));
  [matrix cellAtRow:0 column:0].state = NSControlStateValueOn;
  [matrix selectCellAtRow:0 column:2];
  CHECK(matrix.selectedRow == 0 && matrix.selectedColumn == 2);
  CHECK(matrix.selectedCell == [matrix cellAtRow:0 column:2] && onlySelected(matrix, 23));
  CHECK([matrix selectCellWithTag:25]);
  CHECK(matrix.selectedRow == 1 && matrix.selectedColumn == 1);
  CHECK(matrix.selectedCell == [matrix cellAtRow:1 column:1] && onlySelected(matrix, 25));
  // Flattening (0, 3) without checking the column would select (1, 0).
  CHECK(![matrix cellAtRow:0 column:3] && ![matrix cellAtRow:-1 column:1]);
  [matrix selectCellAtRow:0 column:3];
  CHECK(matrix.selectedRow == 1 && matrix.selectedColumn == 1 && onlySelected(matrix, 25));
  CHECK(![matrix selectCellWithTag:99]);
  CHECK(matrix.selectedCell == [matrix cellAtRow:1 column:1] && onlySelected(matrix, 25));

  Controller *sink = [Controller new];
  matrix.target = sink;
  matrix.action = @selector(press:);
  NSRect last = [matrix cellFrameAtRow:1 column:2];
  CHECK(last.origin.y == 30 && last.size.height == 30 && last.origin.x > 110);
  NSPoint p = [matrix convertPoint:NSMakePoint(140, 45) toView:nil];
  NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:p modifierFlags:0
                                    timestamp:0 windowNumber:0 context:nil eventNumber:1 clickCount:1 pressure:1];
  NSCell *cell = [matrix cellAtRow:1 column:2];
  cell.enabled = NO;
  [matrix mouseDown:event];
  CHECK(sink.pressed == 0 && onlySelected(matrix, 25));
  cell.enabled = YES;
  [matrix mouseDown:event];
  CHECK(sink.pressed == 1 && onlySelected(matrix, 26));
  matrix.target = nil;
  matrix.action = NULL;
}

static int look(NSData *f) { @autoreleasepool {
  NSUserDefaults *d = NSUserDefaults.standardUserDefaults; [d setBool:NO forKey:@"MXENibCheck"]; Controller *c = [Controller new]; NSArray *top = nil; CHECK([[[NSNib alloc] initWithNibData:f bundle:nil] instantiateWithOwner:c topLevelObjects:&top]);
  CHECK(c.awake == 1); CHECK(top.count == 1 && top[0] == c.window); CHECK([c.window.title isEqual:@"From a file"]); CHECK(NSEqualSizes([c.window.contentView frame].size, NSMakeSize(400, 300))); CHECK(!c.window.visible); CHECK(!c.window.releasedWhenClosed);
  NSArray *v = [c.window.contentView subviews]; CHECK(v.count == 11); if (v.count != 11) return 1;
  matrixSelection(v[10]);
  NSButton *button = v[0], *check = v[1]; CHECK([button.title isEqual:@"Press"]); [button performClick:nil]; CHECK(c.pressed == 1);
  CHECK([check.title isEqual:@"Check"]); CHECK(check.state == NSControlStateValueOff); // the preference wins over the file
  [d setBool:NO forKey:@"MXENibCheck"]; [check performClick:nil]; CHECK([d boolForKey:@"MXENibCheck"]); [[NSUserDefaultsController.sharedUserDefaultsController values] setValue:@NO forKey:@"MXENibCheck"]; CHECK(check.state == NSControlStateValueOff);
  CHECK(v[2] == c.field); CHECK([c.field.stringValue isEqual:@"Grüße"]); CHECK([c.field.placeholderString isEqual:@"Name"]); CHECK(c.field.editable && c.field.enabled); CHECK(NSEqualRects(c.field.frame, NSMakeRect(20, 90, 200, 24))); CHECK(![v[3] isEnabled] && ![v[3] isEditable]);
  NSPopUpButton *p = v[4]; CHECK(p.numberOfItems == 3); CHECK(p.indexOfSelectedItem == 1); CHECK([p.titleOfSelectedItem isEqual:@"Second"]); CHECK(p.selectedTag == 7); CHECK([[p itemAtIndex:2].title isEqual:@""]);
  NSStepper *s = v[5]; CHECK(s.doubleValue == 4 && s.minValue == 1 && s.maxValue == 9 && s.increment == 2);
  NSSegmentedControl *g = v[6]; CHECK(g.segmentCount == 2 && g.selectedSegment == 1); CHECK([[g labelForSegment:0] isEqual:@"A"]);
  NSTabView *t = v[7]; CHECK(t.tabViewItems.count == 2); CHECK([t.selectedTabViewItem.label isEqual:@"Two"]); [t selectTabViewItemAtIndex:0]; CHECK([t.selectedTabViewItem.label isEqual:@"One"]); CHECK(t.tabViewItems[0].view.superview == t && !t.tabViewItems[1].view.superview);
  NSView *was = t.tabViewItems[0].view, *late = [[NSView alloc] initWithFrame:NSZeroRect]; t.tabViewItems[0].view = late; CHECK(late.superview == t && !was.superview && late.frame.size.width == t.contentRect.size.width && t.tabViewItems[1].tabView == t);
  CHECK([v[8] isKindOfClass:[Panel class]] && v[8] == c.panel); CHECK(c.panel.autoresizingMask == (NSViewWidthSizable | NSViewHeightSizable)); CHECK([v[9] isKindOfClass:[NSView class]]);

  // A window controller loads its file when the window is needed.
  NSString *n = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"mxe-%d", getpid()]], *path = [n stringByAppendingPathExtension:@"nib"]; CHECK([f writeToFile:path atomically:YES]);
  Controller *o = [Controller new]; NSWindowController *w = [[NSWindowController alloc] initWithWindowNibName:n owner:o]; CHECK(!w.windowLoaded && !o.window); (void)w.window; CHECK(w.windowLoaded && o.window); [NSFileManager.defaultManager removeItemAtPath:path error:NULL]; CHECK(![[NSNib alloc] initWithNibNamed:n bundle:nil]);

  w = [[NSWindowController alloc] initWithWindow:c.window]; CHECK(c.window.windowController == w && w.window == c.window); w.window = nil; CHECK(!c.window.windowController);
  // A window that the program gave stays the window, also with a file for another.
  w = [[NSWindowController alloc] initWithWindowNibName:@"Nothing"]; NSWindow *own = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 50, 50) styleMask:0 backing:2 defer:YES]; Loading *l = [[Loading alloc] initWithWindowNibName:@"Nothing"]; w.window = own; l.window = own; CHECK(w.windowLoaded && w.window == own && l.window == own && !l.times);
  [d removeObjectForKey:@"MXENibCheck"]; return 0;
} }
// ---- A storyboard: a window with its controller, and the view in a file of its own

@interface Scene : NSViewController
@property (assign) NSTextField *field;
@property int loaded, pressed;
@end
@implementation Scene
- (void)viewDidLoad { self.loaded++; CHECK(self.field); }
- (void)press:(id)s { self.pressed++; }
@end

@interface Arriving : NSWindowController @property int will, did; @end
@implementation Arriving
- (void)windowWillLoad { self.will++; CHECK(!self.did); }
- (void)windowDidLoad { self.did++; Scene *s = (Scene *)self.contentViewController; CHECK(self.will == 1 && self.storyboard && s.loaded == 1 && s.view.window == self.window); }
@end

static Ref *connect(NSString *type, Ref *from, Ref *to, NSString *name) { return add(@[type, @"NSSource", from, @"NSDestination", to, @"NSLabel", text(name)]); }
static Ref *outside(NSString *name) { return add(@[@"NSNibExternalObjectPlaceholder", @"NSExternalObjectPlaceholderIdentifier", text(name)]); }
static Ref *start(NSString *owner, Ref **data) {
  objects = [NSMutableArray array];
  Ref *root = add(@[@"NSObject"]); *data = add(@[@"NSIBObjectData"]); set(root, @"IB.objectdata", *data);
  Ref *o = add(@[@"NSCustomObject", @"NSClassName", text(owner)]); set(*data, @"NSRoot", o); return o;
}
static NSData *scene_file(NSString *window) {
  Ref *data, *owner = start(@"NSObject", &data);
  Ref *scene = add(@[@"NSClassSwapper", @"NSClassName", text(@"Scene"), @"NSOriginalClassName", text(@"NSViewController"), @"NSNibName", text(@"the-view"), @"NSTitle", text(@"Scene")]);
  Ref *table = add(@[@"NSDictionary", @"UINibEncoderEmptyKey", text(@"Up-1"), @"UINibEncoderEmptyKey", scene]); set(scene, @"NSExternalObjectsTableForViewLoading", table);
  NSMutableArray *links = [NSMutableArray arrayWithObject:connect(@"NSNibOutletConnector", scene, outside(@"NSStoryboardPlaceholder"), @"storyboard")]; Ref *controller = scene;
  if (window) {
    Ref *w = add(@[@"NSWindowTemplate", @"NSWindowClass", text(@"NSWindow"), @"NSWindowTitle", text(@"Board"), @"NSWindowStyleMask", @15, @"NSWindowRect", text(@"{{100, 100}, {400, 300}}"), @"NSWTFlags", @0x40000000]);
    controller = add(@[@"NSClassSwapper", @"NSClassName", text(window), @"NSOriginalClassName", text(@"IBNSWindowController"), @"IBWindowTemplate", w, @"IBWindowTemplateContentViewController", scene]);
    [links addObject:connect(@"NSNibOutletConnector", controller, w, @"window")]; [links addObject:connect(@"NSNibOutletConnector", controller, outside(@"NSStoryboardPlaceholder"), @"storyboard")];
  }
  [links insertObject:connect(@"NSNibOutletConnector", owner, controller, @"sceneController") atIndex:0]; set(data, @"NSConnections", list(@"NSArray", links)); return archive();
}
static NSData *view_file(void) {
  Ref *data, *owner = start(@"Scene", &data), *up = outside(@"Up-1");
  Ref *field = view(@"NSTextField", @"{{20, 90}, {200, 24}}", add(@[@"NSTextFieldCell", @"NSContents", text(@"Inside")])), *button = view(@"NSButton", @"{{20, 20}, {90, 30}}", add(@[@"NSButtonCell", @"NSContents", text(@"Press")]));
  Ref *content = view(@"NSView", @"{{0, 0}, {320, 200}}", nil); set(content, @"NSSubviews", list(@"NSArray", @[field, button]));
  set(data, @"NSConnections", list(@"NSArray", @[connect(@"NSNibOutletConnector", owner, content, @"view"), connect(@"NSNibOutletConnector", up, field, @"field"), connect(@"NSNibControlConnector", button, up, @"press:")])); return archive();
}
static void boards(void) {
  NSFileManager *m = NSFileManager.defaultManager; NSString *home = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"mxe-%d.bundle", getpid()]], *folder = [home stringByAppendingPathComponent:@"Board.storyboardc"];
  CHECK([m createDirectoryAtPath:folder withIntermediateDirectories:YES attributes:nil error:NULL]);
  NSDictionary *info = @{@"NSStoryboardVersion": @1, @"NSStoryboardDesignatedEntryPointIdentifier": @"First", @"NSViewControllerIdentifiersToNibNames": @{@"First": @"first-file", @"Second": @"second-file", @"Arriving": @"third-file"}};
  [info writeToFile:[folder stringByAppendingPathComponent:@"Info.plist"] atomically:YES]; /* The class is one that only files name. */ [scene_file(@"NoSuchController") writeToFile:[folder stringByAppendingPathComponent:@"first-file.nib"] atomically:YES];
  [scene_file(@"Arriving") writeToFile:[folder stringByAppendingPathComponent:@"third-file.nib"] atomically:YES]; [scene_file(nil) writeToFile:[folder stringByAppendingPathComponent:@"second-file.nib"] atomically:YES]; [view_file() writeToFile:[folder stringByAppendingPathComponent:@"the-view.nib"] atomically:YES];
  __weak Scene *gone;
  @autoreleasepool {
    NSStoryboard *b = [NSStoryboard storyboardWithName:@"Board" bundle:[NSBundle bundleWithPath:home]];
    NSWindowController *w = [b instantiateInitialController]; CHECK([w isMemberOfClass:[NSWindowController class]] && w.windowLoaded && w.storyboard == b); CHECK([w.window.title isEqual:@"Board"] && w.window.windowController == w);
    Scene *s = (Scene *)w.contentViewController; CHECK([s isKindOfClass:[Scene class]] && s.storyboard == b && s.loaded == 1 && s.view.window == w.window); CHECK([s.field.stringValue isEqual:@"Inside"] && [s.title isEqual:@"Scene"]);
    [(NSButton *)s.view.subviews[1] performClick:nil]; CHECK(s.pressed == 1);
    Scene *t = [b instantiateControllerWithIdentifier:@"Second"]; CHECK([t isKindOfClass:[Scene class]] && t != s && !t.viewLoaded); (void)t.view; CHECK(t.loaded == 1 && t.view.frame.size.width == 320); gone = t; t = nil;
    Arriving *a = [b instantiateControllerWithIdentifier:@"Arriving"]; CHECK(a.will == 1 && a.did == 1); (void)a.window; CHECK(a.did == 1);
    BOOL thrown = NO; @try { [b instantiateControllerWithIdentifier:@"Third"]; } @catch (NSException *x) { thrown = YES; } CHECK(thrown);
    __block int went = 0; NSStoryboardSegue *g = [NSStoryboardSegue segueWithIdentifier:@"go" source:w destination:s performHandler:^{ went++; }]; [g perform]; CHECK(went == 1 && g.destinationController == s);
  }
  CHECK(!gone); // a controller does not keep itself
  [m removeItemAtPath:home error:NULL];
}

int main(void) { @autoreleasepool {
  [NSApplication sharedApplication]; NSData *plain = file(), *old = keyed(); if (look(plain) || look(old)) return 1; boards();
  // A file that was cut off is refused.
  int taken = 0; fclose(stderr); for (NSData *f in @[plain, old]) for (NSUInteger i = 0; i < f.length; i++) @autoreleasepool { taken += [[[NSNib alloc] initWithNibData:[f subdataWithRange:NSMakeRange(0, i)] bundle:nil] instantiateWithOwner:nil topLevelObjects:NULL]; } CHECK(!taken);
  printf("%d checks, %d failures\n", checks, failures); return failures != 0;
} }
