// Document ownership and editing without loading a nib or touching the disk.
#import <AppKit/AppKit.h>
#include <stdio.h>

#define CHECK(code, expr) do { if (!(expr)) { printf("FAIL %d: %s\n", code, #expr); return code; } } while (0)

@interface TestTextView : NSTextView
@property NSUInteger forwarded;
@end
@implementation TestTextView
- (void)setNeedsDisplayInRect:(NSRect)rect {
  if (++_forwarded == 1) [self setNeedsDisplayInRect:rect avoidAdditionalLayout:YES];
}
@end

@interface TestController : NSDocumentController
@end
@implementation TestController
- (instancetype)init {
  if ((self = [super init])) [self setAutosavingDelay:2.75];
  return self;
}
@end

@interface TestDocument : NSDocument
@property NSUInteger marker;
@end
@implementation TestDocument
- (instancetype)init {
  if ((self = [super init])) _marker = 42;
  return self;
}
@end

@interface TestStorage : NSObject <NSGlyphStorage>
@property (strong) NSAttributedString *text;
@property NSUInteger inserted;
@property NSGlyph first;
@property BOOL misplaced;
@property BOOL clearText;
@end
@implementation TestStorage
- (NSAttributedString *)attributedString { return _text; }
- (NSUInteger)layoutOptions { return 0; }
- (void)setIntAttribute:(NSInteger)attribute value:(NSInteger)value forGlyphAtIndex:(NSUInteger)index { }
- (void)insertGlyphs:(const NSGlyph *)glyphs length:(NSUInteger)length
    forStartingGlyphAtIndex:(NSUInteger)index characterIndex:(NSUInteger)character {
  if (index != 7 + _inserted || character != 1 + _inserted) _misplaced = YES;
  if (!_inserted && length) _first = glyphs[0];
  _inserted += length;
  if (_clearText) [(NSMutableAttributedString *)_text replaceCharactersInRange:NSMakeRange(0, _text.length) withString:@""];
}
@end

@interface TestGenerator : NSGlyphGenerator
@end
@implementation TestGenerator
- (void)generateGlyphsForGlyphStorage:(id<NSGlyphStorage>)storage desiredNumberOfCharacters:(NSUInteger)n
                          glyphIndex:(NSUInteger *)glyph characterIndex:(NSUInteger *)character {
  NSGlyph values[] = {71, 72, 73};
  [storage insertGlyphs:values length:3 forStartingGlyphAtIndex:*glyph characterIndex:*character];
  *glyph += n;
  *character += n;
}
@end

static int glyphs(void) {
  NSGlyphGenerator *generator = [NSGlyphGenerator sharedGlyphGenerator];
  CHECK(19, generator && generator == [NSGlyphGenerator sharedGlyphGenerator]);
  TestStorage *storage = [TestStorage new];
  storage.text = [[NSAttributedString alloc] initWithString:@"xAB\nC"];
  NSUInteger g = 7, c = 1;
  [generator generateGlyphsForGlyphStorage:storage desiredNumberOfCharacters:2 glyphIndex:&g characterIndex:&c];
  CHECK(20, g == 9 && c == 3 && storage.inserted == 2);
  CHECK(21, !storage.misplaced && storage.first != 0);
  // Only a newline and one printable character remain.
  [generator generateGlyphsForGlyphStorage:storage desiredNumberOfCharacters:20 glyphIndex:&g characterIndex:&c];
  CHECK(22, g == 11 && c == 5 && storage.inserted == 4 && !storage.misplaced);
  [generator generateGlyphsForGlyphStorage:storage desiredNumberOfCharacters:1 glyphIndex:&g characterIndex:&c];
  CHECK(23, g == 11 && c == 5 && storage.inserted == 4);
  NSMutableAttributedString *original = [[NSMutableAttributedString alloc] initWithString:@"a"];
  for (int i = 0; i < 129; i++) [original appendAttributedString:[[NSAttributedString alloc] initWithString:@"b"]];
  storage.text = original;
  storage.clearText = YES;
  storage.inserted = 0; g = 7; c = 1;
  [generator generateGlyphsForGlyphStorage:storage desiredNumberOfCharacters:129 glyphIndex:&g characterIndex:&c];
  CHECK(29, g == 136 && c == 130 && !storage.misplaced && storage.inserted == 129 && original.length == 0);
  NSTextStorage *sample = [[NSTextStorage alloc] initWithString:@"ABC"];
  NSLayoutManager *layout = [NSLayoutManager new];
  [sample addLayoutManager:layout];
  layout.glyphGenerator = [TestGenerator new];
  NSGlyph out[] = {0, 0, 121};
  CHECK(30, [layout getGlyphs:out range:NSMakeRange(1, 2)] == 2 && out[0] == 71 && out[1] == 72 && out[2] == 121);
  return 0;
}

