// Grids, split views, scrolling, undo and what views tell about themselves.
#import <AppKit/AppKit.h>
#include <stdio.h>
@interface NSToolbar (PreferenceWindow)
- (NSInteger)_firstMoveableItemIndex;
- (void)_setFirstMoveableItemIndex:(NSInteger)index;
- (BOOL)_customizesAlwaysOnClickAndDrag;
- (void)_setCustomizesAlwaysOnClickAndDrag:(BOOL)flag;
@end

static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("arrange: line %d: %s\n", __LINE__, #c); } } while (0)
@interface Box : NSView @property NSSize want; @end
@implementation Box - (NSSize)intrinsicContentSize { return self.want; } @end
static Box *box(CGFloat w, CGFloat h) { Box *b = [[Box alloc] initWithFrame:NSZeroRect]; b.want = NSMakeSize(w, h); return b; }

static void grid(void) {
    Box *a = box(50, 20), *b = box(100, 30), *c = box(80, 10), *d = box(40, 10), *wide = box(200, 15);
    NSGridView *g = [NSGridView gridViewWithViews:@[@[a, b], @[c, d]]];
    g.rowSpacing = 4; g.columnSpacing = 10; [g columnAtIndex:0].xPlacement = NSGridCellPlacementTrailing;
    NSSize s = g.fittingSize; CHECK(s.width == 190 && s.height == 44);
    NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 400, 300)]; [root addSubview:g];
    [NSLayoutConstraint activateConstraints:@[[g.leftAnchor constraintEqualToAnchor:root.leftAnchor], [g.bottomAnchor constraintEqualToAnchor:root.bottomAnchor]]];
    [root layoutSubtreeIfNeeded];
    CHECK(NSMaxX(a.frame) == 80 && NSMinX(c.frame) == 0 && NSMinX(b.frame) == 90 && NSMinX(d.frame) == 90 && b.frame.size.width == 100);
    CHECK(NSMinY(a.frame) == NSMinY(b.frame) && NSMaxY(c.frame) < NSMinY(a.frame));
    CHECK(g.numberOfRows == 2 && g.numberOfColumns == 2 && [g cellForView:d].column == [g columnAtIndex:1] && [g cellAtColumnIndex:0 rowIndex:1].contentView == c);
    [g rowAtIndex:1].hidden = YES; s = g.fittingSize; CHECK(s.height == 30 && d.hidden); [g rowAtIndex:1].hidden = NO;
    NSGridRow *r = [g addRowWithViews:@[wide]]; [r mergeCellsInRange:NSMakeRange(0, 2)]; [r cellAtIndex:0].xPlacement = NSGridCellPlacementLeading;
    s = g.fittingSize; CHECK(s.width == 200 && s.height == 63);
    [g columnAtIndex:1].width = 150; s = g.fittingSize; CHECK(s.width == 240);
    [g removeRowAtIndex:2]; CHECK(g.numberOfRows == 2 && !wide.superview);
}

static NSSplitViewItem *pane(CGFloat w) { NSViewController *c = [NSViewController new]; c.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, w, 100)]; return [NSSplitViewItem splitViewItemWithViewController:c]; }
static CGFloat width(NSSplitViewItem *i) { return i.viewController.view.frame.size.width; }
static void split(void) {
    NSSplitViewController *c = [NSSplitViewController new]; NSSplitViewItem *side = pane(120), *main = pane(200);
    side.minimumThickness = 100; side.maximumThickness = 150; side.holdingPriority = 300; main.minimumThickness = 50;
    [c addSplitViewItem:side]; [c addSplitViewItem:main]; [c.view setFrameSize:NSMakeSize(501, 100)];
    CHECK(width(side) == 120 && width(main) == 380 && c.splitViewItems.count == 2);
    [c.splitView setPosition:300 ofDividerAtIndex:0]; CHECK(width(side) == 150 && width(main) == 350);
    [c.splitView setPosition:10 ofDividerAtIndex:0]; CHECK(width(side) == 100);
    side.collapsed = YES; CHECK(width(main) == 501 && [c.splitView isSubviewCollapsed:side.viewController.view]);
    side.collapsed = NO; CHECK(width(side) == 100 && width(main) == 400);
    [c removeSplitViewItem:side]; CHECK(width(main) == 501 && c.splitViewItems.count == 1);
    NSSplitView *p = [[NSSplitView alloc] initWithFrame:NSMakeRect(0, 0, 206, 50)]; p.vertical = YES;
    [p addSubview:[[NSView alloc] initWithFrame:NSMakeRect(0, 0, 50, 50)]]; [p addSubview:[[NSView alloc] initWithFrame:NSMakeRect(0, 0, 150, 50)]];
    [p adjustSubviews]; CHECK(p.subviews[0].frame.size.width == 50 && NSMinX(p.subviews[1].frame) == 56);
}
// A long document in a scroll view, seen from one of its parts.
static void scrolling(void) {
    NSScrollView *s = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)];
    NSView *all = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 100, 1000)], *part = [[NSView alloc] initWithFrame:NSMakeRect(0, 500, 100, 50)];
    s.documentView = all;
    [all addSubview:part];
    CHECK([part scrollRectToVisible:part.bounds]);
    CHECK(NSContainsRect(s.contentView.documentVisibleRect, part.frame) && s.contentView.bounds.origin.y == 450);
    CHECK(![part scrollRectToVisible:part.bounds]);
    [all scrollPoint:NSMakePoint(0, 990)];
    CHECK(s.contentView.bounds.origin.y == 900);
}

