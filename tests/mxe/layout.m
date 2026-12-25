// Views placed by rules: anchors, priorities, texts of rules, stacks, windows.
#import <AppKit/AppKit.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
#define FRAME(v, a, b, c, d) do { NSRect f_ = (v).frame; checks++; if (!NSEqualRects(f_, NSMakeRect(a, b, c, d))) { failures++; printf("FAIL %d: %s is %s\n", __LINE__, #v, NSStringFromRect(f_).UTF8String); } } while (0)

@interface Upside : NSView
@end
@implementation Upside
- (BOOL)isFlipped { return YES; }
@end
@interface Sized : NSView
@property NSSize wish;
@end
@implementation Sized
- (NSSize)intrinsicContentSize { return self.wish; }
@end
@interface Late : NSView
@property int calls;
@end
@implementation Late { BOOL _made; }
- (void)updateConstraints { self.calls++; if (!_made) { _made = YES; [self.subviews[0].widthAnchor constraintEqualToConstant:33].active = YES; } [super updateConstraints]; }
@end
static NSView *add(NSView *p, NSView *v) { v.translatesAutoresizingMaskIntoConstraints = NO; [p addSubview:v]; return v; }
static Sized *sized(CGFloat w, CGFloat h) { Sized *s = [Sized new]; s.wish = NSMakeSize(w, h); return s; }

