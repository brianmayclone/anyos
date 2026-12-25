// Views that are placed by rules ("Auto Layout"). Both directions are solved
// one after the other, in the coordinates of the uppermost view, from its upper
// left corner. `solve.c` finds the values.
#import "view.h"
#include "solve.h"
#include <stdlib.h>

const CGFloat NSViewNoIntrinsicMetric = -1;
static NSUInteger alive; // rules in use. Without any, nothing here costs time.
static BOOL settling;

static NSView *view_of(id o) { return [o isKindOfClass:[NSView class]] ? o : [o isKindOfClass:[NSLayoutGuide class]] ? [o owningView] : nil; }
@interface NSLayoutGuide () { @public NSView *_owner; NSString *_name; NSRect _rect; int _index; }
@end
@interface NSView (Rules)
- (NSSize)_plainFit;
@end

@implementation NSLayoutConstraint
- (id)animator { return self; }
@synthesize firstItem = _a, secondItem = _b, firstAttribute = _p, secondAttribute = _q, relation = _r, multiplier = _m, identifier = _name;
+ (id)constraintWithItem:(id)a attribute:(NSLayoutAttribute)p relatedBy:(NSLayoutRelation)r toItem:(id)b attribute:(NSLayoutAttribute)q multiplier:(CGFloat)m constant:(CGFloat)k { NSLayoutConstraint *c = [[[self alloc] init] autorelease]; [c _between:a and:b]; c->_p = p; c->_q = q; c->_r = r; c->_m = m; c->_k = k; c->_priority = REQUIRED; return c; }
- (id)initWithCoder:(NSCoder *)c {
  if ((self = [super init])) { [self _between:[c decodeObjectForKey:@"NSFirstItem"] and:[c decodeObjectForKey:@"NSSecondItem"]]; _p = [c decodeIntegerForKey:@"NSFirstAttribute"]; _q = [c decodeIntegerForKey:@"NSSecondAttribute"]; _r = [c decodeIntegerForKey:@"NSRelation"]; _m = [c containsValueForKey:@"NSMultiplier"] ? [c decodeDoubleForKey:@"NSMultiplier"] : 1; _k = [c decodeDoubleForKey:@"NSConstant"]; _priority = [c containsValueForKey:@"NSPriority"] ? [c decodeFloatForKey:@"NSPriority"] : REQUIRED; _name = [[c decodeObjectForKey:@"NSLayoutIdentifier"] copy];
    // The usual distance: 8 between neighbours, 20 to the edge around them.
    _space = [c containsValueForKey:@"NSSymbolicConstant"] && ![c containsValueForKey:@"NSConstant"]; } return self;
}
- (void)encodeWithCoder:(NSCoder *)c { [c encodeDouble:_k forKey:@"NSConstant"]; } - (void)dealloc { objc_destroyWeak(&_a); objc_destroyWeak(&_b); [_name release]; [super dealloc]; }
// The views may go before their rule does. Such a rule has no effect any more.
- (void)_between:(id)a and:(id)b { objc_storeWeak(&_a, a); objc_storeWeak(&_b, b); _two = b != nil; }
- (CGFloat)constant { if (_space) { NSView *a = view_of(_a), *b = view_of(_b); return a && b && ([a isDescendantOf:b] || [b isDescendantOf:a]) ? 20 : 8; } return _k; } - (void)setConstant:(CGFloat)k { if (!_space && _k == k) return; _space = NO; _k = k; [_holder _changed]; }
- (NSLayoutPriority)priority { return _priority; } - (void)setPriority:(NSLayoutPriority)p { if (_priority == p) return; _priority = p; [_holder _changed]; } - (BOOL)isActive { return _on; }
- (void)setActive:(BOOL)y {
  if (y == _on) return; if (!y) { [[self retain] autorelease]; [_holder removeConstraint:self]; return; } NSView *a = view_of(_a), *b = view_of(_b); if (!a) return; if (b) while (a && ![b isDescendantOf:a]) a = a->_superview;
  if (!a) [NSException raise:NSGenericException format:@"Unable to activate constraint with anchors %@ and %@ because they have no common ancestor.", _a, _b]; [a addConstraint:self];
}
+ (void)activateConstraints:(NSArray *)a { for (NSLayoutConstraint *c in a) [c setActive:YES]; } + (void)deactivateConstraints:(NSArray *)a { for (NSLayoutConstraint *c in [[a copy] autorelease]) [c setActive:NO]; }
- (NSString *)description { return [NSString stringWithFormat:@"<NSLayoutConstraint %@.%ld %s %g * %@.%ld + %g @%g>", _a, (long)_p, _r < 0 ? "<=" : _r ? ">=" : "==", _m, _b, (long)_q, [self constant], _priority]; }

