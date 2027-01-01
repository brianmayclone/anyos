// Like NSLayoutManager, keep one glyph slot per UTF-16 unit. Drawing and
// shaping complete lines still belong to CoreText.
#import "textsystem.h"

static void convert(NSAttributedString *text, NSRange r, NSGlyph *out) {
  enum { CONTROL_GLYPH = 0xffffff };
  NSString *s = [text string];
  for (NSUInteger i = r.location; i < NSMaxRange(r); i++) {
    unichar c[2] = {[s characterAtIndex:i], 0};
    CGGlyph g[2] = {0, 0};
    NSFont *f = [text attribute:NSFontAttributeName atIndex:i effectiveRange:NULL];
    const BOOL pair = (c[0] & 0xfc00) == 0xd800 && i + 1 < [s length];
    if (pair) c[1] = [s characterAtIndex:i + 1];
    if (c[0] >= 32) CTFontGetGlyphsForCharacters((CTFontRef)(f ? f : [NSFont fontWithName:@"Helvetica" size:12]), c, g, pair ? 2 : 1);
    *out++ = c[0] < 32 ? CONTROL_GLYPH : g[0];
  }
}

@implementation NSGlyphGenerator
+ (NSGlyphGenerator *)sharedGlyphGenerator {
  static NSGlyphGenerator *shared;
  if (!shared) shared = [[NSGlyphGenerator alloc] init];
  return shared;
}
- (void)generateGlyphsForGlyphStorage:(id<NSGlyphStorage>)storage desiredNumberOfCharacters:(NSUInteger)count
                          glyphIndex:(NSUInteger *)glyph characterIndex:(NSUInteger *)character {
  if (!glyph || !character || !count) return;
  // A storage callback can edit or replace the original between blocks.
  NSAttributedString *text = [[[storage attributedString] copy] autorelease];
  NSUInteger length = text.length;
  if (*character >= length) return;
  count = MIN(count, length - *character);
  count = MIN(count, ((NSUInteger)-1) - *glyph);
  while (count) {
    NSGlyph buffer[128];
    NSUInteger n = MIN(count, 128);
    convert(text, NSMakeRange(*character, n), buffer);
    [storage insertGlyphs:buffer length:n forStartingGlyphAtIndex:*glyph characterIndex:*character];
    *character += n;
    *glyph += n;
    count -= n;
  }
}
@end

// A custom generator sees the full text but may replace only the requested
// glyphs. It can keep the storage, never the caller's output pointer.
__attribute__((visibility("hidden")))
@interface MXEGlyphRun : NSObject <NSGlyphStorage> {
@public
  NSRange range;
  NSMutableData *bytes;
  NSAttributedString *text;
}
@end
@implementation MXEGlyphRun
- (void)dealloc { [text release]; [bytes release]; [super dealloc]; }
- (NSAttributedString *)attributedString { return text; }
- (NSUInteger)layoutOptions { return 0; }
- (void)setIntAttribute:(NSInteger)attribute value:(NSInteger)value forGlyphAtIndex:(NSUInteger)index { }
- (void)insertGlyphs:(const NSGlyph *)values length:(NSUInteger)n forStartingGlyphAtIndex:(NSUInteger)i characterIndex:(NSUInteger)c {
  if (!values || i < range.location || i - range.location >= range.length) return;
  NSUInteger offset = i - range.location;
  memcpy((NSGlyph *)bytes.mutableBytes + offset, values, MIN(n, range.length - offset) * sizeof(NSGlyph));
}
@end

@implementation NSLayoutManager (MXEGenerator)
static char generatorKey;
- (NSGlyphGenerator *)glyphGenerator {
  return objc_getAssociatedObject(self, &generatorKey) ?: [NSGlyphGenerator sharedGlyphGenerator];
}
- (void)setGlyphGenerator:(NSGlyphGenerator *)generator {
  objc_setAssociatedObject(self, &generatorKey, generator, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}
- (NSUInteger)getGlyphs:(NSGlyph *)out range:(NSRange)r {
  NSUInteger length = _storage.length;
  if (!out || !r.length || r.location >= length) return 0;
  r.length = MIN(r.length, length - r.location);
  NSGlyphGenerator *generator = self.glyphGenerator;
  if (generator == [NSGlyphGenerator sharedGlyphGenerator]) {
    convert(_storage, r, out);
  } else {
    if (r.length > ((NSUInteger)-1) / sizeof(NSGlyph)) return 0;
    MXEGlyphRun *run = [[[MXEGlyphRun alloc] init] autorelease];
    run->range = r;
    run->text = [_storage copy];
    run->bytes = [[NSMutableData alloc] initWithLength:r.length * sizeof(NSGlyph)];
    if (!run->bytes.mutableBytes) return 0;
    NSUInteger g = r.location, c = r.location;
    [generator generateGlyphsForGlyphStorage:run desiredNumberOfCharacters:r.length glyphIndex:&g characterIndex:&c];
    memcpy(out, run->bytes.bytes, run->bytes.length);
  }
  return r.length;
}
@end
