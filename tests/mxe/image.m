// Images. Without arguments: checks that need no desktop. With "window": a
// window with pictures, to look at.
#import <AppKit/AppKit.h>
#include <stdio.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

// A 4x2 PNG: red, green, blue, white; below half transparent red three times, and nothing.
static const uint8_t png[] = {137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 6, 0, 0, 0, 127, 168, 125, 99, 0, 0, 0, 25, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 12, 25, 254, 131, 1, 136, 213, 0, 195, 12, 64, 0, 0, 32, 157, 14, 116, 24, 59, 238, 50, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130};

// A catalog made by the test in catalog.rs: "Direct" (2x1, a template), "Linked"
// (2x2 out of a larger picture), "Rows" (2x1 pixels for twice the scale).
static const char catalog[] =
  "Qk9NU3RvcmUAAAAAAAAAAAAABOAAAAAAAAAFhAAAAAB0bWZrAAAAAAUAAAAHAAAAAQAAAAIAAAARAAAADAAAAERpcmVjdAAAAAADAAEAVQACALUAEQAFAExpbmtlZAAAAAADAAEAVQACALUAEQAGAF"
  "Jvd3MAAAAAAwABAFUAAgC1ABEABwAAAQADAAAAAAAAAAAAAAADAAAAAgAAAAUAAAAEAAAABwAAAAZ0cmVlAAAAAQAAAAgAAAAAAAAAAAAAVQC1AAUAAQBJU1RDEQAAAAgAAAACAAAAAQAAAGQAAAAg"
  "OEFHAAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
  "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQAAAAAAAAAUAAAATUxFQwAAAAAAAAAABAAAAAn/A4AAAAkAtQAAAAEASVNUQxEAAAAAAAAABAAAAAMAAABkAAAAQkdSQQAAAAAAAAAA"
  "7AMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
  "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAATAAAAE1MRUMAAAAABAAAADwAAABidngtMAAAAAAAAP8BAAD/AgAA/wMAAP8EAAD/BQAA/wYAAP8HAAD/CAAA/wkAAP8KAAD/CwAA/2J2eCQA"
  "AFUAtQAGAAEASVNUQxEAAAAAAAAAAgAAAAIAAABkAAAAQkdSQQAAAAAAAAAA6wMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
  "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQgAAAAEAAAAAAAAAAAAAAOkDAAAEAAAABwAAAPIDAAAuAAAAS0xOSQAAAAABAAAA"
  "AAAAAAIAAAACAAAADAAUAAAAAQAJAAIAtQAMAAEAAAAAAAAAVQC1AAcAAgBJU1RDEQAAAAAAAAACAAAAAQAAAGQAAABCR1JBAAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
  "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQAAAAAAAAA4"
  "AAAATUxFQwAAAAAEAAAAKAAAAEtDQkMAAAAAAAAAAAEAAAAUAAAAYnZ4LQgAAAABAAAAAgAAAGJ2eCQAAQAEAAAAAAAAAAAAAAALAAAACgAAAA0AAAAMAAAADwAAAA4AAAARAAAAEHRyZWUAAAABAA"
  "AAEgAAAAAAAAAAAAAAFAAAACAAAAAAAAAAIAAAACAAAABAAAAABgAAAEYAAAASAAAAWAAAAAYAAABeAAAAEgAAAHAAAAAEAAAAdAAAABIAAACGAAAAJAAAAKoAAAAUAAAAvgAAAAoAAADIAAAAzAAA"
  "AZQAAAAKAAABngAAAQQAAAKiAAAACgAAAqwAAAD6AAADpgAAAAoAAAOwAAAA8AAABKAAAAAsAAAEzAAAABQAAAADAAAAAQlLRVlGT1JNQVQAAAAJCUZBQ0VUS0VZUwAAABMKUkVORElUSU9OUw==";

