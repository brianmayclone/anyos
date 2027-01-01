// Controls that a program draws into a picture of its own. `cells show` puts the
// picture into a window. The desktop paints most controls, so without one the
// checks of their pictures are left out.
#import <AppKit/AppKit.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("cells: line %d: %s\n", __LINE__, #x); } } while (0)
static int left_out;
#define PAINTED(x) do { if (getenv("MXE_DISPLAY")) CHECK(x); else left_out++; } while (0)
@interface NSView (Pictures)
- (NSBitmapImageRep *)bitmapImageRepForCachingDisplayInRect:(NSRect)r;
- (void)cacheDisplayInRect:(NSRect)r toBitmapImageRep:(NSBitmapImageRep *)b;
@end
static NSBitmapImageRep *drawn(NSView *v) { NSBitmapImageRep *b = [v bitmapImageRepForCachingDisplayInRect:v.bounds]; [v cacheDisplayInRect:v.bounds toBitmapImageRep:b]; return b; }
// How many pixels show something.
static long seen(NSBitmapImageRep *b) { long n = 0; const unsigned char *p = b.bitmapData; for (long i = 0; i < b.pixelsWide * b.pixelsHigh; i++) n += p[4 * i + 3] > 8; return n; }
static BOOL differ(NSView *a, NSView *b) { NSBitmapImageRep *x = drawn(a), *y = drawn(b); return memcmp(x.bitmapData, y.bitmapData, (size_t)(x.pixelsWide * x.pixelsHigh * 4)) != 0; }

@interface Flipped : NSView
@end
@implementation Flipped
- (BOOL)isFlipped { return YES; }
@end

// A list of its own, as Chromium opens it. Without a window it stays closed.
static void list(void) {
  NSPopUpButtonCell *c = [[NSPopUpButtonCell alloc] initTextCell:@"" pullsDown:NO]; NSMenu *m = [[NSMenu alloc] initWithTitle:@""];
  for (NSString *t in @[@"one", @"two", @"three"]) [m addItemWithTitle:t action:NULL keyEquivalent:@""].tag = (NSInteger)t.length;
  c.menu = m; CHECK(c.numberOfItems == 3 && c.indexOfSelectedItem == -1 && !c.selectedItem);
  [c selectItemAtIndex:1]; CHECK(c.indexOfSelectedItem == 1 && [c.titleOfSelectedItem isEqual:@"two"] && c.selectedItem == [m itemAtIndex:1]);
  [c selectItemWithTag:5]; CHECK([c.titleOfSelectedItem isEqual:@"three"] && [c.itemTitles isEqual:(@[@"one", @"two", @"three"])]);
  NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 80, 20)]; [c attachPopUpWithFrame:v.bounds inView:v]; [c performClickWithFrame:v.bounds inView:v];
  CHECK([m itemAtIndex:2].state == NSControlStateValueOff);
  [c removeItemAtIndex:2]; CHECK(c.numberOfItems == 2 && c.indexOfSelectedItem == -1); [c addItemWithTitle:@"four"]; CHECK([c.lastItem.title isEqual:@"four"]);
  NSPopUpButton *b = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 80, 20) pullsDown:NO]; [b addItemsWithTitles:@[@"a", @"b"]]; c = b.cell;
  CHECK(c.numberOfItems == 2); [c selectItemAtIndex:1]; CHECK(b.indexOfSelectedItem == 1 && [c.titleOfSelectedItem isEqual:@"b"]);
}

static void combo(void) {
  NSComboBox *b = [[NSComboBox alloc] initWithFrame:NSMakeRect(0, 0, 120, 26)]; NSCell *c = b.cell;
  CHECK([c isKindOfClass:NSClassFromString(@"NSComboBoxCell")] && c.controlView == b);
  NSButtonCell *arrow = [c valueForKey:@"_buttonCell"]; arrow.highlighted = YES;
  CHECK([arrow isKindOfClass:NSButtonCell.class] && [[c valueForKey:@"_buttonCell"] isHighlighted]);
  b.stringValue = @"100 %"; CHECK([c.stringValue isEqual:@"100 %"]);
}

