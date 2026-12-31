// Text views that draw themselves, and documents with their files. No desktop is
// needed: keys and the mouse arrive as events, pictures are read back.
#import <AppKit/AppKit.h>
#include <stdio.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

@interface Console : NSTextView
@end
@implementation Console
- (void)drawRect:(NSRect)r { [super drawRect:r]; }
// The windows of this test never become the key window.
- (BOOL)shouldDrawInsertionPoint { return self.window.firstResponder == self && !self.selectedRange.length; }
@end
@interface NSTextView (Private)
- (NSRect)_caretAt:(NSUInteger)i;
@end
// From NSResponder, for keys
@interface NSTextView (Commands)
- (void)yank:(id)s; - (void)pageDown:(id)s; - (void)moveToBeginningOfDocument:(id)s;
@end

@interface Owner : NSObject <NSTextViewDelegate> { @public SEL last; BOOL takes; int ended; NSRange held; }
@end
@implementation Owner
- (BOOL)textView:(NSTextView *)v doCommandBySelector:(SEL)s { last = s; return takes; }
- (void)textDidEndEditing:(NSNotification *)n { ended++; }
- (NSRange)textView:(NSTextView *)v willChangeSelectionFromCharacterRange:(NSRange)a toCharacterRange:(NSRange)b { return held.length ? held : b; }
@end

static void key(NSView *v, unichar c, NSUInteger flags) {
  NSString *s = [NSString stringWithCharacters:&c length:1];
  [v keyDown:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:flags timestamp:0 windowNumber:0 context:nil characters:s charactersIgnoringModifiers:s isARepeat:NO keyCode:0]];
}
static void type(NSView *v, NSString *s) { for (NSUInteger i = 0; i < s.length; i++) key(v, [s characterAtIndex:i], 0); }
static void mouse(NSTextView *v, NSEventType t, NSUInteger at, NSInteger clicks, NSUInteger flags) {
  NSRect r = [v _caretAt:at];
  NSPoint p = [v convertPoint:NSMakePoint(r.origin.x + 1, NSMidY(r)) toView:nil];
  NSEvent *e = [NSEvent mouseEventWithType:t location:p modifierFlags:flags timestamp:0 windowNumber:v.window.windowNumber context:nil eventNumber:0 clickCount:clicks pressure:1];
  if (t == NSEventTypeLeftMouseDown) [v mouseDown:e]; else if (t == NSEventTypeLeftMouseDragged) [v mouseDragged:e]; else [v mouseUp:e];
}
#define SELECTED(a, b) NSEqualRanges(v.selectedRange, NSMakeRange(a, b))
#define SHIFT NSEventModifierFlagShift

static void keys(void) {
  Owner *o = [Owner new];
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)];
  v.font = [NSFont userFixedPitchFontOfSize:12];
  v.delegate = o;
  type(v, @"1+1");
  CHECK([v.string isEqual:@"1+1"] && SELECTED(3, 0));
  key(v, '\r', 0);
  CHECK([v.string isEqual:@"1+1\n"] && o->last == @selector(insertNewline:));
  o->takes = YES; key(v, '\r', 0); o->takes = NO;
  CHECK([v.string isEqual:@"1+1\n"]);
  type(v, @"ab cd");
  key(v, 0x7f, 0);
  CHECK([v.string isEqual:@"1+1\nab c"]);
  key(v, NSLeftArrowFunctionKey, 0); key(v, NSLeftArrowFunctionKey, SHIFT); key(v, NSLeftArrowFunctionKey, SHIFT);
  CHECK(SELECTED(5, 2));
  key(v, NSRightArrowFunctionKey, SHIFT);
  CHECK(SELECTED(6, 1));
  key(v, NSRightArrowFunctionKey, 0);
  CHECK(SELECTED(7, 0));
  key(v, NSUpArrowFunctionKey, 0);
  CHECK(SELECTED(3, 0));
  key(v, NSDownArrowFunctionKey, 0);
  CHECK(SELECTED(7, 0));
  key(v, NSLeftArrowFunctionKey, NSEventModifierFlagOption);
  CHECK(SELECTED(4, 0));
  key(v, NSRightArrowFunctionKey, NSEventModifierFlagOption | SHIFT);
  CHECK(SELECTED(4, 2));
  key(v, NSRightArrowFunctionKey, NSEventModifierFlagCommand);
  CHECK(SELECTED(8, 0));
  key(v, NSUpArrowFunctionKey, NSEventModifierFlagCommand);
  CHECK(SELECTED(0, 0));
  key(v, NSDeleteFunctionKey, 0);
  CHECK([v.string isEqual:@"+1\nab c"]);
  key(v, 'k', NSEventModifierFlagControl);
  CHECK([v.string isEqual:@"\nab c"]);
  [v yank:nil];
  CHECK([v.string isEqual:@"+1\nab c"] && SELECTED(2, 0));
  // Whole characters, also for a pair of units.
  v.string = @"a😀é";
  v.selectedRange = NSMakeRange(1, 0);
  key(v, NSRightArrowFunctionKey, 0);
  CHECK(SELECTED(3, 0));
  key(v, 0x7f, 0);
  CHECK([v.string isEqual:@"aé"] && SELECTED(1, 0));
  // Not while it is only shown.
  v.editable = NO; type(v, @"x"); key(v, 0x7f, 0);
  CHECK([v.string isEqual:@"aé"]);
  v.editable = YES;
  o->held = NSMakeRange(0, 1); key(v, NSRightArrowFunctionKey, 0);
  CHECK(SELECTED(0, 1));
}

