// Areas made of rectangles that do not overlap (HIShape). wxWidgets keeps in them what has to be drawn again.
#import <AppKit/AppKit.h>

@interface MXEShape : NSObject { @public CGRect *_rects; NSUInteger _count, _room; }
@end
@implementation MXEShape
- (void)dealloc { free(_rects); [super dealloc]; }
@end
#define S(shape) ((MXEShape *)(shape))
typedef OSStatus (*Visitor)(int message, CFTypeRef shape, const CGRect *rect, void *context);
enum { BAD = -50, START = 1, RECT = 2, END = 3, ORIGIN_MASK = 15, BOTTOM = 2, RIGHT = 8 };

static void add(MXEShape *s, CGRect r) {
    if (r.size.width <= 0 || r.size.height <= 0) return;
    if (s->_count == s->_room) { s->_room = s->_room ? s->_room * 2 : 4; s->_rects = reallocf(s->_rects, s->_room * sizeof(CGRect)); if (!s->_rects) abort(); }
    s->_rects[s->_count++] = r;
}
static void add_all(MXEShape *s, MXEShape *from) { for (NSUInteger i = 0, n = from->_count; i < n; i++) add(s, from->_rects[i]); }
static MXEShape *make(void) { return [[MXEShape alloc] init]; }
/* What remains of `r` without `hole`: above and below it, then on both sides. */
static void add_without(MXEShape *s, CGRect r, CGRect hole) {
    CGRect cut = CGRectIntersection(r, hole);
    if (CGRectIsEmpty(cut)) { add(s, r); return; }
    CGFloat top = CGRectGetMinY(cut), low = CGRectGetMaxY(cut), left = CGRectGetMinX(cut), right = CGRectGetMaxX(cut);
    add(s, CGRectMake(r.origin.x, r.origin.y, r.size.width, top - r.origin.y));
    add(s, CGRectMake(r.origin.x, top, left - r.origin.x, low - top));
    add(s, CGRectMake(right, top, CGRectGetMaxX(r) - right, low - top));
    add(s, CGRectMake(r.origin.x, low, r.size.width, CGRectGetMaxY(r) - low));
}
static MXEShape *difference(MXEShape *a, MXEShape *b) {
    MXEShape *left = make(); add_all(left, a);
    for (NSUInteger i = 0; i < b->_count; i++) { MXEShape *next = make(); for (NSUInteger k = 0; k < left->_count; k++) add_without(next, left->_rects[k], b->_rects[i]); [left release]; left = next; }
    return left;
}
static MXEShape *intersection(MXEShape *a, MXEShape *b) {
    MXEShape *both = make();
    for (NSUInteger i = 0; i < a->_count; i++) for (NSUInteger k = 0; k < b->_count; k++) { CGRect r = CGRectIntersection(a->_rects[i], b->_rects[k]); if (!CGRectIsEmpty(r)) add(both, r); }
    return both;
}
static MXEShape *together(MXEShape *a, MXEShape *b) { MXEShape *all = difference(b, a); add_all(all, a); return all; }
static CGRect bounds(MXEShape *s) { CGRect all = CGRectZero; for (NSUInteger i = 0; i < s->_count; i++) all = i ? CGRectUnion(all, s->_rects[i]) : s->_rects[0]; return all; }
/* The result may be one of the operands. */
static OSStatus put(MXEShape *made, CFTypeRef result) {
    MXEShape *to = S(result); CGRect *old = to->_rects; to->_rects = made->_rects; to->_count = made->_count; to->_room = made->_room; made->_rects = NULL; free(old); [made release]; return 0;
}

CFTypeRef HIShapeCreateEmpty(void) { return (CFTypeRef)make(); }
CFTypeRef HIShapeCreateMutable(void) { return (CFTypeRef)make(); }
CFTypeRef HIShapeCreateWithRect(const CGRect *r) { MXEShape *s = make(); if (r) add(s, CGRectStandardize(*r)); return (CFTypeRef)s; }
CFTypeRef HIShapeCreateMutableWithRect(const CGRect *r) { return HIShapeCreateWithRect(r); }
CFTypeRef HIShapeCreateMutableCopy(CFTypeRef s) { MXEShape *copy = make(); if (s) add_all(copy, S(s)); return (CFTypeRef)copy; }
CFTypeRef HIShapeCreateCopy(CFTypeRef s) { return HIShapeCreateMutableCopy(s); }
CFTypeRef HIShapeCreateIntersection(CFTypeRef a, CFTypeRef b) { return a && b ? (CFTypeRef)intersection(S(a), S(b)) : NULL; }
CFTypeRef HIShapeCreateDifference(CFTypeRef a, CFTypeRef b) { return a && b ? (CFTypeRef)difference(S(a), S(b)) : NULL; }
CFTypeRef HIShapeCreateUnion(CFTypeRef a, CFTypeRef b) { return a && b ? (CFTypeRef)together(S(a), S(b)) : NULL; }

