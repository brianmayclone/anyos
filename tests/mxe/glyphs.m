// Text that a program lays out and draws itself, and colours that repeat a picture.
#import <AppKit/AppKit.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

enum { WIDE = 200, HIGH = 80 };
static NSBitmapImageRep *drawn(void (^work)(void)) {
  NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:WIDE pixelsHigh:HIGH bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
  NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:r];
  [NSGraphicsContext saveGraphicsState];
  CGContextTranslateCTM(g.CGContext, 0, HIGH); CGContextScaleCTM(g.CGContext, 1, -1);
  NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:g.CGContext flipped:YES];
  work();
  [NSGraphicsContext restoreGraphicsState];
  return r;
}
static const uint8_t *at(NSBitmapImageRep *r, int x, int y) { return r.bitmapData + y * r.bytesPerRow + x * 4; }
// How many pixels of an area have something of this channel.
static int count(NSBitmapImageRep *r, NSRect a, int channel) {
  int n = 0;
  for (int y = (int)a.origin.y; y < NSMaxY(a); y++) for (int x = (int)a.origin.x; x < NSMaxX(a); x++) n += at(r, x, y)[channel] > 60;
  return n;
}

@interface NSTextView (DrawingProbe)
- (BOOL)_draws;
@end
@interface MarkedView : NSTextView
@end
@implementation MarkedView
- (void)drawRect:(NSRect)rect {
  [super drawRect:rect];
  [NSColor.greenColor setFill];
  NSRectFill(NSMakeRect(2, 2, 5, 5));
}
@end

static void textView(void) {
  NSRect frame = NSMakeRect(0, 0, WIDE, HIGH);
  NSTextView *plain = [[NSTextView alloc] initWithFrame:frame];
  MarkedView *v = [[MarkedView alloc] initWithFrame:frame];
  CHECK(![plain _draws] && [v _draws]);
  v.textContainerInset = NSMakeSize(24, 18);
  v.drawsBackground = YES;
  v.backgroundColor = NSColor.blueColor;
  v.string = @"ABC";
  [v.textStorage setAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:16],
                                 NSForegroundColorAttributeName: NSColor.redColor} range:NSMakeRange(0, 3)];
  NSBitmapImageRep *b = drawn(^{ [v drawRect:frame]; });
  CHECK(at(b, 190, 70)[2] > 250 && at(b, 190, 70)[3] == 255);
  CHECK(at(b, 4, 4)[1] > 250 && at(b, 4, 4)[2] < 5);
  CHECK(count(b, NSMakeRect(24, 18, 60, 24), 0) > 20);
  CHECK(!count(b, NSMakeRect(0, 0, 24, HIGH), 0) && !count(b, NSMakeRect(0, 0, WIDE, 18), 0));
  v.drawsBackground = NO;
  b = drawn(^{ [v drawRect:frame]; });
  CHECK(!at(b, 190, 70)[3] && count(b, NSMakeRect(24, 18, 60, 24), 0) > 20);
}