static int glyphRanges(void) {
  NSTextStorage *text = [[NSTextStorage alloc] initWithString:@"ABC\nABC"];
  NSLayoutManager *layout = [NSLayoutManager new];
  CHECK(41, !layout.allowsNonContiguousLayout);
  layout.allowsNonContiguousLayout = YES;
  NSTextContainer *box = [[NSTextContainer alloc] initWithSize:NSMakeSize(200, 150)];
  [text addLayoutManager:layout];
  [layout addTextContainer:box];
  NSRect page = NSMakeRect(0, 0, 200, 150);
  NSRange all = NSMakeRange(0, text.length);
  CHECK(42, layout.allowsNonContiguousLayout);
  CHECK(43, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box].length);
  [layout ensureLayoutForCharacterRange:all];
  CHECK(44, NSEqualRanges([layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box], all));

  // Sample the B on each line, away from glyph edges and independent of font metrics.
  NSRect b = [layout boundingRectForGlyphRange:NSMakeRange(1, 1) inTextContainer:box];
  NSRect line = [layout lineFragmentRectForGlyphAtIndex:5 effectiveRange:NULL];
  CHECK(45, b.size.width > 1 && b.size.height > 1 && NSMidY(line) > NSMaxY(b));
  NSRect first = NSMakeRect(NSMidX(b) - 0.5, NSMidY(b) - 0.5, 1, 1);
  NSRect second = NSMakeRect(first.origin.x, NSMidY(line) - 0.5, 1, 1);
  CHECK(46, NSEqualRanges([layout glyphRangeForBoundingRect:first inTextContainer:box], NSMakeRange(1, 1)));
  CHECK(47, NSEqualRanges([layout glyphRangeForBoundingRectWithoutAdditionalLayout:second inTextContainer:box], NSMakeRange(5, 1)));
  [layout invalidateLayoutForCharacterRange:all actualCharacterRange:NULL];
  CHECK(48, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box].length);
  CHECK(49, NSEqualRanges([layout glyphRangeForBoundingRect:second inTextContainer:box], NSMakeRange(5, 1)));
  CHECK(50, layout.allowsNonContiguousLayout &&
            NSEqualRanges([layout glyphRangeForBoundingRectWithoutAdditionalLayout:second inTextContainer:box], NSMakeRange(5, 1)));
  NSTextContainer *other = [[NSTextContainer alloc] initWithSize:box.size];
  [layout addTextContainer:other];
  CHECK(51, !layout.hasNonContiguousLayout && ![layout glyphRangeForBoundingRect:page inTextContainer:other].length);
  box.layoutManager = nil;
  CHECK(52, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:other].length);
  [layout ensureLayoutForTextContainer:other];
  CHECK(53, NSEqualRanges([layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:other], all));
  [text replaceCharactersInRange:all withString:@"A😀B"];
  CHECK(54, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:other].length);
  NSRect emoji = [layout boundingRectForGlyphRange:NSMakeRange(1, 2) inTextContainer:other];
  NSRect middle = NSMakeRect(NSMidX(emoji) - 0.5, NSMidY(emoji) - 0.5, 1, 1);
  CHECK(55, emoji.size.width > 1 && NSEqualRanges([layout glyphRangeForBoundingRect:middle inTextContainer:other], NSMakeRange(1, 2)));
  return 0;
}

static NSTextView *attachView(NSLayoutManager *layout) {
  NSRect frame = NSMakeRect(0, 0, 200, 80);
  NSTextContainer *box = [[NSTextContainer alloc] initWithSize:frame.size];
  [layout addTextContainer:box];
  return [[NSTextView alloc] initWithFrame:frame textContainer:box];
}