static void pointer(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 400, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)];
  [w.contentView addSubview:v];
  v.string = @"one two_3 four\nlast\n";
  mouse(v, NSEventTypeLeftMouseDown, 5, 1, 0);
  CHECK(SELECTED(5, 0));
  mouse(v, NSEventTypeLeftMouseDragged, 12, 1, 0); mouse(v, NSEventTypeLeftMouseUp, 12, 1, 0);
  CHECK(SELECTED(5, 7));
  mouse(v, NSEventTypeLeftMouseDragged, 1, 1, 0);
  CHECK(SELECTED(5, 7));
  mouse(v, NSEventTypeLeftMouseDown, 2, 1, SHIFT);
  CHECK(SELECTED(2, 3));
  mouse(v, NSEventTypeLeftMouseDown, 6, 2, 0);
  CHECK(SELECTED(4, 5));
  mouse(v, NSEventTypeLeftMouseDragged, 11, 2, 0);
  CHECK(SELECTED(4, 10));
  mouse(v, NSEventTypeLeftMouseDown, 6, 3, 0);
  CHECK(SELECTED(0, 15));
  mouse(v, NSEventTypeLeftMouseDown, 20, 1, 0);
  CHECK(SELECTED(20, 0) && [v _caretAt:20].origin.y > [v _caretAt:15].origin.y);
  v.selectable = NO; mouse(v, NSEventTypeLeftMouseDown, 0, 1, 0);
  CHECK(SELECTED(20, 0));
}

