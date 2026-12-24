// Grids and split views.
#import <AppKit/AppKit.h>
#include <stdio.h>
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
int main(void) { @autoreleasepool {
    [NSApplication sharedApplication]; grid(); split();
    printf("arrange: %d checks, %d failures\n", checks, failures);
    return failures != 0;
} }