@interface Keeper : NSObject <NSWindowDelegate>
@property NSUndoManager *mine;
@end
@implementation Keeper
- (NSUndoManager *)windowWillReturnUndoManager:(NSWindow *)w { return self.mine; }
@end

// Electron leaves its hidden mode in orderWindow:relativeTo:, which every way to show a window calls but one.
@interface Ordered : NSWindow { @public int shown, gone; } @end
@implementation Ordered
- (void)orderWindow:(NSWindowOrderingMode)m relativeTo:(NSInteger)n { if (m == NSWindowOut) gone++; else shown++; [super orderWindow:m relativeTo:n]; }
@end
// A page takes every key that it is asked about. It is asked about shortcuts only, and through its window.
@interface Page : NSView { @public int asked, pressed; } @end
@implementation Page
- (BOOL)acceptsFirstResponder { return YES; } - (BOOL)_wantsKeyDownForEvent:(NSEvent *)e { return YES; }
- (BOOL)performKeyEquivalent:(NSEvent *)e { asked++; return YES; } - (void)keyDown:(NSEvent *)e { pressed++; }
@end
@interface Asking : NSWindow { @public int asked; } @end
@implementation Asking
- (BOOL)performKeyEquivalent:(NSEvent *)e { asked++; return [super performKeyEquivalent:e]; }
@end
static void shortcuts(void) {
  Asking *w = [[Asking alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO;
  Page *p = [[Page alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)]; w.contentView = p; [w makeKeyAndOrderFront:nil]; [w makeFirstResponder:p];
  for (int i = 0; i < 2; i++) [NSApp sendEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:i ? NSEventModifierFlagCommand : 0 timestamp:0 windowNumber:w.windowNumber context:nil characters:@"a" charactersIgnoringModifiers:@"a" isARepeat:NO keyCode:0]];
  CHECK(w->asked == 1 && p->asked == 1 && p->pressed == 1); [w close];
}
// The window of an alert is asked for before the alert has its text and its buttons.
static NSUInteger texts(NSView *v, NSString *t) { NSUInteger n = 0; for (NSView *x in v.subviews) n += [x isKindOfClass:[NSTextField class]] && [((NSTextField *)x).stringValue isEqual:t]; return n; }
static void alerts(void) {
  NSAlert *a = [NSAlert new]; a.window.title = @"Title"; NSView *v = a.window.contentView; a.messageText = @"Save it?"; a.informativeText = @"It is new."; [a addButtonWithTitle:@"Save"]; [a addButtonWithTitle:@"Discard"];
  for (int i = 0; i < 2; i++) { [a layout]; CHECK(a.window.contentView == v && a.buttons.count == 2 && [a.buttons[1] superview] == v && texts(v, @"Save it?") == 1 && texts(v, @"It is new.") == 1 && !texts(v, @"Alert") && v.subviews.count == 4); }
}
static void ordering(void) {
  shortcuts(); alerts();
  Ordered *w = [[Ordered alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO;
  CHECK(w.occlusionState == 0x2000);
  [w makeKeyAndOrderFront:nil]; CHECK(w->shown == 1 && w.visible && w.occlusionState == (0x2000 | NSWindowOcclusionStateVisible));
  [w orderOut:nil]; CHECK(w->gone == 1 && !w.visible); [w orderFront:nil]; [w orderBack:nil]; CHECK(w->shown == 3 && w.visible);
  [w orderOut:nil]; [w orderFrontRegardless]; CHECK(w->shown == 3 && w.visible); [w close];
}

static void support(void) {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
    NSTextField *f = [NSTextField labelWithString:@"text"];
    [w.contentView addSubview:f];
    CHECK(f.undoManager && f.undoManager == w.undoManager);
    NSMenuItem *back = [[NSMenuItem alloc] initWithTitle:@"" action:@selector(undo:) keyEquivalent:@"z"];
    CHECK(![w validateMenuItem:back]);
    [w.undoManager registerUndoWithTarget:f handler:^(NSTextField *t) { t.stringValue = @"before"; }];
    [w.undoManager setActionName:@"Typing"];
    CHECK([w validateMenuItem:back] && [back.title isEqual:@"Undo Typing"]);
    [w undo:nil];
    CHECK([f.stringValue isEqual:@"before"] && !w.undoManager.canUndo);
    Keeper *k = [Keeper new];
    k.mine = [NSUndoManager new];
    w.delegate = k;
    CHECK(f.undoManager == k.mine);

    f.accessibilityLabel = @"name";
    CHECK([f.accessibilityLabel isEqual:@"name"] && f.accessibilityEnabled && !f.accessibilityHidden);
    CHECK([NSAccessibilityRoleDescription(@"AXTextArea", nil) isEqual:@"text area"]);
    NSTextField *typed = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 80, 20)];
    typed.accessibilityFocused = YES; // no window yet
    CHECK(!typed.accessibilityFocused);
    NSTextView *text = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 80, 20)];
    [w.contentView addSubview:text];
    text.accessibilityFocused = YES;
    CHECK(w.firstResponder == text && text.accessibilityFocused);
    text.accessibilityFocused = NO;
    CHECK(w.firstResponder != text);
    text.needsDisplay = NO;
    [(id)text setNeedsDisplay];
    CHECK(text.needsDisplay);
    NSView *plain = [NSView new];
    plain.needsDisplay = NO;
    CHECK([plain respondsToSelector:@selector(setNeedsDisplayInRect:)]);
    [plain setNeedsDisplayInRect:NSMakeRect(0, 0, 1, 1)];
    CHECK(plain.needsDisplay);

    NSFontDescriptor *d = [NSFont systemFontOfSize:12].fontDescriptor;
    CHECK([d fontDescriptorWithSize:20].pointSize == 20);
    CHECK([d fontDescriptorWithSymbolicTraits:NSFontDescriptorTraitBold].symbolicTraits & NSFontDescriptorTraitBold);

    NSTextTable *t = [NSTextTable new];
    t.numberOfColumns = 2;
    NSTextTableBlock *b = [[NSTextTableBlock alloc] initWithTable:t startingRow:1 rowSpan:1 startingColumn:0 columnSpan:2];
    [b setContentWidth:50 type:NSTextBlockPercentageValueType];
    [b setWidth:3 type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockPadding];
    NSTextTableBlock *c = [b copy];
    CHECK(c.table == t && c.columnSpan == 2 && c.contentWidth == 50 && [c widthForLayer:NSTextBlockPadding edge:NSMaxXEdge] == 3);
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.textBlocks = @[b];
    CHECK(p.textBlocks.count == 1 && ![NSParagraphStyle defaultParagraphStyle].textBlocks.count);
}