static NSColor *shown(NSTextView *v, NSPoint p) {
  NSBitmapImageRep *b = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:400 pixelsHigh:200 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
  NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:b];
  CGContextTranslateCTM(g.CGContext, 0, 200); CGContextScaleCTM(g.CGContext, 1, -1);
  [NSGraphicsContext saveGraphicsState];
  [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:g.CGContext flipped:YES]];
  [v drawRect:v.bounds];
  [NSGraphicsContext restoreGraphicsState];
  return [b colorAtX:(NSInteger)p.x y:(NSInteger)p.y];
}
// The brightest and the darkest place of text on a clear background, in units of 1/255.
static void range_of(NSTextView *v, int *low, int *high) {
  NSBitmapImageRep *b = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:400 pixelsHigh:200 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
  NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:b];
  [NSGraphicsContext saveGraphicsState]; [NSGraphicsContext setCurrentContext:[NSGraphicsContext graphicsContextWithCGContext:g.CGContext flipped:YES]];
  [v drawRect:v.bounds]; [NSGraphicsContext restoreGraphicsState]; *low = 255; *high = -1;
  for (NSInteger i = 0; i < 400 * 200; i++) { const uint8_t *q = b.bitmapData + i * 4; if (q[3] < 200) continue; if (q[1] < *low) *low = q[1]; if (q[1] > *high) *high = q[1]; }
}
// A color that the program sets before or after the text, and one that follows the appearance.
static void colors(void) {
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)]; v.richText = NO; v.drawsBackground = NO; v.font = [NSFont systemFontOfSize:40]; int low, high;
  v.textColor = [NSColor colorWithDeviceRed:0 green:1 blue:0 alpha:1]; v.string = @"HHH"; range_of(v, &low, &high); CHECK(low >= 200 && high == 255);
  CHECK([[v.textStorage attribute:NSFontAttributeName atIndex:0 effectiveRange:NULL] pointSize] == 40);
  v.textColor = [NSColor colorWithDeviceRed:1 green:0 blue:0 alpha:1]; range_of(v, &low, &high); CHECK(low == 0 && high == 0);
  NSAppearance *before = NSApp.appearance; v.textColor = NSColor.textColor;
  NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua]; range_of(v, &low, &high); CHECK(high > 150 && low > 150);
  NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua]; range_of(v, &low, &high); CHECK(high >= 0 && high < 60); NSApp.appearance = before;
  v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)]; v.string = @"ab"; [v setTextColor:NSColor.redColor range:NSMakeRange(0, 2)]; v.string = @"cd"; CHECK([[v.textStorage attribute:NSForegroundColorAttributeName atIndex:0 effectiveRange:NULL] isEqual:NSColor.redColor]);
}
static void looks(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 400, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
  Owner *o = [Owner new];
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)];
  [w.contentView addSubview:v];
  v.delegate = o;
  v.backgroundColor = NSColor.whiteColor;
  v.insertionPointColor = NSColor.redColor;
  v.selectedTextAttributes = @{NSBackgroundColorAttributeName: NSColor.greenColor};
  v.typingAttributes = @{NSFontAttributeName: [NSFont userFixedPitchFontOfSize:12], NSForegroundColorAttributeName: NSColor.blueColor};
  [v insertText:@"    x"];
  CHECK([[v.textStorage attribute:NSForegroundColorAttributeName atIndex:0 effectiveRange:NULL] isEqual:NSColor.blueColor]);
  v.selectedRange = NSMakeRange(2, 0);
  NSPoint p = [v _caretAt:2].origin; p.x = lround(p.x); p.y += 5;
  [w makeFirstResponder:v];
  CHECK(shown(v, p).redComponent > .9 && shown(v, p).greenComponent < .6);
  v.selectedRange = NSMakeRange(1, 3);
  CHECK(shown(v, p).greenComponent > .9 && shown(v, p).redComponent < .1);
  type(v, @"q");
  [w makeFirstResponder:nil];
  CHECK(o->ended == 1 && shown(v, NSMakePoint(200, 100)).redComponent > .9);
}

// A long text: the view grows, follows the caret, and draws only a part of itself.
static void size(void) {
  NSScrollView *s = [Console scrollableTextView];
  s.frame = NSMakeRect(0, 0, 300, 120);
  NSTextView *v = s.documentView;
  NSMutableString *t = [NSMutableString string];
  for (int i = 0; i < 3000; i++) [t appendFormat:@"Line %d\n", i];
  v.string = t;
  [v scrollRangeToVisible:NSMakeRange(t.length, 0)];
  CHECK(v.frame.size.height > 3000 * 10 && v.frame.size.width == s.contentView.bounds.size.width);
  CHECK(NSContainsRect(v.visibleRect, [v _caretAt:t.length]));
  CHECK(NSMaxY(v.visibleRect) <= NSMaxY(v.frame));
  [v moveToBeginningOfDocument:nil];
  CHECK(v.visibleRect.origin.y == 0);
  [v pageDown:nil];
  CHECK(v.selectedRange.location > 0 && NSContainsRect(v.visibleRect, [v _caretAt:v.selectedRange.location]));
  v.string = @"short";
  [v scrollRangeToVisible:NSMakeRange(0, 0)];
  CHECK(v.frame.size.height == s.contentView.bounds.size.height);
}