// ---- "H:|-[a(>=80)]-8-[b]-|"
static NSCharacterSet *word(void) { static NSCharacterSet *s; if (!s) { NSMutableCharacterSet *m = [NSMutableCharacterSet alphanumericCharacterSet]; [m addCharactersInString:@"_."]; s = [m copy]; } return s; }
static BOOL number(NSScanner *s, NSDictionary *metrics, NSDictionary *views, double *k, id *view) {
  *view = nil; if ([s scanDouble:k]) return YES; NSString *n = nil; if (![s scanCharactersFromSet:word() intoString:&n]) return NO; id v = [metrics objectForKey:n]; if (v) { *k = [v doubleValue]; return YES; } *view = [views objectForKey:n]; return *view != nil;
}
// One "(>=80@500, ...)" or a plain number. Gives relation, value, view and priority to the block.
static BOOL conditions(NSScanner *s, NSDictionary *metrics, NSDictionary *views, void (^use)(NSLayoutRelation, double, id, float)) {
  BOOL many = [s scanString:@"(" intoString:NULL]; do {
    NSLayoutRelation r = [s scanString:@">=" intoString:NULL] ? 1 : [s scanString:@"<=" intoString:NULL] ? -1 : 0; if (!r) [s scanString:@"==" intoString:NULL]; double k = 0, p = REQUIRED; id v, none; if (!number(s, metrics, views, &k, &v)) return NO; if ([s scanString:@"@" intoString:NULL] && !number(s, metrics, nil, &p, &none)) return NO; use(r, k, v, (float)p);
  } while (many && [s scanString:@"," intoString:NULL]); return !many || [s scanString:@")" intoString:NULL];
}
+ (NSArray *)constraintsWithVisualFormat:(NSString *)f options:(NSLayoutFormatOptions)o metrics:(NSDictionary *)metrics views:(NSDictionary *)views {
  NSScanner *s = [NSScanner scannerWithString:f]; BOOL down = [s scanString:@"V:" intoString:NULL]; if (!down) [s scanString:@"H:" intoString:NULL]; NSLayoutAttribute from = down ? NSLayoutAttributeTop : NSLayoutAttributeLeading, to = down ? NSLayoutAttributeBottom : NSLayoutAttributeTrailing, size = down ? NSLayoutAttributeHeight : NSLayoutAttributeWidth;
  NSMutableArray *all = [NSMutableArray array], *row = [NSMutableArray array], *gaps = [NSMutableArray array]; id last = nil; __block BOOL edge = NO, fine = YES; BOOL linked = NO;
#define ADD(a, p, r, b, q, k, w) do { NSLayoutConstraint *c = [self constraintWithItem:a attribute:p relatedBy:r toItem:b attribute:q multiplier:1 constant:k]; c->_priority = w; [all addObject:c]; } while (0)
  NSView *over = nil; for (id v in [views allValues]) if (!over) over = nil; BOOL starts = [s scanString:@"|" intoString:NULL]; edge = starts;
  while (fine && ![s isAtEnd]) {
    [gaps removeAllObjects]; linked = NO; if ([s scanString:@"-" intoString:NULL]) { linked = YES; if (![s scanString:@"[" intoString:NULL] && ![s scanString:@"|" intoString:NULL]) { fine = conditions(s, metrics, nil, ^(NSLayoutRelation r, double k, id v, float p) { [gaps addObject:[NSArray arrayWithObjects:[NSNumber numberWithInteger:r], [NSNumber numberWithDouble:k], [NSNumber numberWithFloat:p], nil]]; }) && [s scanString:@"-" intoString:NULL]; } else [s setScanLocation:[s scanLocation] - 1]; if (!fine) break; }
    BOOL end = [s scanString:@"|" intoString:NULL]; id now = nil; NSString *n = nil; if (!end) { if (![s scanString:@"[" intoString:NULL] || ![s scanCharactersFromSet:word() intoString:&n] || !(now = [views objectForKey:n])) { fine = NO; break; } }
    over = now ? [view_of(now) superview] : [view_of(last) superview]; id a = now ? now : over, b = last ? last : edge ? over : nil; NSLayoutAttribute p = now ? from : to, q = last ? to : from;
    if (a && b) { if ([gaps count]) for (NSArray *g in gaps) ADD(a, p, [[g objectAtIndex:0] integerValue], b, q, [[g objectAtIndex:1] doubleValue], [[g objectAtIndex:2] floatValue]); else ADD(a, p, 0, b, q, !linked ? 0 : now && last ? 8 : 20, REQUIRED); }
    if (end) break; [row addObject:now]; if ([[f substringFromIndex:[s scanLocation]] hasPrefix:@"("]) fine = conditions(s, metrics, views, ^(NSLayoutRelation r, double k, id v, float w) { ADD(now, size, r, v, v ? size : 0, k, w); }); if (fine) fine = [s scanString:@"]" intoString:NULL]; last = now; edge = NO;
  }
  if (!fine) [NSException raise:NSInvalidArgumentException format:@"Unable to parse constraint format: %@", f];
  for (int at = NSLayoutAttributeLeft; at <= NSLayoutAttributeFirstBaseline; at++) if (o & 1ul << at) for (NSUInteger i = 1; i < [row count]; i++) ADD([row objectAtIndex:i], at, 0, [row objectAtIndex:0], at, 0, REQUIRED); return all;
}
@end

NSDictionary *_NSDictionaryOfVariableBindings(NSString *names, id first, ...) {
  NSMutableDictionary *d = [NSMutableDictionary dictionary]; va_list l; va_start(l, first); id o = first; for (NSString *n in [names componentsSeparatedByString:@","]) { if (!o) break; [d setObject:o forKey:[n stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]]]; o = va_arg(l, id); } va_end(l); return d;
}