static uint32_t at(NSBitmapImageRep *r, NSInteger x, NSInteger y) { const uint8_t *p = r.bitmapData + y * r.bytesPerRow + x * 4; return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
static NSBitmapImageRep *memory(NSInteger w, NSInteger h) { return [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0]; }
static NSBitmapImageRep *drawn(NSInteger w, NSInteger h, BOOL flipped, void (^b)(void)) {
  NSBitmapImageRep *r = memory(w, h); NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:r]; [NSGraphicsContext saveGraphicsState];
  if (flipped) { CGContextTranslateCTM(g.CGContext, 0, h); CGContextScaleCTM(g.CGContext, 1, -1); g = [NSGraphicsContext graphicsContextWithCGContext:g.CGContext flipped:YES]; }
  NSGraphicsContext.currentContext = g; b(); [NSGraphicsContext restoreGraphicsState]; return r;
}
static NSImage *halves(BOOL flipped) { return [NSImage imageWithSize:NSMakeSize(10, 10) flipped:flipped drawingHandler:^(NSRect r) { [NSColor.redColor setFill]; NSRectFill(NSMakeRect(0, 0, 10, 5)); return YES; }]; }

@interface Used : NSObject <NSTableViewDataSource, NSTableViewDelegate> { @public BOOL less; int turns; }
@end
@implementation Used
- (void)say:(NSString *)s { printf("%s\n", s.UTF8String); fflush(stdout); }
- (void)add:(id)s { [self say:@"add"]; } - (void)hold:(NSButton *)s { [self say:[NSString stringWithFormat:@"hold %ld", (long)s.state]]; } - (void)part:(NSSegmentedControl *)s { [self say:[NSString stringWithFormat:@"part %ld", (long)s.selectedSegment]]; }
- (void)swap:(NSButton *)s { BOOL y = s.image != nil; s.image = y ? nil : [NSImage imageNamed:NSImageNameStatusAvailable]; [self say:y ? @"without" : @"with"]; }
- (void)fewer:(NSButton *)s { less = !less; turns++; NSTableView *t = [s.superview viewWithTag:7]; [t reloadData]; [self say:@"reloaded"]; if (turns == 2) { [t layoutSubtreeIfNeeded]; [t scrollRowToVisible:8999]; } }
- (NSInteger)numberOfRowsInTableView:(NSTableView *)t { return turns < 2 ? 4 : 9000; } // the second time more than the usual limit of a text
- (id)tableView:(NSTableView *)t objectValueForTableColumn:(NSTableColumn *)c row:(NSInteger)r { if (r > 3) return [c.identifier isEqual:@"n"] ? [NSString stringWithFormat:@"%ld äöüäöüäöüäöüäöüäöüäöüäöüäöüäöü", (long)r] : nil; if ([c.identifier isEqual:@"n"]) return [NSString stringWithFormat:@"Row %ld", (long)r]; return less && r % 2 ? nil : [NSImage imageNamed:@[NSImageNameStatusAvailable, NSImageNameStatusPartiallyAvailable, NSImageNameStatusUnavailable, NSImageNameAddTemplate][(NSUInteger)r]]; }
@end
static NSButton *button(NSView *in, NSRect r, NSString *t, NSImage *i, id o, SEL a) { NSButton *b = [NSButton buttonWithTitle:t image:i target:o action:a]; b.frame = r; if (!t.length) b.imagePosition = NSImageOnly; [in addSubview:b]; return b; }

