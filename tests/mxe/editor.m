// Texts of several lines. Without arguments: checks that need no desktop. With
// "window": two of them, used by tests/compat/mxe_editor.py.
#import <AppKit/AppKit.h>
#include <stdio.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

// What arrives from the desktop, see system/mxe/appkit/display.h.
typedef struct { int32_t kind; uint32_t window; int32_t v[6]; } Event;
enum { CHANGE = 2, FOCUS = 4, BLUR };
@interface NSView (Desktop)
- (void)_used:(const Event *)e text:(NSString *)t;
@end
static void use(NSView *v, int what, int from, int to, NSString *t) { Event e = {.kind = 11, .v = {what, 0, 0, from, to}}; [v _used:&e text:t]; }

// Hands out what a nib holds.
@interface Kept : NSCoder { @public NSDictionary *has; }
@end
@implementation Kept
- (BOOL)allowsKeyedCoding { return YES; } - (BOOL)containsValueForKey:(NSString *)k { return has[k] != nil; } - (id)decodeObjectForKey:(NSString *)k { return has[k]; } - (double)decodeDoubleForKey:(NSString *)k { return [has[k] doubleValue]; } - (NSInteger)decodeIntegerForKey:(NSString *)k { return [has[k] integerValue]; }
@end
@interface Writer : NSObject <NSTextViewDelegate> { @public int begun, changed, ended, chosen; NSRange range; NSString *with; BOOL refuses, says; NSTextView *log; }
@end
@implementation Writer
- (void)say:(NSString *)s { if (says) { printf("%s\n", s.UTF8String); fflush(stdout); } }
- (void)textDidBeginEditing:(NSNotification *)n { begun++; [self say:@"begun"]; } - (void)textDidEndEditing:(NSNotification *)n { ended++; [self say:@"ended"]; } - (void)textViewDidChangeSelection:(NSNotification *)n { chosen++; }
- (void)textDidChange:(NSNotification *)n { changed++; [self say:[NSString stringWithFormat:@"text %@.", [[n.object string] stringByReplacingOccurrencesOfString:@"\n" withString:@"|"]]]; }
- (BOOL)textView:(NSTextView *)v shouldChangeTextInRange:(NSRange)r replacementString:(NSString *)s { range = r; with = s; return !refuses && ![s isEqual:@"#"]; }
- (void)upper:(id)s { NSTextView *v = log.window.initialFirstResponder ? (id)log.window.initialFirstResponder : log; NSRange r = v.selectedRange; if (r.length) [v insertText:[[v.string substringWithRange:r] uppercaseString] replacementRange:r]; }
- (void)add:(id)s { [log.textStorage appendAttributedString:[[NSAttributedString alloc] initWithString:[NSString stringWithFormat:@"\nLine %lu", (unsigned long)[log.string componentsSeparatedByString:@"\n"].count]]]; [log scrollRangeToVisible:NSMakeRange(log.string.length, 0)]; [self say:@"added"]; }
@end

