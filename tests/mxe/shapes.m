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
int main(void) {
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
    printf("shapes: %d checks, %d failures\n", checks, failures); }
    return failures != 0;
}