// ---- Anchors
@interface NSLayoutAnchor () { @public id _item; NSLayoutAttribute _at; }
@end
@implementation NSLayoutAnchor
- (id)item { return _item; } - (id)copyWithZone:(NSZone *)z { return [self retain]; } - (BOOL)isEqual:(id)o { return [o isKindOfClass:[NSLayoutAnchor class]] && ((NSLayoutAnchor *)o)->_item == _item && ((NSLayoutAnchor *)o)->_at == _at; } - (NSUInteger)hash { return (NSUInteger)_item >> 4 ^ (NSUInteger)_at; }
static NSLayoutConstraint *rule(NSLayoutAnchor *a, NSLayoutRelation r, NSLayoutAnchor *b, CGFloat m, CGFloat k) { return [NSLayoutConstraint constraintWithItem:a->_item attribute:a->_at relatedBy:r toItem:b ? b->_item : nil attribute:b ? b->_at : 0 multiplier:m constant:k]; }
#define THREE(rest, ...) - (NSLayoutConstraint *)constraintEqualTo##rest { return rule(self, 0, __VA_ARGS__); } - (NSLayoutConstraint *)constraintGreaterThanOrEqualTo##rest { return rule(self, 1, __VA_ARGS__); } - (NSLayoutConstraint *)constraintLessThanOrEqualTo##rest { return rule(self, -1, __VA_ARGS__); }
THREE(Anchor:(NSLayoutAnchor *)a, a, 1, 0) THREE(Anchor:(NSLayoutAnchor *)a constant:(CGFloat)k, a, 1, k)
@end
@implementation NSLayoutXAxisAnchor
THREE(SystemSpacingAfterAnchor:(NSLayoutXAxisAnchor *)a multiplier:(CGFloat)m, a, 1, 8 * m)
@end
@implementation NSLayoutYAxisAnchor
THREE(SystemSpacingBelowAnchor:(NSLayoutYAxisAnchor *)a multiplier:(CGFloat)m, a, 1, 8 * m)
@end
@implementation NSLayoutDimension
THREE(Constant:(CGFloat)k, (NSLayoutAnchor *)nil, 1, k) THREE(Anchor:(NSLayoutDimension *)a multiplier:(CGFloat)m, a, m, 0) THREE(Anchor:(NSLayoutDimension *)a multiplier:(CGFloat)m constant:(CGFloat)k, a, m, k)
@end
static id anchor(Class k, id item, NSLayoutAttribute at) { NSLayoutAnchor *a = [[[k alloc] init] autorelease]; a->_item = item; a->_at = at; return a; }
#define X(name, at) - (NSLayoutXAxisAnchor *)name { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttribute##at); }
#define Y(name, at) - (NSLayoutYAxisAnchor *)name { return anchor([NSLayoutYAxisAnchor class], self, NSLayoutAttribute##at); }
#define D(name, at) - (NSLayoutDimension *)name { return anchor([NSLayoutDimension class], self, NSLayoutAttribute##at); }
#define ANCHORS X(leadingAnchor, Leading) X(trailingAnchor, Trailing) X(leftAnchor, Left) X(rightAnchor, Right) X(centerXAnchor, CenterX) Y(topAnchor, Top) Y(bottomAnchor, Bottom) Y(centerYAnchor, CenterY) D(widthAnchor, Width) D(heightAnchor, Height)
@implementation NSLayoutGuide
ANCHORS
@synthesize owningView = _owner;
- (id)initWithCoder:(NSCoder *)c { return [super init]; } - (void)encodeWithCoder:(NSCoder *)c { } - (void)dealloc { [_name release]; [super dealloc]; } - (NSString *)identifier { return _name ? _name : @""; } - (void)setIdentifier:(NSString *)n { [_name autorelease]; _name = [n copy]; } - (NSRect)frame { return _rect; }
@end