static void back(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 400, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)];
  [w.contentView addSubview:v];
  v.allowsUndo = YES;
  NSUndoManager *u = v.undoManager;
  CHECK(u != nil);
  u.groupsByEvent = NO;
  [u beginUndoGrouping]; type(v, @"abc"); [u endUndoGrouping];
  [u beginUndoGrouping]; v.selectedRange = NSMakeRange(1, 1); key(v, 0x7f, 0); [u endUndoGrouping];
  CHECK([v.string isEqual:@"ac"]);
  [u undo];
  CHECK([v.string isEqual:@"abc"]);
  [u undo];
  CHECK([v.string isEqual:@""] && !u.canUndo);
  [u redo]; [u redo];
  CHECK([v.string isEqual:@"ac"]);

  // Typing goes on only in an action that can still be undone.
  v.string = @""; [u removeAllActions];
  [u beginUndoGrouping]; type(v, @"a"); [u endUndoGrouping];
  [u removeAllActions];
  [u beginUndoGrouping]; type(v, @"b"); [u endUndoGrouping];
  CHECK([v.string isEqual:@"ab"] && u.canUndo);
  [u undo];
  CHECK([v.string isEqual:@"a"] && !u.canUndo);
  v.string = @""; [u removeAllActions];
  [u beginUndoGrouping]; type(v, @"a"); [u endUndoGrouping];
  [u disableUndoRegistration]; type(v, @"b"); [u enableUndoRegistration];
  [u beginUndoGrouping]; type(v, @"c"); [u endUndoGrouping];
  CHECK([v.string isEqual:@"abc"]);
  [u undo];
  CHECK([v.string isEqual:@"ab"]);
  // The same without an open group: nothing is left to go on with.
  v.string = @""; [u removeAllActions]; u.groupsByEvent = YES;
  void (^turn)(void) = ^{ [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]]; };
  type(v, @"a"); turn();
  CHECK(!u.groupingLevel && u.canUndo);
  [u removeAllActions];
  type(v, @"b"); turn();
  CHECK([v.string isEqual:@"ab"] && u.canUndo);
  [u undo];
  CHECK([v.string isEqual:@"a"]);
}

// Documents and the saved state, after undo and redo.
static void saved(void) {
  NSDocument *d = [NSDocument new];
  NSUndoManager *u = d.undoManager;
  u.groupsByEvent = NO;
#define CHANGE() [u beginUndoGrouping]; [u registerUndoWithTarget:d handler:^(id t) { [u registerUndoWithTarget:t selector:@selector(description) object:nil]; }]; [u endUndoGrouping]
  [u beginUndoGrouping]; [u endUndoGrouping];
  CHECK(!d.documentEdited);
  CHANGE(); CHECK(d.documentEdited);
  [d updateChangeCount:NSChangeCleared]; CHECK(!d.documentEdited);
  [u undo]; CHECK(d.documentEdited);
  [u redo]; CHECK(!d.documentEdited);
  [d updateChangeCount:NSChangeCleared];
  [d updateChangeCount:NSChangeUndone];
  CHANGE(); CHECK(d.documentEdited);
  CHANGE(); [u undo]; CHECK(d.documentEdited);
  [d updateChangeCount:NSChangeCleared]; CHECK(!d.documentEdited);
}

// A program without documents is asked before it ends.
@interface Stays : NSObject <NSApplicationDelegate> { @public int asked; } @end
@implementation Stays
- (NSUInteger)applicationShouldTerminate:(NSApplication *)a { asked++; return NSTerminateCancel; }
@end
static void ends(void) {
  Stays *s = [Stays new];
  NSApp.delegate = s;
  [NSApp terminate:nil];
  CHECK(s->asked == 1);
  NSApp.delegate = nil;
}

// ---- What a text tells while it changes
@interface Painter : NSObject <NSTextStorageDelegate> { @public int will, did; NSUInteger mask; NSRange range; NSInteger by; }
@end
@implementation Painter
- (void)textStorageWillProcessEditing:(NSNotification *)n { will++; }
- (void)textStorageDidProcessEditing:(NSNotification *)n {
  NSTextStorage *s = n.object;
  did++; mask = s.editedMask; range = s.editedRange; by = s.changeInLength;
  if (s.length) [s addAttribute:NSForegroundColorAttributeName value:NSColor.redColor range:NSMakeRange(0, s.length)];
}
- (NSArray *)textView:(NSTextView *)v completions:(NSArray *)w forPartialWordRange:(NSRange)r indexOfSelectedItem:(NSInteger *)i { return [[v.string substringWithRange:r] isEqual:@"pri"] ? @[@"print"] : nil; }
@end
static void told(void) {
  NSTextView *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 400, 200)];
  NSTextStorage *s = v.textStorage;
  Painter *p = [Painter new];
  s.delegate = p;
  v.delegate = (id)p;
  [s replaceCharactersInRange:NSMakeRange(0, 0) withString:@"one two"];
  CHECK(p->will == 1 && p->did == 1 && p->mask & NSTextStorageEditedCharacters && NSEqualRanges(p->range, NSMakeRange(0, 7)) && p->by == 7);
  CHECK([[s attribute:NSForegroundColorAttributeName atIndex:3 effectiveRange:NULL] isEqual:NSColor.redColor]);
  CHECK(!s.editedMask && !s.changeInLength);
  [s beginEditing];
  [s replaceCharactersInRange:NSMakeRange(4, 3) withString:@"2"];
  [s replaceCharactersInRange:NSMakeRange(0, 3) withString:@"first"];
  CHECK(p->did == 1 && s.editedMask);
  [s endEditing];
  CHECK(p->did == 2 && p->by == 0 && NSEqualRanges(p->range, NSMakeRange(0, 7)));
  [s setAttributes:@{} range:NSMakeRange(1, 2)];
  CHECK(p->did == 3 && p->mask == NSTextStorageEditedAttributes && NSEqualRanges(p->range, NSMakeRange(1, 2)));
  v.string = @"x pri";
  v.selectedRange = NSMakeRange(5, 0);
  [v complete:nil];
  CHECK([v.string isEqual:@"x print"] && SELECTED(7, 0));
  [v setTextColor:NSColor.blueColor range:NSMakeRange(0, 99)];
  CHECK([[v attributedSubstringFromRange:NSMakeRange(2, 5)].string isEqual:@"print"] && ![v attributedSubstringFromRange:NSMakeRange(50, 5)]);
}