// A custom storage reports edits itself, without using the superclass backing string.
@interface OwnStorage : NSTextStorage
@property (strong) NSMutableAttributedString *backing;
@end
@implementation OwnStorage
- (NSString *)string { return _backing.string; }
- (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)range {
  return [_backing attributesAtIndex:i effectiveRange:range];
}
- (void)replaceCharactersInRange:(NSRange)range withString:(NSString *)s {
  [_backing replaceCharactersInRange:range withString:s];
  [self edited:NSTextStorageEditedCharacters range:range changeInLength:(NSInteger)s.length - (NSInteger)range.length];
}
- (void)setAttributes:(NSDictionary *)attrs range:(NSRange)range {
  [_backing setAttributes:attrs range:range];
  [self edited:NSTextStorageEditedAttributes range:range changeInLength:0];
}
@end

static int storageEdits(void) {
  OwnStorage *text = [OwnStorage new];
  text.backing = [[NSMutableAttributedString alloc] initWithString:@"abcd"];
  NSLayoutManager *layout = [NSLayoutManager new];
  [text addLayoutManager:layout];
  NSTextView *view = attachView(layout);
  NSTextContainer *box = view.textContainer;
  NSRect page = view.bounds;
  view.selectedRange = NSMakeRange(2, 1);
  CHECK(73, view.textStorage == text && [view.string isEqual:@"abcd"] &&
            [layout glyphRangeForBoundingRect:page inTextContainer:box].length == 4);
  [text replaceCharactersInRange:NSMakeRange(1, 0) withString:@"XY"];
  CHECK(74, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box].length);
  CHECK(75, [view.string isEqual:@"aXYbcd"] && NSEqualRanges(view.selectedRange, NSMakeRange(4, 1)));
  CHECK(76, [layout glyphRangeForBoundingRect:page inTextContainer:box].length == 6);
  // An attribute spanning the selection must not collapse it.
  view.needsDisplay = NO;
  [text setAttributes:@{@"mark": @"yes"} range:NSMakeRange(0, 6)];
  CHECK(77, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box].length);
  CHECK(78, view.needsDisplay && [[view.textStorage attributesAtIndex:4 effectiveRange:NULL][@"mark"] isEqual:@"yes"] &&
            NSEqualRanges(view.selectedRange, NSMakeRange(4, 1)));
  CHECK(79, [layout glyphRangeForBoundingRect:page inTextContainer:box].length == 6);
  [text replaceCharactersInRange:NSMakeRange(1, 2) withString:@""];
  CHECK(80, ![layout glyphRangeForBoundingRectWithoutAdditionalLayout:page inTextContainer:box].length);
  CHECK(81, [view.string isEqual:@"abcd"] && NSEqualRanges(view.selectedRange, NSMakeRange(2, 1)));
  CHECK(82, [layout glyphRangeForBoundingRect:page inTextContainer:box].length == 4);
  return 0;
}