// ---- Views
static char guides_key, safe_key, margin_key;
@implementation NSView (NSConstraintBasedLayout)
ANCHORS Y(firstBaselineAnchor, FirstBaseline) Y(lastBaselineAnchor, LastBaseline)
- (NSArray *)constraints { return _rules ? [[_rules copy] autorelease] : [NSArray array]; }
- (void)addConstraint:(NSLayoutConstraint *)c { if (!c || c->_holder == self) return; [c retain]; [c->_holder removeConstraint:c]; if (!_rules) _rules = [[NSMutableArray alloc] init]; [_rules addObject:c]; c->_holder = self; c->_on = YES; alive++; [c release]; [self _changed]; }
- (void)removeConstraint:(NSLayoutConstraint *)c { if (!c || c->_holder != self) return; c->_holder = nil; c->_on = NO; alive--; [_rules removeObjectIdenticalTo:c]; [self _changed]; }
- (void)addConstraints:(NSArray *)a { for (NSLayoutConstraint *c in a) if ([c isKindOfClass:[NSLayoutConstraint class]]) [self addConstraint:c]; } - (void)removeConstraints:(NSArray *)a { for (NSLayoutConstraint *c in [[a copy] autorelease]) [self removeConstraint:c]; }
- (void)_leave { [self _changed]; if (!alive) return; for (NSView *p = _superview; p; p = p->_superview) for (NSLayoutConstraint *c in [p constraints]) if ([view_of(c->_a) isDescendantOf:self] || [view_of(c->_b) isDescendantOf:self]) [p removeConstraint:c]; }
// Cells of a table are solved one by one, each is an island.
static NSView *top_of(NSView *v) { while (v->_superview && !v->_island) v = v->_superview; return v; }
- (void)_changed { if (!alive || settling) return; top_of(self)->_unsettled = YES; redraw_later(); } - (void)invalidateIntrinsicContentSize { if (!_translates) [self _changed]; }
+ (BOOL)requiresConstraintBasedLayout { return NO; } - (BOOL)needsUpdateConstraints { return _outdated; } - (void)setNeedsUpdateConstraints:(BOOL)y { if (!y) return; _outdated = YES; if (own(self, @selector(updateConstraints), [NSView class])) { top_of(self)->_unsettled = YES; redraw_later(); } } - (void)updateConstraints { }
- (void)updateConstraintsForSubtreeIfNeeded { for (NSView *v in [self subviews]) [v updateConstraintsForSubtreeIfNeeded]; if (_outdated) { _outdated = NO; if (own(self, @selector(updateConstraints), [NSView class])) [self updateConstraints]; } }
// What a control is as high as by itself should not become higher.
- (NSLayoutPriority)contentHuggingPriorityForOrientation:(NSLayoutConstraintOrientation)o { return _hug[o != 0] > 0 ? _hug[o != 0] : o && [self isKindOfClass:[NSControl class]] ? 750 : 250; } - (void)setContentHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o { _hug[o != 0] = p; [self _changed]; }
- (NSLayoutPriority)contentCompressionResistancePriorityForOrientation:(NSLayoutConstraintOrientation)o { return _resist[o != 0] > 0 ? _resist[o != 0] : 750; } - (void)setContentCompressionResistancePriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o { _resist[o != 0] = p; [self _changed]; }
- (void)_forgetRules { [self removeConstraints:_rules]; for (NSLayoutGuide *g in objc_getAssociatedObject(self, &guides_key)) g->_owner = nil; }
- (NSArray *)layoutGuides { NSArray *a = objc_getAssociatedObject(self, &guides_key); return a ? [[a copy] autorelease] : [NSArray array]; }
- (void)addLayoutGuide:(NSLayoutGuide *)g { NSMutableArray *a = objc_getAssociatedObject(self, &guides_key); if (!a) { a = [NSMutableArray array]; objc_setAssociatedObject(self, &guides_key, a, OBJC_ASSOCIATION_RETAIN_NONATOMIC); } [a addObject:g]; g->_owner = self; }
- (void)removeLayoutGuide:(NSLayoutGuide *)g { if (g->_owner != self) return; for (NSView *p = self; p; p = p->_superview) for (NSLayoutConstraint *c in [p constraints]) if (c->_a == g || c->_b == g) [p removeConstraint:c]; g->_owner = nil; [(NSMutableArray *)objc_getAssociatedObject(self, &guides_key) removeObjectIdenticalTo:g]; }
// A guide with fixed distances to the edges of the view.
- (NSLayoutGuide *)_guide:(void *)key margin:(CGFloat)k { NSLayoutGuide *g = objc_getAssociatedObject(self, key); if (g) return g; g = [[[NSLayoutGuide alloc] init] autorelease]; objc_setAssociatedObject(self, key, g, OBJC_ASSOCIATION_RETAIN_NONATOMIC); [self addLayoutGuide:g]; for (NSNumber *n in [NSArray arrayWithObjects:@1, @2, @3, @4, nil]) { NSInteger at = [n integerValue]; [self addConstraint:[NSLayoutConstraint constraintWithItem:g attribute:at relatedBy:0 toItem:self attribute:at multiplier:1 constant:at & 1 ? k : -k]]; } return g; }
- (NSLayoutGuide *)safeAreaLayoutGuide { return [self _guide:&safe_key margin:0]; } - (NSLayoutGuide *)layoutMarginsGuide { return [self _guide:&margin_key margin:20]; } - (BOOL)hasAmbiguousLayout { return NO; }
- (CGFloat)_heightFor:(CGFloat)w { return [self intrinsicContentSize].height; } - (CGFloat)_baseline:(BOOL)first share:(CGFloat *)k { *k = 1; return 0; }