@interface Chooser : NSObject @property int calls; @property (strong) id last; @end
@implementation Chooser - (void)choose:(id)g { self.calls++; self.last = g; } @end
// A group made from words tells which of them was chosen.
static void groups(void) {
    Chooser *c = [Chooser new];
    NSToolbarItemGroup *g = [NSToolbarItemGroup groupWithItemIdentifier:@"look" titles:@[@"List", @"Icons", @"Tree"] selectionMode:NSToolbarItemGroupSelectionModeSelectOne labels:nil target:c action:@selector(choose:)];
    CHECK(g.subitems.count == 3 && [g.subitems[1].title isEqual:@"Icons"]);
    NSToolbarItem *part = g.subitems[1]; [NSApp sendAction:part.action to:part.target from:part];
    CHECK(c.calls == 1 && c.last == g && g.selectedIndex == 1 && [g isSelectedAtIndex:1] && ![g isSelectedAtIndex:0]);
    g = [NSToolbarItemGroup groupWithItemIdentifier:@"style" titles:@[@"B", @"I"] selectionMode:NSToolbarItemGroupSelectionModeSelectAny labels:@[@"Bold", @"Italic"] target:c action:@selector(choose:)];
    CHECK([g.subitems[0].label isEqual:@"Bold"]);
    for (part in g.subitems) [NSApp sendAction:part.action to:part.target from:part];
    CHECK([g isSelectedAtIndex:0] && [g isSelectedAtIndex:1]);
    part = g.subitems[0]; [NSApp sendAction:part.action to:part.target from:part];
    CHECK(![g isSelectedAtIndex:0] && [g isSelectedAtIndex:1] && c.calls == 4);
}
@interface Source : NSObject @property (copy) NSArray *list; @end
@implementation Source @end
// A pop-up button with one empty item gets its items through a binding.
static void offers(void) {
    Source *o = [Source new]; o.list = @[@"1"];
    NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 80, 24) pullsDown:NO]; [p addItemWithTitle:@""];
    [p bind:@"content" toObject:o withKeyPath:@"list" options:nil]; CHECK([p.itemTitles isEqual:@[@"1"]]);
    o.list = @[@"7"]; CHECK([p.itemTitles isEqual:@[@"7"]]); o.list = @[@"7", @"8"]; CHECK([p.itemTitles isEqual:(@[@"7", @"8"])]);
    [p unbind:@"content"];
}
@interface Seen : NSViewController @property (strong) NSMutableString *story; @end
@implementation Seen
- (void)loadView { self.story = [NSMutableString string]; self.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 120, 80)]; }
- (void)viewWillAppear { [self.story appendString:@"a"]; } - (void)viewDidAppear { [self.story appendString:self.view.window.visible ? @"A" : @"?"]; }
- (void)viewWillDisappear { [self.story appendString:@"d"]; } - (void)viewDidDisappear { [self.story appendString:@"D"]; }
@end
static void controllers(void) {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, 200) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO;
    Seen *a = [Seen new], *b = [Seen new]; [w.contentView addSubview:a.view]; CHECK([a.story isEqual:@""]);
    CHECK(a.view.nextResponder == a && a.nextResponder == w.contentView);
    [w orderFront:nil]; CHECK([a.story isEqual:@"aA"]); [w orderFront:nil]; CHECK([a.story isEqual:@"aA"]);
    [a addChildViewController:b]; CHECK(b.parentViewController == a && a.childViewControllers.count == 1);
    [a.view addSubview:b.view]; CHECK([b.story isEqual:@"aA"]); [b.view removeFromSuperview]; CHECK([b.story isEqual:@"aAdD"] && b.nextResponder == nil);
    [b removeFromParentViewController]; CHECK(!b.parentViewController && a.childViewControllers.count == 0);
    b.preferredContentSize = NSMakeSize(140, 90); [a presentViewControllerAsSheet:b];
    CHECK(b.presentingViewController == a && w.attachedSheet == b.view.window && b.view.frame.size.width == 140 && [b.story isEqual:@"aAdDaA"]);
    [b dismissController:nil]; CHECK(!b.presentingViewController && !w.attachedSheet && [b.story isEqual:@"aAdDaAdD"]);
    [w orderOut:nil]; CHECK([a.story isEqual:@"aAdD"]);
}