@interface NSButton (Late) @property (copy) NSAttributedString *attributedTitle; @end
@interface NSButtonCell (Late) - (NSRect)drawTitle:(NSAttributedString *)s withFrame:(NSRect)r inView:(NSView *)v; @end
@interface TitleCell : NSButtonCell @end
static NSString *title_drawn;
@implementation TitleCell
- (NSRect)drawTitle:(NSAttributedString *)s withFrame:(NSRect)r inView:(NSView *)v { title_drawn = s.string; return [super drawTitle:s withFrame:r inView:v]; }
@end
static long red(NSBitmapImageRep *b) {
  long n = 0;
  for (NSInteger y = 0; y < b.pixelsHigh; y++) for (NSInteger x = 0; x < b.pixelsWide; x++) { NSColor *c = [b colorAtX:x y:y]; n += c.redComponent > .6 && c.greenComponent < .4 && c.blueComponent < .4; }
  return n;
}
// Text with a look of its own, and the steps that programs replace. SWT does both.
// Where the drawn text begins and ends.
static void ends(NSView *v, NSInteger *from, NSInteger *to) {
  NSBitmapImageRep *b = drawn(v); *from = b.pixelsWide; *to = -1;
  for (NSInteger x = 0; x < b.pixelsWide; x++) for (NSInteger y = 0; y < b.pixelsHigh; y++) { NSColor *c = [b colorAtX:x y:y]; if (c.alphaComponent > .5 && c.redComponent > .5) { if (x < *from) *from = x; if (x > *to) *to = x; } }
}
// The numbers for the middle and the right are not the same for both kinds of computers.
static void sides(void) {
  NSTextField *f = [NSTextField labelWithString:@"Side"]; f.frame = NSMakeRect(0, 0, 200, 20); f.textColor = NSColor.redColor; NSInteger a, b;
#if defined(__x86_64__)
  CHECK(NSTextAlignmentRight == 1 && NSTextAlignmentCenter == 2 && NSImageResizingModeStretch == 0);
#else
  CHECK(NSTextAlignmentRight == 2 && NSTextAlignmentCenter == 1 && NSImageResizingModeStretch == 1);
#endif
  for (int way = 0; way < 2; way++) for (int i = 0; i < 3; i++) {
    NSTextAlignment all[] = {NSTextAlignmentLeft, NSTextAlignmentCenter, NSTextAlignmentRight};
    if (way) { NSMutableParagraphStyle *p = [[NSMutableParagraphStyle alloc] init]; p.alignment = all[i]; CHECK(p.alignment == all[i]); f.attributedStringValue = [[NSAttributedString alloc] initWithString:@"Side" attributes:@{NSParagraphStyleAttributeName: p}]; } else f.alignment = all[i];
    ends(f, &a, &b); CHECK(i == 0 ? a < 10 && b < 60 : i == 1 ? a > 70 && b < 130 : a > 140 && b > 180);
  }
  // A long text asks for more lines where it has less room.
  NSCell *c = [[NSCell alloc] initTextCell:@"A long text that needs more than one line here"]; c.wraps = YES; NSSize one = c.cellSize, more = [c cellSizeForBounds:NSMakeRect(0, 0, one.width / 2.5, 1000)];
  CHECK(more.width <= one.width / 2.5 && more.height >= one.height * 2.5); CHECK([c cellSizeForBounds:NSMakeRect(0, 0, 1000, 1000)].height == one.height);
}
static void titles(void) {
  NSButton *b = [[NSButton alloc] initWithFrame:NSMakeRect(0, 0, 120, 28)]; b.title = @"Next";
  CHECK([b.attributedTitle.string isEqual:@"Next"] && !red(drawn(b)));
  b.attributedTitle = [[NSAttributedString alloc] initWithString:@"Finish" attributes:@{NSForegroundColorAttributeName: NSColor.redColor}];
  CHECK([b.title isEqual:@"Finish"] && red(drawn(b)) > 10);
  b.title = @"Back"; CHECK([b.attributedTitle.string isEqual:@"Back"] && !red(drawn(b)));
  TitleCell *c = [[TitleCell alloc] init]; c.title = @"Own"; b.cell = c; b.title = @"Own"; drawn(b); CHECK([title_drawn isEqual:@"Own"]);
  // Without a colour the text has the one of the control, also in the dark.
  NSTextField *f = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 120, 22)], *g = [[NSTextField alloc] initWithFrame:f.frame];
  f.bordered = g.bordered = f.editable = g.editable = f.drawsBackground = g.drawsBackground = NO; f.textColor = g.textColor = NSColor.redColor;
  f.stringValue = @"Language"; g.attributedStringValue = [[NSAttributedString alloc] initWithString:@"Language" attributes:@{NSFontAttributeName: g.font}];
  CHECK(red(drawn(f)) > 10 && !differ(f, g));
  // The font is the control's too, and two lines that fit in it are both there.
  f.font = g.font = [NSFont systemFontOfSize:9]; g.attributedStringValue = [[NSAttributedString alloc] initWithString:@"Language"]; long small = red(drawn(g));
  CHECK(!differ(f, g)); g.font = [NSFont boldSystemFontOfSize:15]; CHECK(red(drawn(g)) > small * 1.5);
  NSMutableParagraphStyle *lines = [[NSMutableParagraphStyle alloc] init]; lines.lineBreakMode = NSLineBreakByWordWrapping; g.font = [NSFont systemFontOfSize:9]; [(NSCell *)g.cell setWraps:YES];
  g.attributedStringValue = [[NSAttributedString alloc] initWithString:@"Language\nLanguage" attributes:@{NSParagraphStyleAttributeName: lines}]; CHECK(red(drawn(g)) > small * 1.8);
}