// ---- All rules of a tree
typedef struct { Rule *rule; int count, room; } Set;
static Rule *add(Set *s, int relation, float priority, double constant) { if (s->count == s->room) { s->room = s->room * 2 + 256; s->rule = reallocf(s->rule, (size_t)s->room * sizeof(Rule)); if (!s->rule) abort(); } Rule *r = &s->rule[s->count++]; *r = (Rule){.relation = relation, .priority = fminf(priority, REQUIRED), .constant = constant}; return r; }
static void term(Rule *r, int variable, double k) { for (int i = 0; i < r->terms; i++) if (r->term[i].variable == variable) { r->term[i].factor += k; return; } if (r->terms < 6) { r->term[r->terms].variable = variable; r->term[r->terms++].factor = k; } }
static int place_of(id o) { return [o isKindOfClass:[NSView class]] ? ((NSView *)o)->_index : [o isKindOfClass:[NSLayoutGuide class]] ? ((NSLayoutGuide *)o)->_index : -1; }
static BOOL vertical(NSLayoutAttribute p) { return p == NSLayoutAttributeTop || p == NSLayoutAttributeBottom || p == NSLayoutAttributeHeight || p == NSLayoutAttributeCenterY || p >= NSLayoutAttributeLastBaseline; }
// Adds `k` times an edge, a middle or a size to a rule. Variable 2 i is the beginning of view i, 2 i + 1 its size.
static void edge(Rule *r, id o, NSLayoutAttribute p, double k) {
  int i = place_of(o) * 2; if (p == NSLayoutAttributeWidth || p == NSLayoutAttributeHeight) { term(r, i + 1, k); return; } term(r, i, k); if (p == NSLayoutAttributeRight || p == NSLayoutAttributeTrailing || p == NSLayoutAttributeBottom) term(r, i + 1, k); else if (p == NSLayoutAttributeCenterX || p == NSLayoutAttributeCenterY) term(r, i + 1, k / 2);
  else if (p >= NSLayoutAttributeLastBaseline) { CGFloat share = 1, c = [o isKindOfClass:[NSView class]] ? [o _baseline:p == NSLayoutAttributeFirstBaseline share:&share] : 0; if (share) term(r, i + 1, k * share); r->constant += k * c; }
}
// Tells whether the rule joins a width and a height. The direction `last` is solved second and obeys such rules.
static BOOL constraint(Set *s, NSLayoutConstraint *c, int axis, int last, const double *other) {
  if ((c->_two && !c->_b) || place_of(c->_a) < 0 || (c->_b && place_of(c->_b) < 0)) return NO; BOOL a = vertical(c->_p), b = c->_b && c->_q ? vertical(c->_q) : a; double k = [c constant]; if (a == b) { if (a != axis) return NO; Rule *r = add(s, (int)c->_r, c->_priority, -k); edge(r, c->_a, c->_p, 1); if (c->_b && c->_q) edge(r, c->_b, c->_q, -c->_m); return NO; }
  double w = other[(axis == a ? place_of(c->_b) : place_of(c->_a)) * 2 + 1]; if (axis == a) { Rule *r = add(s, (int)c->_r, axis == last ? c->_priority : 1, -k - c->_m * w); edge(r, c->_a, c->_p, 1); } else if (axis == last) { Rule *r = add(s, -(int)c->_r, c->_priority, k - w); edge(r, c->_b, c->_q, c->_m); }
  return YES;
}
static void stack(Set *s, NSStackView *v, int axis);
static BOOL collect(NSView *v, NSMutableArray *views, NSMutableArray *rules) { // whether something in here is placed by rules
  NSUInteger at = [views count]; v->_index = -1; [views addObject:v]; BOOL used = !v->_translates; if ([v->_rules count]) { used = YES; [rules addObjectsFromArray:v->_rules]; } for (NSView *w in v->_subviews) if (!w->_island) used |= collect(w, views, rules); if (!used) [views removeObjectsInRange:NSMakeRange(at, [views count] - at)]; return used;
}
// How much of a change the beginning and the size take, as in `stretch`.
static void shares(CGFloat a, CGFloat b, CGFloat all, BOOL low, BOOL inner, BOOL high, double *p, double *q) { CGFloat c = all - a - b, sum = (low ? a : 0) + (inner ? b : 0) + (high ? c : 0); int n = low + inner + high; *p = *q = 0; if (!n) return; if (low) *p = sum > 0 ? a / sum : 1. / n; if (inner) *q = sum > 0 ? b / sum : 1. / n; }
static NSRect from_top(NSView *v) { NSRect f = v->_frame; if (v->_superview && ![v->_superview isFlipped]) f.origin.y = v->_superview->_frame.size.height - NSMaxY(f); return f; }
static NSSize settle(NSView *top, BOOL fit) {
  NSMutableArray *views = [NSMutableArray array], *rules = [NSMutableArray array], *guides = [NSMutableArray array]; if (!collect(top, views, rules)) return NSMakeSize(-1, -1);
  // Views that only appear in a rule follow their masks, and so do all between them and the top.
  NSMutableArray *all = [NSMutableArray arrayWithArray:views]; for (NSView *v in views) v->_index = 0; for (NSLayoutConstraint *c in rules) for (int i = 0; i < 2; i++) { id o = i ? c->_b : c->_a; if ([o isKindOfClass:[NSLayoutGuide class]] && [guides indexOfObjectIdenticalTo:o] == NSNotFound) [guides addObject:o]; NSView *v = view_of(o); if (v && [v isDescendantOf:top]) for (; v != top; v = v->_superview) if ([all indexOfObjectIdenticalTo:v] == NSNotFound) [all addObject:v]; else break; }
  NSMutableArray *sorted = [NSMutableArray arrayWithObject:top]; for (NSUInteger i = 0; i < [sorted count]; i++) for (NSView *w in ((NSView *)[sorted objectAtIndex:i])->_subviews) { w->_index = -1; if ([all indexOfObjectIdenticalTo:w] != NSNotFound) [sorted addObject:w]; }
  views = sorted; int n = 0; for (NSView *v in views) v->_index = n++; for (NSLayoutConstraint *c in rules) for (int i = 0; i < 2; i++) { NSView *v = view_of(i ? c->_b : c->_a); if (v && ![v isDescendantOf:top]) v->_index = -1; } for (NSLayoutGuide *g in guides) g->_index = [g->_owner isDescendantOf:top] ? n++ : -1;
  double *x[2]; NSRect *old = calloc((size_t)n, sizeof *old); for (int k = 0; k < 2; k++) x[k] = calloc((size_t)n * 2, sizeof(double)); NSSize now = top->_frame.size;
  for (NSView *v in views) { int i = v->_index; NSRect f = from_top(v); old[i] = f; if (v == top) f.origin = NSZeroPoint; else { int p = v->_superview->_index; f.origin.x += x[0][p * 2]; f.origin.y += x[1][p * 2]; } x[0][i * 2] = f.origin.x; x[0][i * 2 + 1] = f.size.width; x[1][i * 2] = f.origin.y; x[1][i * 2 + 1] = f.size.height; }
  for (NSLayoutGuide *g in guides) if (g->_index >= 0) { int i = g->_index, p = g->_owner->_index; for (int k = 0; k < 2; k++) if (p >= 0) x[k][i * 2] = x[k][p * 2]; }
  BOOL sheet = top->_window && top->_window->_content == top, mixed = NO; int wrong = 0, last = 1; double *first = malloc((size_t)n * 4 * sizeof *first); for (int k = 0; k < 2; k++) memcpy(first + k * n * 2, x[k], (size_t)n * 2 * sizeof *first);
  // Widths come first, because the height of a text depends on them. If a given height does not
  // allow what follows from the widths, as with a picture in a row, the heights come first.
again:
  for (int turn = 0; turn < 2; turn++) {
    int k = turn ? last : !last, bad; Set s = {0};
#define SIZE(z) (k ? (z).height : (z).width)
    for (NSLayoutConstraint *c in rules) mixed |= constraint(&s, c, k, last, x[!k]); for (int i = 0; i < n; i++) term(add(&s, 1, REQUIRED, 0), i * 2 + 1, 1);
    for (NSView *v in views) {
      int i = v->_index; if (v == top) { term(add(&s, 0, REQUIRED, 0), 0, 1); term(add(&s, 0, fit ? 50 : top->_island ? REQUIRED : sheet || !v->_translates ? 500 : REQUIRED, fit ? 0 : -SIZE(now)), 1, 1); }
      else if (v->_translates) { int p = v->_superview->_index; NSRect f = old[i]; NSSize over = v->_superview->_frame.size; NSUInteger m = v->_superview->_autoresizes ? v->_mask : 0; BOOL turned = k && ![v->_superview isFlipped]; double a, b; shares(k ? f.origin.y : f.origin.x, SIZE(f.size), SIZE(over), m & (k ? turned ? NSViewMaxYMargin : NSViewMinYMargin : NSViewMinXMargin), (m & (k ? NSViewHeightSizable : NSViewWidthSizable)) != 0, (m & (k ? turned ? NSViewMinYMargin : NSViewMaxYMargin : NSViewMaxXMargin)) != 0, &a, &b);
        Rule *r = add(&s, 0, REQUIRED, a * SIZE(over) - (k ? f.origin.y : f.origin.x)); term(r, i * 2, 1); term(r, p * 2, -1); if (a) term(r, p * 2 + 1, -a); r = add(&s, 0, REQUIRED, b * SIZE(over) - SIZE(f.size)); term(r, i * 2 + 1, 1); if (b) term(r, p * 2 + 1, -b); }
      if (v->_translates && !(fit && v == top)) continue; CGFloat want = k ? [v _heightFor:x[0][i * 2 + 1]] : [v intrinsicContentSize].width; if (want >= 0) { term(add(&s, 1, [v contentCompressionResistancePriorityForOrientation:k], -want), i * 2 + 1, 1); term(add(&s, -1, [v contentHuggingPriorityForOrientation:k], -want), i * 2 + 1, 1); }
    }
    for (NSView *v in views) if ([v isKindOfClass:[NSStackView class]]) stack(&s, (NSStackView *)v, k);
    wrong += bad = rules_solve(n * 2, x[k], s.rule, s.count); free(s.rule);
    if (bad && turn && last && mixed) { last = wrong = 0; for (int j = 0; j < 2; j++) memcpy(x[j], first + j * n * 2, (size_t)n * 2 * sizeof *first); goto again; }
  }
  free(first);
  if (wrong && getenv("MXE_DEBUG")) fprintf(stderr, "mxe: %d layout rules contradict others\n", wrong);
  NSSize size = NSMakeSize(round(x[0][1]), round(x[1][1])); if (!fit) {
    if (sheet) { if (!NSEqualSizes(size, now) && size.width <= display.w && size.height <= display.h) [top->_window setContentSize:size]; } else if (!top->_translates && !top->_island) [top setFrameSize:size];
    for (NSView *v in views) { if (v == top || v->_translates) continue; int i = v->_index, p = v->_superview->_index; double e[2][2], o[2]; for (int k = 0; k < 2; k++) { e[k][0] = round(x[k][i * 2]); e[k][1] = round(x[k][i * 2] + x[k][i * 2 + 1]) - e[k][0]; o[k] = round(x[k][p * 2]); } NSRect r = NSMakeRect(e[0][0] - o[0], e[1][0] - o[1], e[0][1], e[1][1]); if (![v->_superview isFlipped]) r.origin.y = v->_superview->_frame.size.height - NSMaxY(r); [v setFrame:r]; }
    for (NSLayoutGuide *g in guides) if (g->_index >= 0 && g->_owner->_index >= 0) { int i = g->_index, p = g->_owner->_index; NSRect r = NSMakeRect(x[0][i * 2] - x[0][p * 2], x[1][i * 2] - x[1][p * 2], x[0][i * 2 + 1], x[1][i * 2 + 1]); if (![g->_owner isFlipped]) r.origin.y = g->_owner->_frame.size.height - NSMaxY(r); g->_rect = r; }
  }
  free(x[0]); free(x[1]); free(old); return size;
}
- (void)_settle {
  NSView *top = top_of(self); for (int i = 0; i < 4 && !settling && (top->_unsettled || (alive && top->_outdated)); i++) { [top updateConstraintsForSubtreeIfNeeded]; top->_unsettled = NO; settling = YES; @try { settle(top, NO); NSWindow *w = top->_window; if (w && w->_content == top && !w->_resizing) { NSSize s = settle(top, YES); if (s.width >= 0 && !NSEqualSizes(s, w->_fitting)) { w->_fitting = s; [w _limits]; } } } @finally { settling = NO; } }
}
- (NSSize)fittingSize { NSSize s = NSMakeSize(-1, -1); if ((alive || _outdated) && !settling) [self updateConstraintsForSubtreeIfNeeded]; if (alive && !settling) { settling = YES; @try { s = settle(self, YES); } @finally { settling = NO; } } return s.width < 0 ? [self _plainFit] : s; }
@end
@implementation NSWindow (NSConstraintBasedLayout)
- (void)layoutIfNeeded { [_content layoutSubtreeIfNeeded]; } - (void)updateConstraintsIfNeeded { [_content updateConstraintsForSubtreeIfNeeded]; }
@end