OSStatus HIShapeIntersect(CFTypeRef a, CFTypeRef b, CFTypeRef to) { return a && b && to ? put(intersection(S(a), S(b)), to) : BAD; }
OSStatus HIShapeDifference(CFTypeRef a, CFTypeRef b, CFTypeRef to) { return a && b && to ? put(difference(S(a), S(b)), to) : BAD; }
OSStatus HIShapeUnion(CFTypeRef a, CFTypeRef b, CFTypeRef to) { return a && b && to ? put(together(S(a), S(b)), to) : BAD; }
OSStatus HIShapeUnionWithRect(CFTypeRef to, const CGRect *r) { if (!to || !r) return BAD; CFTypeRef other = HIShapeCreateWithRect(r); OSStatus e = HIShapeUnion(to, other, to); CFRelease(other); return e; }
OSStatus HIShapeSetEmpty(CFTypeRef s) { if (!s) return BAD; S(s)->_count = 0; return 0; }
OSStatus HIShapeSetWithShape(CFTypeRef to, CFTypeRef from) { return to && from ? put(S(HIShapeCreateMutableCopy(from)), to) : BAD; }
OSStatus HIShapeOffset(CFTypeRef s, CGFloat x, CGFloat y) { if (!s) return BAD; for (NSUInteger i = 0; i < S(s)->_count; i++) S(s)->_rects[i] = CGRectOffset(S(s)->_rects[i], x, y); return 0; }

Boolean HIShapeIsEmpty(CFTypeRef s) { return !s || !S(s)->_count; }
Boolean HIShapeIsRectangular(CFTypeRef s) {
    if (!s || !S(s)->_count) return false;
    CGRect all = bounds(S(s)); CGFloat area = 0; for (NSUInteger i = 0; i < S(s)->_count; i++) area += S(s)->_rects[i].size.width * S(s)->_rects[i].size.height;
    return fabs(area - all.size.width * all.size.height) < 1e-6 * (1 + area);
}
Boolean HIShapeContainsPoint(CFTypeRef s, const CGPoint *p) { if (s && p) for (NSUInteger i = 0; i < S(s)->_count; i++) if (CGRectContainsPoint(S(s)->_rects[i], *p)) return true; return false; }
Boolean HIShapeIntersectsRect(CFTypeRef s, const CGRect *r) { if (s && r) for (NSUInteger i = 0; i < S(s)->_count; i++) if (!CGRectIsEmpty(CGRectIntersection(S(s)->_rects[i], *r))) return true; return false; }
CGRect *HIShapeGetBounds(CFTypeRef s, CGRect *out) { if (!out) return NULL; *out = s ? bounds(S(s)) : CGRectZero; return out; }
OSStatus HIShapeReplacePathInCGContext(CFTypeRef s, CGContextRef c) { if (!s || !c) return BAD; CGContextBeginPath(c); CGContextAddRects(c, S(s)->_rects, S(s)->_count); return 0; }

static int down(const void *a, const void *b) { const CGRect *p = a, *q = b; if (p->origin.y != q->origin.y) return p->origin.y < q->origin.y ? -1 : 1; return p->origin.x < q->origin.x ? -1 : p->origin.x > q->origin.x; }
/* From the top left unless the options name another corner. */
OSStatus HIShapeEnumerate(CFTypeRef s, OptionBits options, Visitor f, void *context) {
    if (!s || !f) return BAD;
    MXEShape *all = S(HIShapeCreateMutableCopy(s)); qsort(all->_rects, all->_count, sizeof(CGRect), down);
    OSStatus e = f(START, s, NULL, context); const BOOL back = options & ORIGIN_MASK & (BOTTOM | RIGHT);
    for (NSUInteger i = 0; !e && i < all->_count; i++) e = f(RECT, s, &all->_rects[back ? all->_count - 1 - i : i], context);
    OSStatus last = f(END, s, NULL, context); [all release]; return e ? e : last;
}
