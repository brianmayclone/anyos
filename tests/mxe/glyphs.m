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

int main(void) {
  @autoreleasepool { lines(); pattern(); printf("glyphs: %d checks, %d failures\n", checks, failures); }
  return failures != 0;
}