// A page of 10 by 20 points: red below, a green picture with half its opacity above, a blue line on the left.
static void pdf(void) {
  NSString *code = @"1 0 0 rg 0 0 10 10 re f /A gs q 10 0 0 10 0 10 cm /P Do Q 0 0 1 RG 2 w 0 0 m 0 20 l S";
  NSString *file = [NSString stringWithFormat:@"%%PDF-1.4\n1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj 2 0 obj <</Kids[3 0 R]/Count 1>> endobj 3 0 obj <</Type/Page/MediaBox[0 0 10 20]/Contents 4 0 R/Resources<</ExtGState<</A<</ca 0.5>>>>/XObject<</P 5 0 R>>>>>> endobj\n4 0 obj <</Length %lu>> stream\n%@\nendstream endobj\n5 0 obj <</Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceRGB/Filter/ASCIIHexDecode/Length 7>> stream\n00ff00>\nendstream endobj\ntrailer <</Root 1 0 R>>", (unsigned long)code.length, code];
  NSData *d = [file dataUsingEncoding:NSASCIIStringEncoding]; NSImage *i = [[NSImage alloc] initWithData:d]; CHECK(i && NSEqualSizes(i.size, NSMakeSize(10, 20))); CHECK([i.representations.firstObject isKindOfClass:[NSPDFImageRep class]] && [(NSPDFImageRep *)i.representations.firstObject pageCount] == 1);
  NSBitmapImageRep *r = drawn(20, 40, NO, ^{ [i drawInRect:NSMakeRect(0, 0, 20, 40)]; }); CHECK(at(r, 12, 30) == 0xff0000ff); CHECK(at(r, 0, 30) == 0x0000ffff); uint32_t g = at(r, 12, 5); CHECK((g & 0xff) == 0x80 && g >> 24 == 0 && (g >> 16 & 0xff) > 0x7e); CHECK(![[NSImage alloc] initWithData:[d subdataWithRange:NSMakeRange(0, 20)]]);
}
int main(int argc, char **argv) { @autoreleasepool {
  NSData *data = [NSData dataWithBytes:png length:sizeof png]; NSImage *i = [[NSImage alloc] initWithData:data]; NSRect all = NSMakeRect(0, 0, 4, 2);
  if (argc < 2) pdf();
  if (argc > 1) {
    [NSApplication sharedApplication]; NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, 420, 330) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO]; w.title = @"Images"; w.releasedWhenClosed = NO;
    NSArray *list = @[i, halves(NO), [NSImage imageNamed:NSImageNameAddTemplate], [NSImage imageNamed:NSImageNameMenuOnStateTemplate], [NSImage imageNamed:NSImageNameStatusAvailable], [NSImage imageNamed:NSImageNameStatusUnavailable]];
    for (NSUInteger k = 0; k < list.count; k++) { NSImageView *v = [[NSImageView alloc] initWithFrame:NSMakeRect(20 + 64 * k, 270, 48, 48)]; v.imageScaling = NSImageScaleProportionallyUpOrDown; v.image = list[k]; if (k == 3) v.contentTintColor = NSColor.systemOrangeColor; if (k == 5) v.enabled = NO; [w.contentView addSubview:v]; }
    Used *u = [Used new]; NSView *in = w.contentView; NSImage *plus = list[2], *check = list[3], *green = list[4], *red = list[5]; button(in, NSMakeRect(20, 220, 40, 28), @"", plus, u, @selector(add:)); button(in, NSMakeRect(70, 220, 100, 28), @"Add", plus, u, @selector(add:));
    NSButton *b = button(in, NSMakeRect(180, 220, 40, 28), @"", plus, u, @selector(hold:)); [b setButtonType:NSButtonTypePushOnPushOff]; b = button(in, NSMakeRect(230, 220, 28, 28), @"", red, u, @selector(hold:)); b.bordered = NO; b.alternateImage = green; [b setButtonType:NSButtonTypeToggle]; b = button(in, NSMakeRect(268, 220, 28, 28), @"", check, u, @selector(add:)); b.bordered = NO; b.enabled = NO; button(in, NSMakeRect(306, 220, 94, 28), @"Swap", nil, u, @selector(swap:));
    NSSegmentedControl *s = [[NSSegmentedControl alloc] initWithFrame:NSMakeRect(20, 180, 240, 28)]; s.segmentCount = 3; [s setImage:plus forSegment:0]; [s setLabel:@"Text" forSegment:1]; [s setImage:green forSegment:2]; [s setLabel:@"Both" forSegment:2]; s.selectedSegment = 0; s.target = u; s.action = @selector(part:); [in addSubview:s]; [in addSubview:({ NSButton *f = [NSButton buttonWithTitle:@"Fewer" target:u action:@selector(fewer:)]; f.frame = NSMakeRect(306, 180, 94, 28); f; })];
    NSTableView *t = [[NSTableView alloc] initWithFrame:NSMakeRect(20, 20, 380, 150)]; t.tag = 7; t.rowHeight = 22; NSTableColumn *c = [[NSTableColumn alloc] initWithIdentifier:@"i"]; c.title = @"Sign"; c.width = 60; [t addTableColumn:c]; c = [[NSTableColumn alloc] initWithIdentifier:@"n"]; c.title = @"Name"; c.width = 200; [t addTableColumn:c]; t.dataSource = u; t.delegate = u; NSScrollView *box = [[NSScrollView alloc] initWithFrame:NSMakeRect(20, 20, 380, 150)]; box.documentView = t; [in addSubview:box];
    [w makeKeyAndOrderFront:nil]; printf("images ready\n"); fflush(stdout); [NSApp run]; return 0;
  }

  // Files and their pixels
  CHECK(i.valid && NSEqualSizes(i.size, NSMakeSize(4, 2)) && i.representations.count == 1); NSBitmapImageRep *r = (id)i.representations[0]; CHECK(r.pixelsWide == 4 && r.pixelsHigh == 2 && r.hasAlpha);
  CHECK([r colorAtX:0 y:0].redComponent == 1 && [r colorAtX:0 y:0].greenComponent == 0); CHECK([r colorAtX:2 y:0].blueComponent == 1); CHECK(fabs([r colorAtX:0 y:1].alphaComponent - .5) < .01 && [r colorAtX:0 y:1].redComponent > .98); CHECK([r colorAtX:3 y:1].alphaComponent == 0); CHECK(![r colorAtX:4 y:0]);
  CHECK(![[NSImage alloc] initWithData:[NSData dataWithBytes:"nothing at all" length:14]]); CHECK(![[NSImage alloc] initWithData:[data subdataWithRange:NSMakeRange(0, 40)]]); CHECK(![[NSImage alloc] initWithContentsOfFile:@"/nowhere.png"]);

  // Legacy representation caching preferences belong to the image.
  CHECK(!i.isCachedSeparately);
  [i setCachedSeparately:YES];
  NSImage *separate = [i copy];
  CHECK(i.isCachedSeparately && separate.isCachedSeparately);
  i.cachedSeparately = NO;
  [separate recache];
  CHECK(!i.isCachedSeparately && separate.isCachedSeparately && separate.representations.count == 1);
  NSBitmapImageRep *cached = drawn(4, 2, NO, ^{ [separate drawInRect:all]; });
  CHECK(at(cached, 0, 0) == 0xff0000ff && at(cached, 3, 0) == 0xffffffff && at(cached, 3, 1) == 0);

  // Drawing: upright in both kinds of context
  NSBitmapImageRep *d = drawn(4, 2, NO, ^{ [i drawInRect:all]; }); CHECK(at(d, 0, 0) == 0xff0000ff && at(d, 1, 0) == 0x00ff00ff && at(d, 3, 0) == 0xffffffff && at(d, 3, 1) == 0); CHECK((at(d, 0, 1) & 255) == 128);
  d = drawn(4, 2, YES, ^{ [i drawInRect:all]; }); CHECK(at(d, 0, 0) == 0xff0000ff && at(d, 3, 1) == 0);
  d = drawn(4, 2, YES, ^{ [i drawInRect:all fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1]; }); CHECK(at(d, 0, 1) == 0xff0000ff && at(d, 3, 0) == 0);
  d = drawn(6, 4, NO, ^{ [i drawAtPoint:NSMakePoint(1, 1) fromRect:NSMakeRect(1, 1, 2, 1) operation:NSCompositingOperationSourceOver fraction:1]; }); CHECK(at(d, 1, 2) == 0x00ff00ff && at(d, 2, 2) == 0x0000ffff && at(d, 0, 2) == 0 && at(d, 3, 2) == 0 && at(d, 1, 1) == 0);
  d = drawn(4, 2, NO, ^{ [i drawInRect:all fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:.5]; }); CHECK(labs((long)(at(d, 0, 0) & 255) - 128) <= 1);

  // Blocks, own drawing, the copy
  d = drawn(10, 10, NO, ^{ [halves(NO) drawInRect:NSMakeRect(0, 0, 10, 10)]; }); CHECK(at(d, 5, 8) == 0xff0000ff && at(d, 5, 1) == 0);
  d = drawn(10, 10, NO, ^{ [halves(YES) drawInRect:NSMakeRect(0, 0, 10, 10)]; }); CHECK(at(d, 5, 1) == 0xff0000ff && at(d, 5, 8) == 0);
  d = drawn(10, 10, YES, ^{ [halves(NO) drawInRect:NSMakeRect(0, 0, 10, 10)]; }); CHECK(at(d, 5, 8) == 0xff0000ff && at(d, 5, 1) == 0);
  NSImage *own = [[NSImage alloc] initWithSize:NSMakeSize(8, 8)]; CHECK(!own.valid); [own lockFocus]; [NSColor.blueColor setFill]; NSRectFill(NSMakeRect(0, 0, 4, 4)); [own unlockFocus]; CHECK(own.valid && !NSGraphicsContext.currentContext); d = drawn(8, 8, NO, ^{ [own drawInRect:NSMakeRect(0, 0, 8, 8)]; }); CHECK(at(d, 1, 6) == 0x0000ffff && at(d, 6, 6) == 0 && at(d, 1, 1) == 0);
  NSImage *copy = [own copy]; copy.size = NSMakeSize(16, 16); CHECK(own.size.width == 8 && copy.valid); BOOL thrown = NO; @try { [[[NSImage alloc] initWithSize:NSZeroSize] lockFocus]; } @catch (NSException *x) { thrown = YES; } CHECK(thrown);

  // The picture with the fitting number of pixels
  NSImage *many = [[NSImage alloc] initWithSize:NSMakeSize(16, 16)]; for (NSNumber *n in @[@16, @64, @32]) { NSBitmapImageRep *b = memory(n.integerValue, n.integerValue); b.size = NSMakeSize(16, 16); [many addRepresentation:b]; }
  CHECK([many bestRepresentationForRect:NSMakeRect(0, 0, 16, 16) context:nil hints:nil].pixelsWide == 16); CHECK([many bestRepresentationForRect:NSMakeRect(0, 0, 20, 20) context:nil hints:nil].pixelsWide == 32); CHECK([many bestRepresentationForRect:NSMakeRect(0, 0, 500, 500) context:nil hints:nil].pixelsWide == 64);
  NSImage *grown = [[NSImage alloc] initWithSize:NSZeroSize]; [grown addRepresentation:memory(16, 16)]; [grown addRepresentation:memory(32, 32)]; CHECK(NSEqualSizes(grown.size, NSMakeSize(16, 16)) && NSEqualSizes([[grown copy] size], NSMakeSize(16, 16)));
  NSImage *both = [NSImage new]; [both addRepresentations:@[memory(16, 16), memory(32, 32)]]; CHECK(both.representations.count == 2 && NSEqualSizes(both.size, NSMakeSize(16, 16)));
  grown.size = NSMakeSize(20, 10); CHECK(NSEqualSizes(grown.size, NSMakeSize(20, 10)));

  // Pixels with a byte before the colors: without alpha it is only skipped, and it can become the alpha later.
  { NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:2 pixelsHigh:1 bitsPerSample:8 samplesPerPixel:3 hasAlpha:NO isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bitmapFormat:NSBitmapFormatAlphaFirst | NSBitmapFormatAlphaNonpremultiplied bytesPerRow:8 bitsPerPixel:32];
    NSGraphicsContext *g = [NSGraphicsContext graphicsContextWithBitmapImageRep:r]; [NSGraphicsContext saveGraphicsState]; NSGraphicsContext.currentContext = g; [[NSColor colorWithDeviceRed:1 green:.4 blue:.2 alpha:1] setFill]; NSRectFill(NSMakeRect(0, 0, 2, 1)); [NSGraphicsContext restoreGraphicsState];
    CHECK((at(r, 0, 0) & 0xffffff) == 0xff6633); NSImage *m = [[NSImage alloc] initWithSize:NSMakeSize(2, 1)]; [m addRepresentation:r]; d = drawn(2, 1, NO, ^{ [m drawInRect:NSMakeRect(0, 0, 2, 1)]; }); CHECK(at(d, 0, 0) == 0xff6633ff);
    r.bitmapData[0] = 0; r.bitmapData[4] = 255; r.alpha = YES; d = drawn(2, 1, NO, ^{ [m drawInRect:NSMakeRect(0, 0, 2, 1)]; }); CHECK(at(d, 0, 0) == 0 && at(d, 1, 0) == 0xff6633ff); }
  NSString *folder = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSUUID UUID].UUIDString]; [NSFileManager.defaultManager createDirectoryAtPath:folder withIntermediateDirectories:YES attributes:nil error:NULL]; NSString *one = [folder stringByAppendingPathComponent:@"a.png"], *two = [folder stringByAppendingPathComponent:@"a@2x.png"]; [data writeToFile:one atomically:YES]; [data writeToFile:two atomically:YES];
  NSImage *f = [[NSImage alloc] initWithContentsOfFile:one]; CHECK(f.representations.count == 2 && f.size.width == 4); f = [[NSImage alloc] initWithContentsOfFile:two]; CHECK(f.size.width == 2); [NSFileManager.defaultManager removeItemAtPath:folder error:NULL];

  // Names and templates
  CHECK([i setName:@"Mine"] && [NSImage imageNamed:@"Mine"] == i && [i.name isEqual:@"Mine"]); CHECK(![own setName:@"Mine"]); CHECK([i setName:nil] && ![NSImage imageNamed:@"Mine"]); NSImage *plus = [NSImage imageNamed:NSImageNameAddTemplate]; CHECK(plus.isTemplate && plus == [NSImage imageNamed:@"NSAddTemplate"]); CHECK(![NSImage imageNamed:@"NoSuchImage"] && ![NSImage imageNamed:@""]);

  // A catalog in a bundle
  NSString *box = [NSTemporaryDirectory() stringByAppendingPathComponent:[[NSUUID UUID].UUIDString stringByAppendingString:@".bundle"]], *inside = [box stringByAppendingPathComponent:@"Contents/Resources"]; [NSFileManager.defaultManager createDirectoryAtPath:inside withIntermediateDirectories:YES attributes:nil error:NULL];
  CHECK([[[NSData alloc] initWithBase64EncodedString:@(catalog) options:0] writeToFile:[inside stringByAppendingPathComponent:@"Assets.car"] atomically:YES]); NSBundle *bundle = [NSBundle bundleWithPath:box]; NSImage *c = [bundle imageForResource:@"Linked"]; CHECK(c && NSEqualSizes(c.size, NSMakeSize(2, 2)) && !c.isTemplate);
  d = drawn(2, 2, NO, ^{ [c drawInRect:NSMakeRect(0, 0, 2, 2)]; }); CHECK(at(d, 0, 0) == 0x000005ff && at(d, 1, 0) == 0x000006ff && at(d, 0, 1) == 0x000009ff && at(d, 1, 1) == 0x00000aff);
  c = [bundle imageForResource:@"Direct"]; CHECK(c.isTemplate && NSEqualSizes(c.size, NSMakeSize(2, 1))); c = [bundle imageForResource:@"Rows"]; CHECK(NSEqualSizes(c.size, NSMakeSize(1, .5)) && c.representations[0].pixelsWide == 2); CHECK(![bundle imageForResource:@"Missing"] && ![NSImage imageNamed:@"Linked"]); [NSFileManager.defaultManager removeItemAtPath:box error:NULL];

  // A TIFF file with one picture in two sizes
  { NSMutableData *t = [NSMutableData dataWithBytes:"II*\0\0\0\0\0" length:8]; uint32_t before = 4;
    for (uint32_t k = 1; k <= 2; k++) {
      uint32_t strip = (uint32_t)t.length, bytes = 2 * k * k * 3; for (uint32_t p = 0; p < bytes; p++) [t appendBytes:(uint8_t[]){k == 1 ? 40 : 80} length:1];
      uint32_t dots = (uint32_t)t.length; [t appendBytes:(uint32_t[]){72 * k, 1} length:8]; uint32_t at = (uint32_t)t.length; [t replaceBytesInRange:NSMakeRange(before, 4) withBytes:&at];
      uint32_t tags[][4] = {{256, 4, 1, 2 * k}, {257, 4, 1, k}, {258, 4, 1, 8}, {262, 4, 1, 2}, {273, 4, 1, strip}, {277, 4, 1, 3}, {279, 4, 1, bytes}, {282, 5, 1, dots}}; [t appendBytes:(uint16_t[]){8} length:2];
      for (int g = 0; g < 8; g++) { uint16_t two[] = {(uint16_t)tags[g][0], (uint16_t)tags[g][1]}; [t appendBytes:two length:4]; [t appendBytes:tags[g] + 2 length:8]; } before = (uint32_t)t.length; [t appendBytes:(uint32_t[]){0} length:4]; }
    NSImage *m = [[NSImage alloc] initWithData:t]; CHECK(m.representations.count == 2 && NSEqualSizes(m.size, NSMakeSize(2, 1)) && m.representations[1].pixelsWide == 4);
    d = drawn(2, 1, NO, ^{ [m drawInRect:NSMakeRect(0, 0, 2, 1)]; }); CHECK(at(d, 0, 0) == 0x282828ff); d = drawn(4, 2, NO, ^{ [m drawInRect:NSMakeRect(0, 0, 4, 2)]; }); CHECK(at(d, 0, 0) == 0x505050ff); }

  // Edges that keep their size
  NSImage *edge = [NSImage new]; NSBitmapImageRep *e = memory(6, 6); for (int k = 0; k < 36; k++) { uint8_t *p = e.bitmapData + k * 4; BOOL rim = k % 6 == 0 || k % 6 == 5 || k < 6 || k >= 30; p[rim ? 0 : 2] = p[3] = 255; } [edge addRepresentation:e]; edge.capInsets = NSEdgeInsetsMake(1, 1, 1, 1);
  d = drawn(30, 12, NO, ^{ [edge drawInRect:NSMakeRect(0, 0, 30, 12)]; }); CHECK(at(d, 0, 6) == 0xff0000ff && at(d, 1, 6) == 0x0000ffff && at(d, 28, 6) == 0x0000ffff && at(d, 29, 6) == 0xff0000ff && at(d, 15, 0) == 0xff0000ff && at(d, 15, 1) == 0x0000ffff);

  // Buttons and segments
  NSButton *b = [NSButton buttonWithImage:i target:nil action:NULL]; CHECK(b.image == i && b.imagePosition == NSImageOnly && NSEqualSizes(b.intrinsicContentSize, NSMakeSize(16, 28))); b.bordered = NO; CHECK(b.intrinsicContentSize.height == 10); b.imagePosition = NSNoImage; b.title = @"Text"; CHECK(b.intrinsicContentSize.width >= 72); CHECK([NSButton buttonWithTitle:@"Text" image:i target:nil action:NULL].imagePosition == NSImageLeft);
  [b setButtonType:NSButtonTypePushOnPushOff]; [b performClick:nil]; CHECK(b.state == NSControlStateValueOn); [b performClick:nil]; CHECK(b.state == NSControlStateValueOff); NSSegmentedControl *s = [NSSegmentedControl new]; s.segmentCount = 2; [s setImage:i forSegment:1]; CHECK([s imageForSegment:1] == i && ![s imageForSegment:0] && ![s imageForSegment:2]);

  // The view
  NSImageView *v = [[NSImageView alloc] initWithFrame:NSMakeRect(0, 0, 20, 20)]; v.image = i; v.imageScaling = NSImageScaleProportionallyUpOrDown; d = drawn(20, 20, NO, ^{ [v drawRect:v.bounds]; }); CHECK(at(d, 1, 7) == 0xff0000ff && at(d, 10, 1) == 0 && at(d, 18, 7) == 0xffffffff);
  v.imageScaling = NSImageScaleProportionallyDown; v.imageAlignment = NSImageAlignBottomLeft; d = drawn(20, 20, NO, ^{ [v drawRect:v.bounds]; }); CHECK(at(d, 0, 18) == 0xff0000ff && at(d, 6, 18) == 0 && at(d, 1, 7) == 0);
  NSImage *shape = halves(NO); shape.template = YES; v.image = shape; v.contentTintColor = NSColor.greenColor; v.imageScaling = NSImageScaleAxesIndependently; d = drawn(20, 20, NO, ^{ [v drawRect:v.bounds]; }); CHECK(at(d, 5, 15) == 0x00ff00ff && at(d, 5, 5) == 0); CHECK(v.objectValue == shape); v.objectValue = @"text"; CHECK(!v.image);
  printf("image: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