// ---- A text view in an interface file
@interface Shared : NSObject <NSCoding> { @public int flags; }
@end
@implementation Shared
- (void)encodeWithCoder:(NSCoder *)c { [c encodeInt:flags forKey:@"NSFlags"]; }
- (id)initWithCoder:(NSCoder *)c { return [super init]; }
@end
@interface Filed : NSObject <NSCoding> { @public Shared *shared; }
@end
@implementation Filed
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:shared forKey:@"NSSharedData"]; }
- (id)initWithCoder:(NSCoder *)c { return [super init]; }
@end
static NSTextView *filed(int flags) {
  Filed *f = [Filed new];
  f->shared = [Shared new];
  f->shared->flags = flags;
  NSKeyedArchiver *a = [[NSKeyedArchiver alloc] initRequiringSecureCoding:NO];
  [a setClassName:@"NSTextView" forClass:Filed.class];
  [a setClassName:@"NSTextViewSharedData" forClass:Shared.class];
  [a encodeObject:f forKey:NSKeyedArchiveRootObjectKey];
  return [NSKeyedUnarchiver unarchiveObjectWithData:a.encodedData];
}
static void files(void) {
  // The values that Xcode writes with and without a background.
  CHECK(filed(0x4006f63).drawsBackground && !filed(0x4006ee7).drawsBackground);
  CHECK(filed(0x4006ee7).allowsUndo && !filed(0x4006ae7).allowsUndo);
  CHECK(filed(0x4006ee7).editable && filed(0x4006ee7).richText && !filed(0x4006f63).richText);
  NSData *d = [NSArchiver archivedDataWithRootObject:[NSColor colorWithDeviceRed:1 green:.5 blue:0 alpha:1]];
  NSColor *c = [NSUnarchiver unarchiveObjectWithData:d];
  CHECK(c.redComponent == 1 && c.blueComponent == 0);
}

// ---- Documents
@interface Paper : NSDocument { @public NSString *text; }
@end
@implementation Paper
- (NSData *)dataRepresentationOfType:(NSString *)t { return [text dataUsingEncoding:NSUTF8StringEncoding]; }
- (BOOL)loadDataRepresentation:(NSData *)d ofType:(NSString *)t { text = [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding]; return text != nil; }
- (void)makeWindowControllers {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:YES];
  Console *v = [[Console alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)];
  v.allowsUndo = YES;
  [w.contentView addSubview:v];
  [self addWindowController:[[NSWindowController alloc] initWithWindow:w]];
}
@end
// Written for older systems: files go through its own methods.
@interface OldPaper : Paper { @public int files; }
@end
@implementation OldPaper
- (BOOL)readFromFile:(NSString *)n ofType:(NSString *)t { files++; return [super readFromFile:n ofType:t]; }
- (BOOL)writeToFile:(NSString *)n ofType:(NSString *)t { files++; return [super writeToFile:n ofType:t]; }
@end
@interface Papers : NSDocumentController
@end
@implementation Papers
- (NSString *)defaultType { return @"Paper"; }
- (Class)documentClassForType:(NSString *)t { return Paper.class; }
- (void)newDocument:(id)s { [super newDocument:s]; }
@end
@interface Asked : NSObject { @public int yes, no; }
@end
@implementation Asked
- (void)document:(NSDocument *)d saved:(BOOL)y context:(void *)x { y ? yes++ : no++; }
@end