static void anchors(void) {
  NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 300, 200)], *a = add(top, [NSView new]), *b = add(top, [NSView new]);
  [NSLayoutConstraint activateConstraints:@[[a.leadingAnchor constraintEqualToAnchor:top.leadingAnchor constant:10], [a.topAnchor constraintEqualToAnchor:top.topAnchor constant:5], [a.widthAnchor constraintEqualToConstant:80], [a.heightAnchor constraintEqualToAnchor:a.widthAnchor multiplier:.5],
    [b.leadingAnchor constraintEqualToAnchor:a.trailingAnchor constant:8], [b.trailingAnchor constraintEqualToAnchor:top.trailingAnchor constant:-10], [b.centerYAnchor constraintEqualToAnchor:a.centerYAnchor], [b.heightAnchor constraintEqualToConstant:20]]];
  [top layoutSubtreeIfNeeded]; FRAME(a, 10, 5, 80, 40); FRAME(b, 98, 15, 192, 20); [top setFrameSize:NSMakeSize(500, 200)]; [top layoutSubtreeIfNeeded]; FRAME(b, 98, 15, 392, 20);
  NSLayoutConstraint *w = a.constraints[0]; CHECK(w.isActive && w.constant == 80); w.constant = 100; [top layoutSubtreeIfNeeded]; FRAME(a, 10, 5, 100, 50); w.active = NO; CHECK(!w.isActive); [a.widthAnchor constraintEqualToConstant:60].active = YES; [top layoutSubtreeIfNeeded]; FRAME(a, 10, 5, 60, 30);
  CHECK(top.constraints.count == 5); [a removeFromSuperview]; CHECK(top.constraints.count == 1); [top layoutSubtreeIfNeeded]; CHECK(NSMaxX(b.frame) == 490);
  NSView *up = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)], *c = add(up, [NSView new]); [NSLayoutConstraint activateConstraints:@[[c.topAnchor constraintEqualToAnchor:up.topAnchor constant:10], [c.leftAnchor constraintEqualToAnchor:up.leftAnchor], [c.widthAnchor constraintEqualToAnchor:up.widthAnchor], [c.heightAnchor constraintEqualToConstant:30]]]; [up layoutSubtreeIfNeeded]; FRAME(c, 0, 60, 100, 30);
  BOOL thrown = NO; @try { [a.leadingAnchor constraintEqualToAnchor:c.leadingAnchor].active = YES; } @catch (NSException *e) { thrown = YES; } CHECK(thrown);
}
static void priorities(void) {
  NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 200, 50)]; Sized *a = sized(60, 20), *b = sized(60, 20); add(top, a); add(top, b);
  [NSLayoutConstraint activateConstraints:[NSLayoutConstraint constraintsWithVisualFormat:@"H:|-[a]-10-[b]-|" options:NSLayoutFormatAlignAllTop metrics:nil views:NSDictionaryOfVariableBindings(a, b)]]; [NSLayoutConstraint activateConstraints:[NSLayoutConstraint constraintsWithVisualFormat:@"V:|[a]" options:0 metrics:nil views:@{@"a" : a}]];
  [a setContentHuggingPriority:251 forOrientation:NSLayoutConstraintOrientationHorizontal]; [top layoutSubtreeIfNeeded]; FRAME(a, 20, 0, 60, 20); FRAME(b, 90, 0, 90, 20);
  [a setContentHuggingPriority:249 forOrientation:NSLayoutConstraintOrientationHorizontal]; [top layoutSubtreeIfNeeded]; FRAME(a, 20, 0, 90, 20); FRAME(b, 120, 0, 60, 20);
  [b setContentCompressionResistancePriority:749 forOrientation:NSLayoutConstraintOrientationHorizontal]; [top setFrameSize:NSMakeSize(140, 50)]; [top layoutSubtreeIfNeeded]; FRAME(a, 20, 0, 60, 20); FRAME(b, 90, 0, 30, 20);
  a.wish = NSMakeSize(70, 20); [a invalidateIntrinsicContentSize]; [top layoutSubtreeIfNeeded]; FRAME(a, 20, 0, 70, 20); FRAME(b, 100, 0, 20, 20);
}
static void formats(void) {
  NSView *a = [NSView new], *b = [NSView new]; NSDictionary *v = NSDictionaryOfVariableBindings(a, b), *m = @{@"gap" : @12, @"high" : @700}; NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 300, 100)]; add(top, a); add(top, b);
  NSArray *r = [NSLayoutConstraint constraintsWithVisualFormat:@"|-gap-[a(>=50@high,<=80)]-(>=5,<=9)-[b(==a)]" options:NSLayoutFormatAlignAllCenterY | NSLayoutFormatAlignAllBottom metrics:m views:v]; CHECK(r.count == 8); NSLayoutConstraint *c = r[1]; CHECK(c.relation == NSLayoutRelationGreaterThanOrEqual && c.constant == 50 && c.priority == 700 && c.firstItem == a && c.firstAttribute == NSLayoutAttributeWidth);
  r = [NSLayoutConstraint constraintsWithVisualFormat:@"V:|[a][b]|" options:0 metrics:nil views:v]; CHECK(r.count == 3 && [r[1] secondAttribute] == NSLayoutAttributeBottom && [r[2] firstItem] == top); int bad = 0; for (NSString *f in @[@"[a", @"[c]", @"[a]-(>=x)-[b]", @"[a]]"]) @try { [NSLayoutConstraint constraintsWithVisualFormat:f options:0 metrics:m views:v]; } @catch (NSException *e) { bad++; } CHECK(bad == 4);
}
static void stacks(void) {
  NSStackView *s = [NSStackView stackViewWithViews:@[sized(40, 20), sized(60, 30), sized(20, 10)]]; NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 400, 100)]; [top addSubview:s]; NSArray<NSView *> *v = s.arrangedSubviews; CHECK(v.count == 3 && NSEqualSizes(s.fittingSize, NSMakeSize(136, 30)));
  [NSLayoutConstraint activateConstraints:@[[s.leadingAnchor constraintEqualToAnchor:top.leadingAnchor], [s.topAnchor constraintEqualToAnchor:top.topAnchor]]]; [top layoutSubtreeIfNeeded]; CHECK(NSEqualSizes(s.frame.size, NSMakeSize(136, 30))); FRAME(v[0], 0, 5, 40, 20); FRAME(v[1], 48, 0, 60, 30); FRAME(v[2], 116, 10, 20, 10);
  v[1].hidden = YES; [top layoutSubtreeIfNeeded]; FRAME(v[2], 48, 5, 20, 10); CHECK(s.frame.size.width == 68); v[1].hidden = NO; s.distribution = NSStackViewDistributionFillEqually; NSLayoutConstraint *w = [s.widthAnchor constraintEqualToConstant:196]; w.active = YES; [top layoutSubtreeIfNeeded]; FRAME(v[0], 0, 5, 60, 20); FRAME(v[2], 136, 10, 60, 10);
  s.distribution = NSStackViewDistributionEqualSpacing; [top layoutSubtreeIfNeeded]; FRAME(v[1], 78, 0, 60, 30); s.distribution = NSStackViewDistributionFill; s.orientation = NSUserInterfaceLayoutOrientationVertical; s.alignment = NSLayoutAttributeLeading; s.edgeInsets = NSEdgeInsetsMake(3, 4, 5, 6); w.active = NO; [top layoutSubtreeIfNeeded]; CHECK(NSEqualSizes(s.frame.size, NSMakeSize(70, 84))); FRAME(v[0], 4, 61, 40, 20); FRAME(v[2], 4, 5, 20, 10);
  [v[0] removeFromSuperview]; CHECK(s.arrangedSubviews.count == 2); [s setCustomSpacing:2 afterView:v[1]]; [top layoutSubtreeIfNeeded]; CHECK(s.frame.size.height == 50);
}
static void others(void) {
  // Views with masks inside of views with rules, guides, rules that come late.
  NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)], *a = add(top, [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 100, 50)]), *in = [[NSView alloc] initWithFrame:NSMakeRect(10, 10, 80, 30)]; in.autoresizingMask = NSViewWidthSizable; [a addSubview:in]; NSView *deep = add(in, [NSView new]);
  [NSLayoutConstraint activateConstraints:@[[a.leftAnchor constraintEqualToAnchor:top.leftAnchor], [a.rightAnchor constraintEqualToAnchor:top.rightAnchor], [a.topAnchor constraintEqualToAnchor:top.topAnchor], [a.heightAnchor constraintEqualToConstant:50], [deep.rightAnchor constraintEqualToAnchor:in.rightAnchor constant:-5], [deep.widthAnchor constraintEqualToConstant:12]]]; [top layoutSubtreeIfNeeded]; FRAME(a, 0, 0, 200, 50); FRAME(in, 10, 10, 180, 30); CHECK(deep.frame.origin.x == 163 && deep.frame.size.width == 12);
  NSLayoutGuide *g = [NSLayoutGuide new]; [top addLayoutGuide:g]; NSView *b = add(top, [NSView new]); [NSLayoutConstraint activateConstraints:@[[g.leftAnchor constraintEqualToAnchor:top.leftAnchor constant:30], [g.widthAnchor constraintEqualToConstant:40], [g.topAnchor constraintEqualToAnchor:a.bottomAnchor], [g.heightAnchor constraintEqualToConstant:6], [b.centerXAnchor constraintEqualToAnchor:g.centerXAnchor], [b.widthAnchor constraintEqualToConstant:10]]]; [top layoutSubtreeIfNeeded]; CHECK(b.frame.origin.x == 45 && NSEqualRects(g.frame, NSMakeRect(30, 50, 40, 6))); [top removeLayoutGuide:g]; CHECK(top.layoutGuides.count == 0);
  Late *l = [[Late alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)]; NSView *c = add(l, [NSView new]); [l layoutSubtreeIfNeeded]; CHECK(l.calls == 1 && c.frame.size.width == 33); l.needsUpdateConstraints = YES; [l layoutSubtreeIfNeeded]; CHECK(l.calls == 2);
}
static void controls(void) {
  NSView *top = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 200, 300)]; NSTextField *t = [NSTextField wrappingLabelWithString:@"A longer text that does not fit into a single line of this width, and so continues."], *n = [NSTextField labelWithString:@"Name:"], *f = [NSTextField textFieldWithString:@""]; add(top, t); add(top, n); add(top, f); [t setContentCompressionResistancePriority:200 forOrientation:NSLayoutConstraintOrientationHorizontal];
  NSDictionary *v = NSDictionaryOfVariableBindings(t, n, f); for (NSString *r in @[@"|-10-[t]-10-|", @"V:|-10-[t]-6-[f]", @"|-10-[n]-6-[f]-10-|"]) [NSLayoutConstraint activateConstraints:[NSLayoutConstraint constraintsWithVisualFormat:r options:0 metrics:nil views:v]]; [n.firstBaselineAnchor constraintEqualToAnchor:f.firstBaselineAnchor].active = YES; [top layoutSubtreeIfNeeded];
  CHECK(t.frame.size.width == 180 && t.frame.size.height > 40 && NSMaxY(t.frame) == 290); CHECK(NSMaxY(f.frame) == NSMinY(t.frame) - 6 && NSMaxX(f.frame) == 190); CHECK(fabs(NSMidY(n.frame) - NSMidY(f.frame)) <= 1); CGFloat old = f.frame.origin.x; n.stringValue = @"A longer name:"; [top layoutSubtreeIfNeeded]; CHECK(f.frame.origin.x > old + 30); CGFloat h = t.frame.size.height; [top setFrameSize:NSMakeSize(400, 300)]; [top layoutSubtreeIfNeeded]; CHECK(t.frame.size.height < h);
  NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 100, 60) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:YES]; NSView *b = add(w.contentView, sized(300, 200)); [NSLayoutConstraint activateConstraints:[NSLayoutConstraint constraintsWithVisualFormat:@"|-20-[b]-20-|" options:0 metrics:nil views:@{@"b" : b}]]; [NSLayoutConstraint activateConstraints:[NSLayoutConstraint constraintsWithVisualFormat:@"V:|-20-[b]-20-|" options:0 metrics:nil views:@{@"b" : b}]]; [w layoutIfNeeded]; CHECK(NSEqualSizes([w.contentView frame].size, NSMakeSize(340, 240))); FRAME(b, 20, 20, 300, 200);
}
// A list without a border is as low as a line of text and stands on the line of its label.
static void lists(void) {
  NSView *top = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 300, 24)]; NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO]; [p addItemWithTitle:@"C"]; CGFloat high = p.intrinsicContentSize.height; p.bordered = NO; CHECK(p.intrinsicContentSize.height < high && p.intrinsicContentSize.height <= 24);
  NSTextField *l = [NSTextField labelWithString:@"Line:"]; add(top, l); add(top, p); [NSLayoutConstraint activateConstraints:@[[l.leftAnchor constraintEqualToAnchor:top.leftAnchor], [l.centerYAnchor constraintEqualToAnchor:top.centerYAnchor], [p.leftAnchor constraintEqualToAnchor:l.rightAnchor constant:8], [p.firstBaselineAnchor constraintEqualToAnchor:l.firstBaselineAnchor]]]; [top layoutSubtreeIfNeeded];
  CHECK(fabs(NSMidY(p.frame) - NSMidY(l.frame)) <= 1.5); CHECK(NSMinY(p.frame) >= 0 && NSMaxY(p.frame) <= 24);
}
static void ratio(void) {
  // A square picture in a row that is lower than the picture: the height decides.
  NSView *top = [[Upside alloc] initWithFrame:NSMakeRect(0, 0, 200, 28)]; NSImageView *i = add(top, [NSImageView imageViewWithImage:[[NSImage alloc] initWithSize:NSMakeSize(32, 32)]]);
  [NSLayoutConstraint activateConstraints:@[[i.widthAnchor constraintEqualToAnchor:i.heightAnchor multiplier:1], [i.topAnchor constraintEqualToAnchor:top.topAnchor constant:6], [top.bottomAnchor constraintEqualToAnchor:i.bottomAnchor constant:6], [i.leadingAnchor constraintEqualToAnchor:top.leadingAnchor constant:3]]];
  [top layoutSubtreeIfNeeded]; FRAME(i, 3, 6, 16, 16);
}
static void scanner(void) {
  NSScanner *s = [NSScanner scannerWithString:@" 12 -7.5e1 abc; 0xFFz 99999999999"]; int i = 0; double d = 0; NSString *t = nil; unsigned h = 0; CHECK([s scanInt:&i] && i == 12 && [s scanDouble:&d] && d == -75 && ![s scanInt:&i]); CHECK([s scanUpToString:@";" intoString:&t] && [t isEqual:@"abc"] && [s scanString:@";" intoString:nil] && [s scanHexInt:&h] && h == 255 && !s.isAtEnd); CHECK([s scanCharactersFromSet:NSCharacterSet.letterCharacterSet intoString:&t] && [t isEqual:@"z"] && [s scanInt:&i] && i == INT_MAX && s.isAtEnd && ![s scanDouble:&d]);
}
static void bar(void) {
  NSScroller *s = [[NSScroller alloc] initWithFrame:NSMakeRect(0, 0, 12, 200)]; CHECK(s.knobProportion == 1); s.knobProportion = .25; s.doubleValue = .5; CHECK(s.hitPart == NSScrollerNoPart);
  CHECK(NSEqualRects([s rectForPart:NSScrollerKnob], NSMakeRect(0, 75, 12, 50))); CHECK(NSEqualRects([s rectForPart:NSScrollerKnobSlot], NSMakeRect(0, 0, 12, 200)));
  s.knobProportion = 7; CHECK(s.knobProportion == 1); [s layout]; CHECK([NSScroller scrollerWidthForControlSize:NSControlSizeRegular scrollerStyle:NSScrollerStyleLegacy] > 0);
}

int main(void) { @autoreleasepool {
  [NSApplication sharedApplication]; bar(); anchors(); priorities(); formats(); stacks(); others(); controls(); lists(); ratio(); scanner(); printf("layout: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