// ---- Stacks
@interface NSStackView () { @public NSMutableArray *_row; NSInteger _way; NSLayoutAttribute _side; NSStackViewDistribution _share; CGFloat _gap; NSEdgeInsets _inset; BOOL _keeps; __weak id _delegate; float _tight[2], _firm[2]; NSMutableDictionary *_own; }
@end
@implementation NSStackView
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _row = [[NSMutableArray alloc] init]; _side = NSLayoutAttributeCenterY; _share = NSStackViewDistributionGravityAreas; _gap = 8; _tight[0] = _tight[1] = 250; _firm[0] = _firm[1] = REQUIRED; alive++; } return self; } - (void)dealloc { alive--; [_row release]; _row = nil; [_own release]; [super dealloc]; }
- (void)_nib:(NSCoder *)c {
  [super _nib:c]; _way = [c decodeIntegerForKey:@"NSStackViewOrientation"]; _side = [c decodeIntegerForKey:@"NSStackViewAlignment"]; _share = [c decodeIntegerForKey:@"NSStackViewdistribution"]; _gap = [c decodeDoubleForKey:@"NSStackViewSpacing"]; _inset = NSEdgeInsetsMake([c decodeDoubleForKey:@"NSStackViewEdgeInsets.top"], [c decodeDoubleForKey:@"NSStackViewEdgeInsets.left"], [c decodeDoubleForKey:@"NSStackViewEdgeInsets.bottom"], [c decodeDoubleForKey:@"NSStackViewEdgeInsets.right"]); _keeps = ![c decodeBoolForKey:@"NSStackViewDetachesHiddenViews"];
  _tight[0] = [c decodeFloatForKey:@"NSStackViewHorizontalHugging"]; _tight[1] = [c decodeFloatForKey:@"NSStackViewVerticalHugging"]; _firm[0] = [c decodeFloatForKey:@"NSStackViewHorizontalClippingResistance"]; _firm[1] = [c decodeFloatForKey:@"NSStackViewVerticalClippingResistance"]; for (NSView *v in [self subviews]) [self addArrangedSubview:v];
}
+ (id)stackViewWithViews:(NSArray *)a { NSStackView *s = [[[self alloc] initWithFrame:NSZeroRect] autorelease]; [s setTranslatesAutoresizingMaskIntoConstraints:NO]; for (NSView *v in a) [s addArrangedSubview:v]; return s; }
- (NSArray *)arrangedSubviews { return [[_row copy] autorelease]; } - (NSArray *)views { return [self arrangedSubviews]; } - (void)addArrangedSubview:(NSView *)v { [self insertArrangedSubview:v atIndex:(NSInteger)[_row count]]; }
- (void)insertArrangedSubview:(NSView *)v atIndex:(NSInteger)i { if (!v) return; [[v retain] autorelease]; [_row removeObjectIdenticalTo:v]; [_row insertObject:v atIndex:MIN((NSUInteger)MAX(i, 0), [_row count])]; [v setTranslatesAutoresizingMaskIntoConstraints:NO]; if ([v superview] != self) [self addSubview:v]; [self _changed]; }
- (void)removeArrangedSubview:(NSView *)v { [_row removeObjectIdenticalTo:v]; [self _changed]; } - (void)willRemoveSubview:(NSView *)v { [super willRemoveSubview:v]; [_row removeObjectIdenticalTo:v]; } - (void)addView:(NSView *)v inGravity:(NSStackViewGravity)g { [self addArrangedSubview:v]; } - (void)removeView:(NSView *)v { [v removeFromSuperview]; } - (void)setViews:(NSArray *)a inGravity:(NSStackViewGravity)g { for (NSView *v in [self arrangedSubviews]) if (![a containsObject:v]) [v removeFromSuperview]; for (NSView *v in a) [self addArrangedSubview:v]; }
#define PROPERTY(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [self _changed]; }
PROPERTY(NSUserInterfaceLayoutOrientation, orientation, setOrientation, _way) PROPERTY(NSLayoutAttribute, alignment, setAlignment, _side) PROPERTY(NSStackViewDistribution, distribution, setDistribution, _share) PROPERTY(CGFloat, spacing, setSpacing, _gap) PROPERTY(NSEdgeInsets, edgeInsets, setEdgeInsets, _inset) PROPERTY(id, delegate, setDelegate, _delegate) - (BOOL)detachesHiddenViews { return !_keeps; } - (void)setDetachesHiddenViews:(BOOL)y { _keeps = !y; [self _changed]; }
- (void)setCustomSpacing:(CGFloat)s afterView:(NSView *)v { if (!_own) _own = [[NSMutableDictionary alloc] init]; [_own setObject:[NSNumber numberWithDouble:s] forKey:[NSValue valueWithNonretainedObject:v]]; [self _changed]; } - (CGFloat)customSpacingAfterView:(NSView *)v { NSNumber *n = [_own objectForKey:[NSValue valueWithNonretainedObject:v]]; return n ? [n doubleValue] : CGFLOAT_MAX; }
- (void)setVisibilityPriority:(float)p forView:(NSView *)v { [v setHidden:p <= 0]; } - (float)visibilityPriorityForView:(NSView *)v { return [v isHidden] ? 0 : REQUIRED; } - (NSLayoutPriority)huggingPriorityForOrientation:(NSLayoutConstraintOrientation)o { return _tight[o != 0]; } - (void)setHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o { _tight[o != 0] = p; [self _changed]; } - (void)setClippingResistancePriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o { _firm[o != 0] = p; [self _changed]; }
@end
static void stack(Set *s, NSStackView *v, int axis) {
  BOOL along = v->_way == axis; double from = axis ? v->_inset.top : v->_inset.left, to = axis ? v->_inset.bottom : v->_inset.right; NSMutableArray *row = [NSMutableArray array]; for (NSView *w in v->_row) if (![w isHidden] && w->_index >= 0) [row addObject:w]; NSLayoutAttribute low = axis ? NSLayoutAttributeTop : NSLayoutAttributeLeft, high = axis ? NSLayoutAttributeBottom : NSLayoutAttributeRight, middle = axis ? NSLayoutAttributeCenterY : NSLayoutAttributeCenterX, size = axis ? NSLayoutAttributeHeight : NSLayoutAttributeWidth; float firm = v->_firm[axis] > 0 ? v->_firm[axis] : REQUIRED; Rule *r;
  if (!v->_translates && v->_tight[axis] > 0) edge(add(s, 0, v->_tight[axis], 0), v, size, 1); if (![row count]) return; NSUInteger n = [row count];
#define LINK(a, p, relation, b, q, k, w) (r = add(s, relation, w, -(k)), edge(r, a, p, 1), edge(r, b, q, -1))
  if (!along) { NSLayoutAttribute side = v->_side; if (side == NSLayoutAttributeLeading) side = NSLayoutAttributeLeft; if (side == NSLayoutAttributeTrailing) side = NSLayoutAttributeRight; for (NSView *w in row) { BOOL fill = side == size; LINK(w, low, side == low || fill ? 0 : 1, v, low, from, firm); LINK(w, high, side == high || fill ? 0 : -1, v, high, -to, firm); if (side == middle) LINK(w, middle, 0, v, middle, (from - to) / 2, 999); else if (side >= NSLayoutAttributeLastBaseline && w != [row objectAtIndex:0]) LINK(w, side, 0, [row objectAtIndex:0], side, 0, 999); } return; }
  NSStackViewDistribution d = v->_share; LINK([row objectAtIndex:0], low, 0, v, low, from, REQUIRED); LINK([row lastObject], high, d == NSStackViewDistributionGravityAreas ? -1 : 0, v, high, -to, firm);
  for (NSUInteger i = 1; i < n; i++) {
    NSView *a = [row objectAtIndex:i - 1], *b = [row objectAtIndex:i], *first = [row objectAtIndex:0]; NSNumber *g = [v->_own objectForKey:[NSValue valueWithNonretainedObject:a]]; LINK(b, low, d >= NSStackViewDistributionEqualSpacing ? 1 : 0, a, high, g ? [g doubleValue] : v->_gap, REQUIRED);
    if (d == NSStackViewDistributionFillEqually) LINK(b, size, 0, first, size, 0, 999); if (d == NSStackViewDistributionFillProportionally) { NSSize p = [first intrinsicContentSize], q = [b intrinsicContentSize]; double k = axis ? p.height : p.width, m = axis ? q.height : q.width; if (k > 0 && m > 0) { r = add(s, 0, 240, 0); edge(r, b, size, 1); edge(r, first, size, -m / k); } }
    if (d >= NSStackViewDistributionEqualSpacing && i > 1) { NSView *c = [row objectAtIndex:i - 2]; r = add(s, 0, 999, 0); if (d == NSStackViewDistributionEqualSpacing) { edge(r, b, low, 1); edge(r, a, high, -1); edge(r, a, low, -1); edge(r, c, high, 1); } else { edge(r, b, middle, 1); edge(r, a, middle, -2); edge(r, c, middle, 1); } }
  }
}