static void documents(void) {
  // Made by an interface file, so nobody has asked for the shared one yet.
  Papers *p = [Papers new];
  CHECK(NSDocumentController.sharedDocumentController == p);
  CHECK([NSApp targetForAction:@selector(newDocument:)] == p && [NSApp sendAction:@selector(newDocument:) to:nil from:nil]);
  CHECK(p.documents.count == 1);
  Paper *a = (id)p.documents.firstObject;
  NSWindow *w = [a.windowControllers.firstObject window];
  CHECK([a isKindOfClass:Paper.class] && [a.fileType isEqual:@"Paper"] && [w.title isEqual:@"Untitled"] && !w.documentEdited);
  [p newDocument:nil];
  CHECK([[p.documents.lastObject displayName] isEqual:@"Untitled 2"]);
  [p.documents.lastObject close];

  a->text = @"Grüße";
  NSUndoManager *u = w.undoManager;
  CHECK(u == a.undoManager);
  u.groupsByEvent = NO;
  [u beginUndoGrouping]; [u registerUndoWithTarget:a selector:@selector(description) object:nil]; [u endUndoGrouping];
  CHECK(a.documentEdited && w.documentEdited);

  NSURL *url = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"textedit-%d.txt", getpid()]]];
  Asked *k = [Asked new];
  [a saveToURL:url ofType:@"Paper" forSaveOperation:NSSaveAsOperation delegate:k didSaveSelector:@selector(document:saved:context:) contextInfo:NULL];
  CHECK(k->yes == 1 && !a.documentEdited && !w.documentEdited && [a.fileURL isEqual:url] && [w.title isEqual:url.lastPathComponent]);
  CHECK([[NSString stringWithContentsOfURL:url encoding:NSUTF8StringEncoding error:NULL] isEqual:@"Grüße"]);
  CHECK([p openDocumentWithContentsOfURL:url display:NO error:NULL] == a);
  // Typing changes the document, also when it goes on after saving.
  NSTextView *v = w.contentView.subviews.firstObject;
  for (int i = 0; i < 2; i++) {
    [u beginUndoGrouping]; type(v, @"ab"); [u endUndoGrouping];
    CHECK(a.documentEdited);
    CHECK([a saveToURL:url ofType:@"Paper" forSaveOperation:NSSaveOperation error:NULL] && !a.documentEdited);
  }
  // A failure keeps the changes and the file.
  a->text = nil; [a updateChangeCount:NSChangeDone];
  NSError *e = nil;
  CHECK(![a saveToURL:url ofType:@"Paper" forSaveOperation:NSSaveOperation error:&e] && e && a.documentEdited);
  CHECK([[NSString stringWithContentsOfURL:url encoding:NSUTF8StringEncoding error:NULL] isEqual:@"Grüße"]);
  [a updateChangeCount:NSChangeCleared];
  [w performClose:nil];
  CHECK(!p.documents.count);
  Paper *b = [p openDocumentWithContentsOfURL:url display:NO error:NULL];
  CHECK([b->text isEqual:@"Grüße"] && b.fileModificationDate && p.documents.count == 1);
  CHECK(!b.windowControllers.count);
  for (int i = 0; i < 2; i++) CHECK([p openDocumentWithContentsOfURL:url display:YES error:NULL] == b && b.windowControllers.count == 1 && [b.windowControllers.firstObject window].visible);
  [b canCloseDocumentWithDelegate:k shouldCloseSelector:@selector(document:saved:context:) contextInfo:NULL];
  CHECK(k->yes == 2 && !k->no);
  [b close];
  OldPaper *o = [[OldPaper alloc] initWithContentsOfURL:url ofType:@"Paper" error:NULL];
  CHECK([o->text isEqual:@"Grüße"] && o->files == 1);
  o->text = @"neu";
  CHECK([o writeToURL:url ofType:@"Paper" error:NULL] && o->files == 2 && [[NSString stringWithContentsOfURL:url encoding:NSUTF8StringEncoding error:NULL] isEqual:@"neu"]);
  [NSFileManager.defaultManager removeItemAtURL:url error:NULL];
  e = nil;
  CHECK(![p openDocumentWithContentsOfURL:url display:NO error:&e] && e && !p.documents.count);
}

int main(void) { @autoreleasepool {
  [NSApplication sharedApplication];
  ends(); keys(); pointer(); colors(); looks(); size(); back(); saved(); told(); files(); documents();
  printf("textedit: %d checks, %d failures\n", checks, failures);
  return failures != 0;
} }
