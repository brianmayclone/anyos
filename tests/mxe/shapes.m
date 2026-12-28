// Areas of rectangles (HIShape) against a small bitmap that does the same.
#import <AppKit/AppKit.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef CFTypeRef Shape;
extern Shape HIShapeCreateEmpty(void), HIShapeCreateMutable(void), HIShapeCreateWithRect(const CGRect *), HIShapeCreateMutableCopy(Shape), HIShapeCreateIntersection(Shape, Shape), HIShapeCreateDifference(Shape, Shape), HIShapeCreateUnion(Shape, Shape);
extern OSStatus HIShapeIntersect(Shape, Shape, Shape), HIShapeDifference(Shape, Shape, Shape), HIShapeUnion(Shape, Shape, Shape), HIShapeUnionWithRect(Shape, const CGRect *), HIShapeOffset(Shape, CGFloat, CGFloat), HIShapeReplacePathInCGContext(Shape, CGContextRef);
extern OSStatus HIShapeEnumerate(Shape, OptionBits, OSStatus (*)(int, Shape, const CGRect *, void *), void *);
extern Boolean HIShapeIsEmpty(Shape), HIShapeIsRectangular(Shape), HIShapeContainsPoint(Shape, const CGPoint *);
extern CGRect *HIShapeGetBounds(Shape, CGRect *);