@interface Strip : NSView { @public int resets; } @end
@implementation Strip
- (void)resetCursorRects { resets++; }
@end

static void titles(void) {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(50, 50, 300, 200) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:YES];
    NSButton *close = [w standardWindowButton:NSWindowCloseButton], *zoom = [w standardWindowButton:NSWindowZoomButton];
    CHECK(close && close == [w standardWindowButton:NSWindowCloseButton] && close.enabled && !zoom.enabled && zoom.frame.origin.x > close.frame.origin.x);
    NSView *bar = close.superview, *mine = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 50, 20)];
    const CGFloat plain = w.frame.size.height, up = NSMaxY(w.frame);
    CHECK(bar && [w contentRectForFrameRect:w.frame].size.height == 200);
    // With a view in it, the bar takes a row and leaves the content as it is.
    mine.translatesAutoresizingMaskIntoConstraints = NO; [bar addSubview:mine];
    for (int i = 0; i < 3; i++) { const NSLayoutAttribute a[] = {NSLayoutAttributeLeading, NSLayoutAttributeTrailing, NSLayoutAttributeHeight}; [bar addConstraint:[NSLayoutConstraint constraintWithItem:mine attribute:a[i] relatedBy:NSLayoutRelationEqual toItem:bar attribute:a[i] multiplier:1 constant:0]]; }
    [bar addConstraint:[NSLayoutConstraint constraintWithItem:mine attribute:NSLayoutAttributeTop relatedBy:NSLayoutRelationEqual toItem:bar attribute:NSLayoutAttributeTop multiplier:1 constant:0]];
    [bar layoutSubtreeIfNeeded];
    CHECK(w.frame.size.height == plain + 28 && NSMaxY(w.frame) == up && w.contentView.frame.size.height == 200);
    CHECK(mine.window == w && NSEqualRects(mine.frame, NSMakeRect(0, 0, 300, 28)));
    // An empty toolbar shares the row, one with something in it gets its own.
    w.toolbar = [[NSToolbar alloc] initWithIdentifier:@"none"]; CHECK(w.frame.size.height == plain + 40 && bar.frame.size.height == 40);
    NSToolbar *other = [[NSToolbar alloc] initWithIdentifier:@"other"];
    CHECK(![w.toolbar _customizesAlwaysOnClickAndDrag]);
    w.toolbar.allowsUserCustomization = NO;
    [w.toolbar _setCustomizesAlwaysOnClickAndDrag:YES];
    CHECK([w.toolbar _customizesAlwaysOnClickAndDrag] && !w.toolbar.allowsUserCustomization);
    CHECK(![other _customizesAlwaysOnClickAndDrag] && !w.toolbar.customizationPaletteIsRunning);
    [w.toolbar _setFirstMoveableItemIndex:3];
    CHECK([w.toolbar _firstMoveableItemIndex] == 3 && [w.toolbar _customizesAlwaysOnClickAndDrag]);
    CHECK([other _firstMoveableItemIndex] == 0 && !w.toolbar.items.count);
    w.toolbar.allowsUserCustomization = YES;
    [w.toolbar _setCustomizesAlwaysOnClickAndDrag:NO];
    CHECK(![w.toolbar _customizesAlwaysOnClickAndDrag] && w.toolbar.allowsUserCustomization);
    CHECK([w.toolbar _firstMoveableItemIndex] == 3);
    [w.toolbar _setFirstMoveableItemIndex:0];
    CHECK([w.toolbar _firstMoveableItemIndex] == 0 && w.toolbar.allowsUserCustomization);
    [mine addSubview:close]; CHECK([w standardWindowButton:NSWindowCloseButton] == close && close.superview == mine);
    [mine removeFromSuperview]; CHECK(w.frame.size.height == plain + 40 && bar.hidden); w.toolbar = nil; CHECK(w.frame.size.height == plain);
    __block int closed = 0; id seen = [[NSNotificationCenter defaultCenter] addObserverForName:NSWindowWillCloseNotification object:w queue:nil usingBlock:^(NSNotification *n) { closed++; }];
    w.releasedWhenClosed = NO; [close performClick:nil]; CHECK(closed == 1); [[NSNotificationCenter defaultCenter] removeObserver:seen];
    NSWindow *bare = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 90, 90) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:YES];
    CHECK(![bare standardWindowButton:NSWindowCloseButton] && [NSWindow standardWindowButton:NSWindowZoomButton forStyleMask:NSWindowStyleMaskTitled].frame.size.width == 14);
}

int main(void) { @autoreleasepool {
    [NSApplication sharedApplication]; grid(); split(); scrolling(); support(); ordering(); groups(); offers(); controllers(); titles();
    Strip *asked = [[Strip alloc] initWithFrame:NSMakeRect(0, 0, 9, 9)]; NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 90, 90) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES];
    [w.contentView addSubview:asked]; [w resetCursorRects]; CHECK(asked->resets == 1);
    const CGFloat top = NSMaxY([[NSScreen mainScreen] visibleFrame]); CHECK(NSMaxY([w constrainFrameRect:NSMakeRect(5, top, 90, 90) toScreen:[NSScreen mainScreen]]) == top);
    // This program is not linked with Metal.
    CHECK(getenv("MXE_METAL") || !strcmp(getenv("QT_QUICK_BACKEND") ?: "", "software"));
    printf("arrange: %d checks, %d failures\n", checks, failures);
    return failures != 0;
} }