// Very wide content, as programs use it for an endless scroll view. The desktop must go on with this program.
static void wide(void) {
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 200, 100) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; w.releasedWhenClosed = NO;
  NSScrollView *s = [[NSScrollView alloc] initWithFrame:w.contentView.bounds]; NSView *d = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 150000, 50)]; s.hasHorizontalScroller = YES; s.documentView = d; [w.contentView addSubview:s];
  NSButton *b = [NSButton buttonWithTitle:@"Still here" target:nil action:NULL]; [d addSubview:b];
  [w orderFront:nil]; d.frameSize = NSMakeSize(160000, 50); [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.3]];
  CHECK(seen(drawn(b)) >= 40); [w close];
}

int main(int argc, char **argv) {
  @autoreleasepool {
    [NSApplication sharedApplication]; list(); combo(); sides(); titles(); NSView *all = [[Flipped alloc] initWithFrame:NSMakeRect(0, 0, 300, 260)]; CGFloat y = 10;
    NSButton *push = [NSButton buttonWithTitle:@"Push" target:nil action:NULL], *main = [NSButton buttonWithTitle:@"Default" target:nil action:NULL], *check = [NSButton checkboxWithTitle:@"Checked" target:nil action:NULL], *radio = [NSButton radioButtonWithTitle:@"Radio" target:nil action:NULL];
    main.keyEquivalent = @"\r"; check.state = NSControlStateValueOn; NSPopUpButton *list = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 160, 28) pullsDown:NO]; [list addItemsWithTitles:@[@"One", @"Two"]]; [list selectItemAtIndex:1];
    NSSlider *slide = [NSSlider sliderWithValue:30 minValue:0 maxValue:100 target:nil action:NULL]; NSProgressIndicator *bar = [[NSProgressIndicator alloc] initWithFrame:NSMakeRect(0, 0, 160, 12)]; bar.indeterminate = NO; bar.doubleValue = 60; NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 160, 28)]; field.stringValue = @"Text"; ((NSCell *)field.cell).bezeled = YES;
    NSArray *views = @[push, main, check, radio, list, slide, bar, field];
    for (NSView *v in views) { NSRect f = v.frame; f.origin = NSMakePoint(10, y); v.frame = f; y += f.size.height + 4; long n = seen(drawn(v)); if (v == slide || v == bar) PAINTED(n >= 40); else CHECK(n >= 40); if (n < 40 && getenv("MXE_DISPLAY")) printf("cells: %s shows %ld pixels\n", object_getClassName(v), n); [all addSubview:v]; }
    NSButton *off = [NSButton checkboxWithTitle:@"Checked" target:nil action:NULL]; off.frame = check.frame; PAINTED(differ(off, check)); off.state = NSControlStateValueOn; CHECK(!differ(off, check)); off.enabled = NO; PAINTED(differ(off, check));
    NSSlider *other = [NSSlider sliderWithValue:80 minValue:0 maxValue:100 target:nil action:NULL]; other.frame = slide.frame; PAINTED(differ(other, slide)); other.doubleValue = 30; CHECK(!differ(other, slide));
    NSSliderCell *c = (NSSliderCell *)slide.cell; CHECK([c isKindOfClass:[NSSliderCell class]]); CHECK(c.doubleValue == 30); c.integerValue = 40; CHECK(slide.doubleValue == 40); slide.doubleValue = 30; CHECK(c.floatValue == 30); { NSSliderCell *free = [[NSSliderCell alloc] init]; free.doubleValue = .5; CHECK(free.doubleValue == .5); } NSRect k = [c knobRectFlipped:NO]; CHECK(NSMidX(k) > 20 && NSMidX(k) < slide.bounds.size.width / 2); CHECK(!c.vertical);
    wide();
    NSBitmapImageRep *b = drawn(all); PAINTED(seen(b) > 2000); if (left_out) printf("cells: no desktop, %d checks left out\n", left_out); printf("cells: %d checks, %d failures\n", checks, failures); fflush(stdout);
    if (argc > 1 && !strcmp(argv[1], "show")) { NSImage *i = [[NSImage alloc] initWithSize:all.frame.size]; [i addRepresentation:b]; NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 300, 260) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; NSImageView *v = [[NSImageView alloc] initWithFrame:NSMakeRect(0, 0, 300, 260)]; v.image = i; w.title = @"Cells"; w.contentView = v; [w makeKeyAndOrderFront:nil]; [NSApp run]; }
  }
  return failures != 0;
}