enum { N = 24 };
typedef struct { bool on[N][N]; } Bits;
typedef struct { int starts, ends, rects; CGRect last; bool ordered; Bits bits; bool twice; } Seen;
static OSStatus visit(int message, Shape s, const CGRect *r, void *context) {
    Seen *seen = context;
    if (message == 1) { seen->starts++; seen->ordered = true; }
    if (message == 3) seen->ends++;
    if (message != 2) return 0;
    if (seen->rects++ && (r->origin.y < seen->last.origin.y || (r->origin.y == seen->last.origin.y && r->origin.x <= seen->last.origin.x))) seen->ordered = false;
    seen->last = *r;
    for (int y = r->origin.y; y < CGRectGetMaxY(*r); y++) for (int x = r->origin.x; x < CGRectGetMaxX(*r); x++) { if (seen->bits.on[y][x]) seen->twice = true; seen->bits.on[y][x] = true; }
    return 0;
}
static OSStatus stop(int message, Shape s, const CGRect *r, void *context) { ++*(int *)context; return message == 2 ? -128 : 0; }
static bool same(Shape s, const Bits *b) { Seen seen = {0}; return !HIShapeEnumerate(s, 0, visit, &seen) && seen.starts == 1 && seen.ends == 1 && seen.ordered && !seen.twice && !memcmp(&seen.bits, b, sizeof *b); }
static CGRect any(void) { int x = arc4random_uniform(N - 1), y = arc4random_uniform(N - 1); return CGRectMake(x, y, 1 + arc4random_uniform(N - x - 1), 1 + arc4random_uniform(N - y - 1)); }
static Shape shape(Bits *b) {
    Shape s = HIShapeCreateMutable(); memset(b, 0, sizeof *b);
    for (int i = arc4random_uniform(6); i >= 0; i--) { CGRect r = any(); HIShapeUnionWithRect(s, &r); for (int y = r.origin.y; y < CGRectGetMaxY(r); y++) for (int x = r.origin.x; x < CGRectGetMaxX(r); x++) b->on[y][x] = true; }
    return s;
}
@interface NSBezierPath (Older)
- (NSInteger)elementCount; - (NSBezierPathElement)elementAtIndex:(NSInteger)i associatedPoints:(NSPoint *)p; - (NSBezierPath *)bezierPathByFlatteningPath;
- (void)transformUsingAffineTransform:(NSAffineTransform *)t; - (void)appendBezierPathWithGlyphs:(uint32_t *)g count:(NSInteger)n inFont:(NSFont *)f;
@end
@interface NSScrollView (Older) + (NSSize)frameSizeForContentSize:(NSSize)s hasHorizontalScroller:(BOOL)h hasVerticalScroller:(BOOL)v borderType:(NSUInteger)b; @end
@interface NSCalendarDate : NSDate
+ (NSCalendarDate *)dateWithYear:(NSInteger)y month:(NSUInteger)m day:(NSUInteger)d hour:(NSUInteger)h minute:(NSUInteger)i second:(NSUInteger)s timeZone:(NSTimeZone *)z;
- (NSInteger)dayOfMonth; - (NSInteger)hourOfDay; - (NSInteger)dayOfWeek; - (NSInteger)yearOfCommonEra;
@end
@interface NSDate (Older) - (NSCalendarDate *)dateWithCalendarFormat:(NSString *)f timeZone:(NSTimeZone *)z; @end
static void older(void) {
  NSBezierPath *p = [NSBezierPath bezierPath]; [p moveToPoint:NSMakePoint(0, 0)]; [p curveToPoint:NSMakePoint(30, 0) controlPoint1:NSMakePoint(0, 20) controlPoint2:NSMakePoint(30, 20)]; [p lineToPoint:NSMakePoint(30, -10)]; [p closePath];
  NSPoint q[3]; CHECK(p.elementCount >= 4 && [p elementAtIndex:0 associatedPoints:q] == NSBezierPathElementMoveTo && [p elementAtIndex:1 associatedPoints:q] == NSBezierPathElementCurveTo && q[1].y == 20 && q[2].x == 30 && [p elementAtIndex:3 associatedPoints:NULL] == NSBezierPathElementClosePath);
  NSBezierPath *f = p.bezierPathByFlatteningPath; BOOL straight = YES; CGFloat top = 0; for (NSInteger i = 0; i < f.elementCount; i++) { NSBezierPathElement k = [f elementAtIndex:i associatedPoints:q]; straight &= k != NSBezierPathElementCurveTo; if (k == NSBezierPathElementLineTo) top = fmax(top, q[0].y); } CHECK(straight && f.elementCount > 6 && top > 14 && top < 15.1);
  BOOL thrown = NO; @try { [p elementAtIndex:99 associatedPoints:q]; } @catch (NSException *e) { thrown = [e.name isEqual:NSRangeException]; } CHECK(thrown);
  NSAffineTransform *t = [NSAffineTransform transform]; [t translateXBy:5 yBy:7]; [p transformUsingAffineTransform:t]; [p elementAtIndex:0 associatedPoints:q]; CHECK(q[0].x == 5 && q[0].y == 7);
  NSFont *font = [NSFont systemFontOfSize:20]; unichar c[2] = {'H', 'i'}; CGGlyph g[2]; CTFontGetGlyphsForCharacters((__bridge CTFontRef)font, c, g, 2); uint32_t wide[2] = {g[0], g[1]}; NSBezierPath *word = [NSBezierPath bezierPath]; [word moveToPoint:NSMakePoint(3, 4)]; [word appendBezierPathWithGlyphs:wide count:2 inFont:font]; CHECK(word.elementCount > 12 && word.currentPoint.x > 15 && word.currentPoint.y == 4);
  CHECK([NSScrollView frameSizeForContentSize:NSMakeSize(10, 20) hasHorizontalScroller:YES hasVerticalScroller:YES borderType:1].width == 12);
  NSTextView *v = [[NSTextView alloc] init]; CHECK([v.linkTextAttributes[NSForegroundColorAttributeName] numberOfComponents] == 4);
  NSTimeZone *z = [NSTimeZone timeZoneForSecondsFromGMT:3600]; NSCalendarDate *d = [NSClassFromString(@"NSCalendarDate") dateWithYear:2026 month:12 day:27 hour:9 minute:5 second:7 timeZone:z];
  CHECK(d.dayOfMonth == 27 && d.hourOfDay == 9 && d.dayOfWeek == 0 && d.yearOfCommonEra == 2026 && [d.description isEqual:@"2026-12-27 09:05:07 +0100"]); CHECK([[[NSDate dateWithTimeIntervalSinceReferenceDate:0] dateWithCalendarFormat:@"%d.%m.%Y" timeZone:z].description isEqual:@"01.01.2001"]);
}
// The signs of messages by the four letters of Carbon. With a name on the command line they are written there.
#include <dlfcn.h>
extern OSStatus PlotIconRefInContext(CGContextRef, const CGRect *, SInt16, SInt16, const void *, UInt32, void *);
static void signs(const char *out) {
    void *l = dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", RTLD_NOW); OSStatus (*get)(SInt16, UInt32, UInt32, void **) = dlsym(l, "GetIconRef"), (*drop)(void *) = dlsym(l, "ReleaseIconRef"); CHECK(get && drop); if (!get || !drop) return;
    enum { S = 64 }; const UInt32 letters[] = {'caut', 'stop', 'note', 'ques', 'fldr', 'APPL', 'docu'}, colors[] = {0xF5A623, 0xE0443E, 0x3B82F6, 0x3B82F6};
    uint32_t *all = calloc(S * S * 7, 4); CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(all, S * 7, S, 8, S * 7 * 4, rgb, kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little);
    for (int i = 0; i < 7; i++) {
        void *icon = NULL; CHECK(!get(-32768, 'macs', letters[i], &icon) && icon); CGRect r = CGRectMake(i * S, 0, S, S); CHECK(!PlotIconRefInContext(c, &r, 0, 0, NULL, 0, icon)); drop(icon);
        int right = 0, seen = 0; for (int y = 0; y < S; y++) for (int x = 0; x < S; x++) { uint32_t p = all[y * S * 7 + i * S + x]; seen += p >> 24 != 0; if (i < 4) right += (p & 0xffffff) == colors[i]; } CHECK(seen > S * S / 5 && seen < S * S); if (i < 4) CHECK(right > S * S / 5);
    }
    void *none = &none; CHECK(get(-32768, 'macs', 'nono', &none) == -2580 && !none); CHECK([NSImage imageNamed:NSImageNameCaution] != nil); CHECK([NSWorkspace.sharedWorkspace iconForFileType:@"'caut'"].size.width == 32);
    if (out) { CGImageRef i = CGBitmapContextCreateImage(c); NSBitmapImageRep *b = [[NSBitmapImageRep alloc] initWithCGImage:i]; [[b representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:@(out) atomically:NO]; }
}

int main(int argc, char **argv) {
    @autoreleasepool {
    int right = 0;
    for (int i = 0; i < 200; i++) {
        Bits a, b, both, all, less; Shape p = shape(&a), q = shape(&b);
        for (int y = 0; y < N; y++) for (int x = 0; x < N; x++) { bool u = a.on[y][x], v = b.on[y][x]; both.on[y][x] = u && v; all.on[y][x] = u || v; less.on[y][x] = u && !v; }
        Shape x = HIShapeCreateIntersection(p, q), y = HIShapeCreateUnion(p, q), z = HIShapeCreateDifference(p, q), own = HIShapeCreateMutableCopy(p);
        bool good = same(p, &a) && same(q, &b) && same(x, &both) && same(y, &all) && same(z, &less);
        good &= !HIShapeDifference(own, q, own) && same(own, &less) && !HIShapeUnion(own, x, own) && same(own, &a) && !HIShapeIntersect(own, q, own) && same(own, &both);
        CGPoint at = CGPointMake(arc4random_uniform(N) + .5, arc4random_uniform(N) + .5); good &= HIShapeContainsPoint(y, &at) == all.on[(int)at.y][(int)at.x];
        right += good; CFRelease(p); CFRelease(q); CFRelease(x); CFRelease(y); CFRelease(z); CFRelease(own);
    }
    CHECK(right == 200);
    Shape none = HIShapeCreateEmpty(); CGRect r = CGRectMake(2, 3, 10, 4), out; CHECK(HIShapeIsEmpty(none) && !HIShapeIsRectangular(none) && CGRectIsEmpty(*HIShapeGetBounds(none, &out)));
    Shape one = HIShapeCreateWithRect(&r); CHECK(HIShapeIsRectangular(one) && CGRectEqualToRect(*HIShapeGetBounds(one, &out), r));
    Shape two = HIShapeCreateMutableCopy(one); CGRect below = CGRectMake(2, 7, 10, 4), aside = CGRectMake(20, 0, 1, 1); HIShapeUnionWithRect(two, &below); CHECK(HIShapeIsRectangular(two)); HIShapeUnionWithRect(two, &aside); CHECK(!HIShapeIsRectangular(two));
    CHECK(!HIShapeOffset(two, -2, 1) && CGRectEqualToRect(*HIShapeGetBounds(two, &out), CGRectMake(0, 1, 19, 11)) && CGRectEqualToRect(*HIShapeGetBounds(one, &out), r));
    int called = 0; CHECK(HIShapeEnumerate(two, 0, stop, &called) == -128 && called == 3);
    uint32_t pixels[16 * 16] = {0}; CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(pixels, 16, 16, 8, 64, rgb, kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(c, 1, 1, 1, 1); CHECK(!HIShapeReplacePathInCGContext(one, c)); CGContextFillPath(c); int white = 0; for (int i = 0; i < 256; i++) white += pixels[i] == 0xffffffff; CHECK(white == 40);
    older();
    signs(argc > 1 ? argv[1] : NULL);
    printf("shapes: %d checks, %d failures\n", checks, failures); }
    return failures != 0;
}
