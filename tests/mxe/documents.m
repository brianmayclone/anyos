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
  puts("40 checks, 0 failures");
  return 0;
} }