static int replacements(void) {
  NSTextStorage *old = [[NSTextStorage alloc] initWithString:@"abcdefgh"];
  NSTextStorage *text = [[NSTextStorage alloc] initWithString:@"1234"];
  NSLayoutManager *first = [NSLayoutManager new], *second = [NSLayoutManager new];
  NSLayoutManager *existing = [NSLayoutManager new];
  [old addLayoutManager:first];
  [old addLayoutManager:second];
  [text addLayoutManager:existing];
  NSTextView *a = attachView(first), *b = attachView(first), *c = attachView(second);
  NSTextView *original = attachView(existing);
  a.selectedRange = NSMakeRange(2, 5);
  b.selectedRange = NSMakeRange(7, 1);
  c.selectedRange = NSMakeRange(1, 2);
  original.selectedRange = NSMakeRange(0, 3);
  [first addTemporaryAttribute:@"mark" value:@"one" forCharacterRange:NSMakeRange(1, 1)];
  [second addTemporaryAttribute:@"mark" value:@"two" forCharacterRange:NSMakeRange(1, 1)];
  [first replaceTextStorage:old];
  CHECK(56, old.layoutManagers.count == 2 && NSEqualRanges(a.selectedRange, NSMakeRange(2, 5)));
  CHECK(57, [[first temporaryAttributesAtCharacterIndex:1 effectiveRange:NULL][@"mark"] isEqual:@"one"] &&
            [[second temporaryAttributesAtCharacterIndex:1 effectiveRange:NULL][@"mark"] isEqual:@"two"]);

  [existing ensureLayoutForTextContainer:original.textContainer];
  [second replaceTextStorage:text];
  CHECK(58, !old.layoutManagers.count && [old.string isEqual:@"abcdefgh"]);
  CHECK(59, text.layoutManagers.count == 3 && [text.layoutManagers containsObject:existing] &&
            [text.layoutManagers containsObject:first] && [text.layoutManagers containsObject:second]);
  CHECK(60, first.textStorage == text && second.textStorage == text && existing.textStorage == text);
  CHECK(61, a.textStorage == text && b.textStorage == text && c.textStorage == text && [a.string isEqual:@"1234"]);
  CHECK(62, NSEqualRanges(a.selectedRange, NSMakeRange(2, 2)) && NSEqualRanges(b.selectedRange, NSMakeRange(4, 0)));
  CHECK(63, NSEqualRanges(c.selectedRange, NSMakeRange(1, 2)) && NSEqualRanges(original.selectedRange, NSMakeRange(0, 3)));
  CHECK(64, ![first temporaryAttributesAtCharacterIndex:1 effectiveRange:NULL].count &&
            ![second temporaryAttributesAtCharacterIndex:1 effectiveRange:NULL].count);

  CHECK(71, [existing glyphRangeForBoundingRectWithoutAdditionalLayout:original.bounds inTextContainer:original.textContainer].length == 4);
  [second ensureLayoutForTextContainer:c.textContainer];
  // Initiate the replacement from the second container. Both must move in order.
  NSTextContainer *left = a.textContainer, *right = b.textContainer;
  NSLayoutManager *next = [NSLayoutManager new];
  [right replaceLayoutManager:next];
  CHECK(65, !first.textStorage && !first.textContainers.count && ![text.layoutManagers containsObject:first]);
  CHECK(66, text.layoutManagers.count == 3 && next.textStorage == text && [text.layoutManagers containsObject:next]);
  CHECK(67, next.textContainers.count == 2 && next.textContainers[0] == left && next.textContainers[1] == right);
  CHECK(68, a.layoutManager == next && b.layoutManager == next && c.layoutManager == second &&
            left.textView == a && right.textView == b);
  CHECK(69, [a.string isEqual:@"1234"] && [b.string isEqual:@"1234"] &&
            NSEqualRanges(a.selectedRange, NSMakeRange(2, 2)) && NSEqualRanges(b.selectedRange, NSMakeRange(4, 0)));
  [left replaceLayoutManager:next];
  CHECK(70, next.textContainers.count == 2 && next.textContainers[0] == left && next.textContainers[1] == right &&
            next.textStorage == text && text.layoutManagers.count == 3 && NSEqualRanges(a.selectedRange, NSMakeRange(2, 2)));
  CHECK(72, [second glyphRangeForBoundingRectWithoutAdditionalLayout:c.bounds inTextContainer:c.textContainer].length == 4);
  return 0;
}

static int rulers(void) {
  NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 300, 200)];
  NSView *client = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 300, 600)];
  scroll.documentView = client;
  NSRulerView *ruler = [[NSRulerView alloc] initWithScrollView:scroll orientation:NSVerticalRuler];
  CHECK(24, ruler.scrollView == scroll && ruler.orientation == NSVerticalRuler);
  ruler.clientView = client;
  ruler.ruleThickness = 37;
  ruler.originOffset = 11;
  CHECK(25, ruler.clientView == client && ruler.ruleThickness == 37 && ruler.originOffset == 11);
  scroll.verticalRulerView = ruler;
  scroll.hasVerticalRuler = YES;
  scroll.rulersVisible = YES;
  CHECK(26, scroll.hasVerticalRuler && scroll.rulersVisible && scroll.verticalRulerView == ruler);
  scroll.rulersVisible = NO;
  CHECK(27, !scroll.rulersVisible && scroll.hasVerticalRuler && scroll.verticalRulerView == ruler);
  CHECK(28, ruler.clientView == client && ruler.ruleThickness == 37 && ruler.originOffset == 11);
  CHECK(31, scroll.contentSize.width == 300 && !ruler.superview);
  scroll.rulersVisible = YES;
  CHECK(32, scroll.contentSize.width == 263 && ruler.frame.size.width == 37);
  NSScrollView *next = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 100, 50)];
  next.verticalRulerView = ruler;
  next.hasVerticalRuler = YES;
  next.rulersVisible = YES;
  scroll.rulersVisible = NO;
  CHECK(33, !scroll.verticalRulerView && scroll.contentSize.width == 300 && ruler.superview == next && ruler.scrollView == next);
  next.hasHorizontalRuler = YES;
  CHECK(34, next.contentSize.width == 63 && next.contentSize.height == 34);
  [next setFrameSize:NSMakeSize(20, 10)];
  CHECK(35, next.contentSize.width == 0 && next.contentSize.height == 0);
  return 0;
}