int main(int argc, char **argv) { @autoreleasepool {
  Writer *w = [Writer new];
  if (argc > 1) {
    [NSApplication sharedApplication]; NSWindow *o = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, 420, 330) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; o.title = @"Texts"; o.releasedWhenClosed = NO; w->says = YES;
    NSScrollView *a = [NSTextView scrollableTextView], *b = [NSTextView scrollableTextView]; a.frame = NSMakeRect(20, 190, 380, 120); b.frame = NSMakeRect(20, 60, 380, 110); [o.contentView addSubview:a]; [o.contentView addSubview:b]; NSTextView *t = a.documentView; t.delegate = w; t.string = @"Grüße 😀"; w->log = b.documentView; w->log.editable = NO; w->log.font = [NSFont userFixedPitchFontOfSize:12];
    w->log.string = @"This text cannot be edited, and it is so long that it has to go on in a second line of the area.\nLine 1"; NSButton *u = [NSButton buttonWithTitle:@"Upper" target:w action:@selector(upper:)], *n = [NSButton buttonWithTitle:@"Add" target:w action:@selector(add:)]; u.frame = NSMakeRect(20, 16, 90, 28); n.frame = NSMakeRect(120, 16, 90, 28); [o.contentView addSubview:u]; [o.contentView addSubview:n];
    o.initialFirstResponder = t; [o makeKeyAndOrderFront:nil]; printf("texts ready\n"); fflush(stdout); [NSApp run]; return 0;
  }

  // The program changes the text
  NSTextView *v = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)]; v.delegate = w; CHECK(v.string.length == 0 && v.editable && v.selectable && v.textStorage && v.layoutManager.textContainers[0] == v.textContainer && v.textContainer.textView == v && v.textStorage.layoutManagers[0] == v.layoutManager);
  v.string = @"One\nTwo"; CHECK([v.string isEqual:@"One\nTwo"] && [v.textStorage.string isEqual:v.string] && !w->changed && !w->begun); v.selectedRange = NSMakeRange(4, 3); CHECK(w->chosen == 1 && NSEqualRanges(v.selectedRange, NSMakeRange(4, 3)));
  [v.textStorage replaceCharactersInRange:NSMakeRange(0, 3) withString:@"First"]; CHECK([v.string isEqual:@"First\nTwo"] && NSEqualRanges(v.selectedRange, NSMakeRange(6, 3))); [v insertText:@"2"]; CHECK([v.string isEqual:@"First\n2"] && NSEqualRanges(v.selectedRange, NSMakeRange(7, 0)) && w->changed == 1 && w->begun == 1);
  [[v.textStorage mutableString] appendString:@"!"]; CHECK([v.string isEqual:@"First\n2!"]); v.selectedRange = NSMakeRange(90, 9); CHECK(NSEqualRanges(v.selectedRange, NSMakeRange(8, 0))); [v insertText:@"x" replacementRange:NSMakeRange(50, 1)]; CHECK(v.string.length == 8);

  // The user does
  v.string = @"Grüße 😀"; use(v, BLUR, 0, 0, v.string); CHECK(w->ended == 1); w->begun = w->changed = w->ended = 0; use(v, BLUR, 0, 0, v.string); CHECK(!w->ended); use(v, FOCUS, 0, 0, v.string);
  use(v, CHANGE, 8, 8, @"Grüße! 😀"); CHECK([v.string isEqual:@"Grüße! 😀"] && NSEqualRanges(w->range, NSMakeRange(5, 0)) && [w->with isEqual:@"!"] && w->changed == 1 && NSEqualRanges(v.selectedRange, NSMakeRange(6, 0)));
  use(v, CHANGE, 13, 13, @"Grüße! 😁"); CHECK(NSEqualRanges(w->range, NSMakeRange(7, 2)) && [w->with isEqual:@"😁"] && NSEqualRanges(v.selectedRange, NSMakeRange(9, 0))); // whole characters, although half of it is the same
  use(v, CHANGE, 8, 8, @"Grüße!"); CHECK(NSEqualRanges(w->range, NSMakeRange(6, 3)) && w->with.length == 0 && w->changed == 3); w->refuses = YES; use(v, CHANGE, 1, 1, @"G"); CHECK([v.string isEqual:@"Grüße!"] && w->changed == 3); w->refuses = NO;
  v.string = @"aaa"; use(v, CHANGE, 4, 4, @"aaaa"); CHECK([v.string isEqual:@"aaaa"] && w->range.length == 0 && [w->with isEqual:@"a"]); use(v, BLUR, 1, 3, @"aaaa"); CHECK(w->begun == 1 && w->ended == 1 && NSEqualRanges(v.selectedRange, NSMakeRange(1, 2)));

  // Clipboard, properties, attributes
  [v copy:nil]; CHECK([[NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString] isEqual:@"aa"]); [v cut:nil]; CHECK([v.string isEqual:@"aa"]); [v paste:nil]; CHECK([v.string isEqual:@"aaaa"]); [v selectAll:nil]; CHECK(v.selectedRange.length == 4);
  v.editable = NO; int before = w->changed; [v insertText:@"no"]; [v paste:nil]; CHECK([v.string isEqual:@"aaaa"] && w->changed == before); v.selectable = NO; CHECK(!v.acceptsFirstResponder); v.editable = YES; CHECK(v.selectable);
  [v.textStorage addAttribute:NSForegroundColorAttributeName value:NSColor.redColor range:NSMakeRange(1, 1)]; NSRange r; CHECK([v.textStorage attribute:NSForegroundColorAttributeName atIndex:1 effectiveRange:&r] == NSColor.redColor && r.length == 1); v.font = [NSFont boldSystemFontOfSize:20]; CHECK(v.textStorage.font.pointSize == 20);

  // Size, containers, scroll view
  v.string = @"A line that is much too long for the width of this view, which makes several of it."; CGFloat h = [v.layoutManager usedRectForTextContainer:v.textContainer].size.height; CHECK(h > 60); [v setFrameSize:NSMakeSize(2000, 100)]; CHECK([v.layoutManager usedRectForTextContainer:v.textContainer].size.height < h / 2); [v sizeToFit]; CHECK(v.frame.size.height < 40 && v.frame.size.width == 2000);
  // The parts of a text in a nib know when another one is gone, in any order.
  { NSLayoutManager *m; NSTextContainer *c; @autoreleasepool { NSTextStorage *t = [[NSTextStorage alloc] initWithString:@"from a nib"]; Kept *k = [Kept new]; k->has = @{@"NSTextStorage": t}; m = [[NSLayoutManager alloc] initWithCoder:k]; CHECK(m.textStorage == t && [t.layoutManagers isEqual:@[m]]);
      k->has = @{@"NSLayoutManager": m, @"NSWidth": @120}; c = [[NSTextContainer alloc] initWithCoder:k]; CHECK(c.layoutManager == m && [m.textContainers isEqual:@[c]]); k->has = nil; } CHECK(m.textStorage == nil); @autoreleasepool { m = nil; } CHECK(c.layoutManager == nil); }
  NSTextStorage *s = [[NSTextStorage alloc] initWithString:@"shared"]; NSLayoutManager *m = [NSLayoutManager new]; [s addLayoutManager:m]; NSTextContainer *c = [[NSTextContainer alloc] initWithSize:NSMakeSize(100, 1e7)]; [m addTextContainer:c]; NSTextView *k = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 100, 50) textContainer:c]; CHECK([k.string isEqual:@"shared"] && k.textStorage == s);
  NSScrollView *box = [NSTextView scrollableTextView]; box.frame = NSMakeRect(0, 0, 300, 200); CHECK([box.documentView isKindOfClass:NSTextView.class] && box.documentView.frame.size.height == box.contentSize.height); CHECK([[[NSText alloc] initWithFrame:NSZeroRect] isKindOfClass:NSTextView.class]);
  printf("editor: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