static void lines(void) {
  NSTextStorage *s = [[NSTextStorage alloc] initWithString:@"First line\nSecond\n" attributes:@{NSFontAttributeName: [NSFont fontWithName:@"Helvetica" size:14], NSForegroundColorAttributeName: NSColor.redColor}];
  NSLayoutManager *m = [NSLayoutManager new];
  NSTextContainer *c = [[NSTextContainer alloc] initWithSize:NSMakeSize(WIDE, 1e7)];
  c.lineFragmentPadding = 0;
  [s addLayoutManager:m]; [m addTextContainer:c];
  CHECK(m.numberOfGlyphs == 18);
  CHECK(NSEqualRanges([m glyphRangeForTextContainer:c], NSMakeRange(0, 18)));
  NSRange r;
  NSRect one = [m lineFragmentRectForGlyphAtIndex:3 effectiveRange:&r];
  CHECK(NSEqualRanges(r, NSMakeRange(0, 11)) && one.origin.y == 0 && one.size.width == WIDE && one.size.height > 10);
  NSRect two = [m lineFragmentUsedRectForGlyphAtIndex:12 effectiveRange:&r];
  CHECK(NSEqualRanges(r, NSMakeRange(11, 7)) && two.origin.y >= NSMaxY(one) - 0.01 && two.size.width > 20 && two.size.width < WIDE);
  NSRect empty = m.extraLineFragmentRect;
  CHECK(empty.size.height > 10 && empty.origin.y >= NSMaxY(two) - 0.01 && m.extraLineFragmentTextContainer == c);

  // From a character to its place and back.
  NSPoint p = [m locationForGlyphAtIndex:6];
  NSTypesetter *t = m.typesetter;
  CHECK(t && t == [NSTypesetter sharedSystemTypesetter]);
  CGFloat descent = [t baselineOffsetInLayoutManager:m glyphIndex:6];
  CHECK(descent > 0 && fabs(descent + p.y - [m lineFragmentUsedRectForGlyphAtIndex:6 effectiveRange:NULL].size.height) < 0.01);
  CHECK([t baselineOffsetInLayoutManager:m glyphIndex:0] == descent);
  CHECK(fabs([t baselineOffsetInLayoutManager:m glyphIndex:12] + [m locationForGlyphAtIndex:12].y - two.size.height) < 0.01);
  CHECK([t baselineOffsetInLayoutManager:m glyphIndex:m.numberOfGlyphs] == 0);
  CHECK([t baselineOffsetInLayoutManager:[NSLayoutManager new] glyphIndex:0] == 0);
  CGFloat part = -1;
  CHECK(p.x > 10 && p.y > 5 && p.y < one.size.height);
  CHECK([m glyphIndexForPoint:NSMakePoint(p.x + 1, 5) inTextContainer:c fractionOfDistanceThroughGlyph:&part] == 6 && part > 0 && part < 0.6);
  CHECK([m glyphIndexForPoint:NSMakePoint(1, two.origin.y + 4) inTextContainer:c] == 11);
  NSRect word = [m boundingRectForGlyphRange:NSMakeRange(6, 4) inTextContainer:c];
  CHECK(fabs(word.origin.x - p.x) < 0.01 && word.size.width > 10 && word.size.height == one.size.height);
  NSUInteger n = 0;
  NSRect *all = [m rectArrayForCharacterRange:NSMakeRange(6, 8) withinSelectedCharacterRange:NSMakeRange(NSNotFound, 0) inTextContainer:c rectCount:&n];
  CHECK(n == 2 && all[0].origin.x > 10 && all[1].origin.x == 0);
  CHECK([m glyphAtIndex:0] != 0 && [m glyphAtIndex:10] == 0xffffff && [m glyphAtIndex:2] != [m glyphAtIndex:3]);

  // The first word only, then with the colour of a selection.
  NSBitmapImageRep *b = drawn(^{ [m drawGlyphsForGlyphRange:NSMakeRange(0, 5) atPoint:NSMakePoint(0, 0)]; });
  CHECK(count(b, NSMakeRect(0, 0, p.x - 2, one.size.height), 0) > 20);
  CHECK(!count(b, NSMakeRect(p.x + 1, 0, WIDE - p.x - 1, HIGH), 0));
  [m addTemporaryAttribute:NSBackgroundColorAttributeName value:NSColor.blueColor forCharacterRange:NSMakeRange(6, 4)];
  b = drawn(^{ [m drawBackgroundForGlyphRange:NSMakeRange(0, 18) atPoint:NSMakePoint(0, 10)]; });
  CHECK(at(b, (int)p.x + 4, 14)[2] > 250 && at(b, (int)p.x + 4, 4)[3] == 0 && at(b, 2, 14)[3] == 0);
  CHECK([[m temporaryAttributesAtCharacterIndex:7 effectiveRange:&r] count] == 1 && NSEqualRanges(r, NSMakeRange(6, 4)));
  [m removeTemporaryAttribute:NSBackgroundColorAttributeName forCharacterRange:NSMakeRange(0, 18)];
  b = drawn(^{ [m drawBackgroundForGlyphRange:NSMakeRange(0, 18) atPoint:NSMakePoint(0, 0)]; });
  CHECK(!count(b, NSMakeRect(0, 0, WIDE, HIGH), 3));

  // Changes of the text and of the width show at once.
  [s replaceCharactersInRange:NSMakeRange(0, 18) withString:@"several words that need more than one line"];
  c.size = NSMakeSize(80, 1e7);
  CHECK(m.numberOfGlyphs == 42 && m.extraLineFragmentRect.size.height == 0);
  CHECK([m lineFragmentRectForGlyphAtIndex:41 effectiveRange:&r].origin.y > 20 && r.location > 20);
  [s replaceCharactersInRange:NSMakeRange(0, 42) withString:@""];
  CHECK(m.numberOfGlyphs == 0 && m.extraLineFragmentRect.size.height > 5 && [m glyphIndexForPoint:NSMakePoint(5, 5) inTextContainer:c] == 0);
}