int main(void) { @autoreleasepool {
  TestDocument *doc = [[TestDocument alloc] init];
  CHECK(1, doc.marker == 42 && ![doc isDocumentEdited]);
  NSURL *url = [NSURL fileURLWithPath:@"/tmp/document.txt"];
  [doc setFileURL:url];
  [doc setFileType:@"public.plain-text"];
  [doc setDisplayName:@"Draft"];
  CHECK(2, [[doc fileURL] isEqual:url]);
  CHECK(3, [[doc fileType] isEqualToString:@"public.plain-text"]);
  CHECK(4, [[doc displayName] isEqualToString:@"Draft"]);

  [doc updateChangeCount:NSChangeDone];
  CHECK(5, [doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeUndone];
  CHECK(6, ![doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeRedone];
  CHECK(7, [doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeCleared];
  CHECK(8, ![doc isDocumentEdited]);

  NSDocumentController *owner = [NSDocumentController sharedDocumentController];
  [owner addDocument:doc];
  CHECK(9, [owner.documents containsObject:doc]);
  CHECK(10, [owner documentForURL:url] == doc);
  TestController *other = [TestController new];
  CHECK(36, other.autosavingDelay == 2.75 && owner.autosavingDelay == 0);
  owner.autosavingDelay = 0.125;
  CHECK(37, owner.autosavingDelay == 0.125 && other.autosavingDelay == 2.75);
  [doc updateChangeCount:NSChangeDone];
  owner.autosavingDelay = 0;
  CHECK(38, !owner.autosavingDelay && doc.isDocumentEdited && [owner documentForURL:url] == doc);
  [doc updateChangeCount:NSChangeCleared];
  [owner removeDocument:doc];
  CHECK(11, ![owner.documents containsObject:doc] && ![owner documentForURL:url]);
  [owner addDocument:doc];

  NSWindowController *a = [[NSWindowController alloc] initWithWindow:nil];
  NSWindowController *b = [[NSWindowController alloc] initWithWindow:nil];
  a.document = doc;
  [doc addWindowController:a];
  [doc addWindowController:a];
  [doc addWindowController:b];
  CHECK(12, a.document == doc && b.document == doc && doc.windowControllers.count == 2);
  [doc removeWindowController:a];
  CHECK(13, !a.document && b.document == doc && doc.windowControllers.count == 1);
  CHECK(14, [doc.windowControllers containsObject:b] && [owner documentForURL:url] == doc);
  [doc close];
  CHECK(15, !b.document && doc.windowControllers.count == 0);
  CHECK(16, ![owner.documents containsObject:doc] && ![owner documentForURL:url]);
  CHECK(17, doc.marker == 42);
  NSWindowController *survivor;
  __weak NSDocument *former;
  @autoreleasepool {
    TestDocument *temporary = [[TestDocument alloc] init];
    former = temporary;
    survivor = [[NSWindowController alloc] initWithWindowNibName:@"Unused" owner:temporary];
    [temporary addWindowController:survivor];
  }
  CHECK(18, !former && !survivor.document && !survivor.window);
  [NSApplication sharedApplication];
  int failure = glyphs();
  if (failure) return failure;
  failure = rulers();
  if (failure) return failure;
  TestTextView *view = [[TestTextView alloc] initWithFrame:NSMakeRect(0, 0, 100, 50)];
  view.string = @"keep";
  view.needsLayout = NO;
  view.needsDisplay = NO;
  view.forwarded = 0;
  [view setNeedsDisplayInRect:view.bounds];
  CHECK(39, view.forwarded == 1 && view.needsDisplay && !view.needsLayout);
  view.needsDisplay = NO;
  view.needsLayout = YES;
  [view setNeedsDisplayInRect:view.bounds avoidAdditionalLayout:NO];
  CHECK(40, view.needsDisplay && view.needsLayout && [view.string isEqualToString:@"keep"]);
  failure = glyphRanges();
  if (failure) return failure;
  failure = replacements();
  if (failure) return failure;
  failure = storageEdits();
  if (failure) return failure;
  puts("82 checks, 0 failures");
  return 0;
} }