@interface NSAffineTransform (Late) - (void)concat; - (void)set; @end
// A new transformation takes the place of the ones before, an added one does not.
static void transformations(void) {
  NSBitmapImageRep *b = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:20 pixelsHigh:20 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
  NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:b]; [NSGraphicsContext saveGraphicsState]; NSGraphicsContext.currentContext = g;
  NSAffineTransform *t = [NSAffineTransform transform]; [t translateXBy:3 yBy:20]; [t scaleXBy:1 yBy:-1];
  [t concat]; [t concat]; CGAffineTransform m = CGContextGetCTM(g.CGContext); CHECK(m.d == 1 && m.tx == 6 && m.ty == 0);
  [t set]; m = CGContextGetCTM(g.CGContext); CHECK(m.d == -1 && m.tx == 3 && m.ty == 20);
  [NSGraphicsContext restoreGraphicsState]; m = CGContextGetCTM(g.CGContext); CHECK(m.d == -1 && m.ty == 20); // stays with the other context
}
static void pattern(void) {
  NSImage *i = [NSImage imageWithSize:NSMakeSize(10, 10) flipped:NO drawingHandler:^(NSRect r) {
    [NSColor.redColor setFill]; NSRectFill(NSMakeRect(0, 0, 5, 10));
    [NSColor.blueColor setFill]; NSRectFill(NSMakeRect(5, 0, 5, 10));
    return YES;
  }];
  NSColor *k = [NSColor colorWithPatternImage:i];
  CHECK(k.patternImage == i && [k.colorSpaceName isEqual:NSPatternColorSpace] && [k isEqual:k] && ![k isEqual:NSColor.redColor]);
  CHECK(!NSColor.redColor.patternImage && ![k colorUsingColorSpaceName:NSCalibratedRGBColorSpace]);
  NSBitmapImageRep *b = drawn(^{ [k set]; NSRectFill(NSMakeRect(0, 0, 40, 20)); });
  BOOL same = YES;
  for (int x = 1; x < 40; x += 2) { if (x % 5 == 0 || x % 5 == 4) continue; const uint8_t *c = at(b, x, 8); same &= x % 10 < 5 ? c[0] > 250 && c[2] < 5 : c[2] > 250 && c[0] < 5; }
  CHECK(same && at(b, 50, 8)[3] == 0);
}

@interface NSTextView (Client)
- (NSDictionary *)markedTextAttributes; - (NSRange)markedRange; - (NSUInteger)characterIndexForInsertionAtPoint:(NSPoint)p; - (BOOL)writeSelectionToPasteboard:(NSPasteboard *)p types:(NSArray *)t; - (BOOL)readSelectionFromPasteboard:(NSPasteboard *)p;
@end
@interface NSAttributedString (Words) - (NSUInteger)nextWordFromIndex:(NSUInteger)i forward:(BOOL)on; @end
static void client(void) {
  NSTextView *v = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 300, 100)]; v.string = @"one two";
  CHECK([v.markedTextAttributes count] && v.markedRange.location == NSNotFound);
  CHECK([v characterIndexForInsertionAtPoint:NSMakePoint(0, 5)] == 0 && [v characterIndexForInsertionAtPoint:NSMakePoint(290, 5)] == 7);
  NSPasteboard *p = [NSPasteboard pasteboardWithUniqueName]; CHECK(![v writeSelectionToPasteboard:p types:@[NSPasteboardTypeString]]); v.selectedRange = NSMakeRange(4, 3); CHECK([v writeSelectionToPasteboard:p types:@[NSPasteboardTypeString]] && [[p stringForType:NSPasteboardTypeString] isEqual:@"two"]);
  v.selectedRange = NSMakeRange(0, 3); CHECK([v readSelectionFromPasteboard:p] && [v.string isEqual:@"two two"]);
  NSAttributedString *w = [[NSAttributedString alloc] initWithString:@"one, two three"]; CHECK([w nextWordFromIndex:1 forward:YES] == 5 && [w nextWordFromIndex:12 forward:NO] == 9 && [w nextWordFromIndex:9 forward:NO] == 5 && [w nextWordFromIndex:14 forward:YES] == 14);
  NSColorList *l = [[NSColorList alloc] initWithName:@"x"]; [l setColor:NSColor.redColor forKey:@"a"]; [l insertColor:NSColor.blueColor key:@"b" atIndex:0]; [l setColor:NSColor.greenColor forKey:@"a"]; CHECK([l.allKeys isEqual:(@[@"b", @"a"])] && [[l colorWithKey:@"a"] isEqual:NSColor.greenColor]);
}
int main(void) {
    client();
  @autoreleasepool { lines(); textView(); transformations(); pattern(); printf("glyphs: %d checks, %d failures\n", checks, failures); }
  return failures != 0;
}
