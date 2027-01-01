// Texts with attributes. CoreFoundation's functions call the same methods, so
// that both sides also work with the subclasses of a program.
#import "private.h"
#include "coding.h"
#include "CFRuntime_Internal.h"

// The text is cut into runs of equal attributes. A run ends where the next
// one begins; neighbours always differ.
typedef struct { NSUInteger at; NSDictionary *attributes; } Run;
typedef struct { NSMutableString *text; Run *runs; NSUInteger used, room; } Store;

static NSUInteger find(Store *s, NSUInteger i) { NSUInteger a = 0, b = s->used; while (b - a > 1) { NSUInteger m = (a + b) / 2; if (s->runs[m].at <= i) a = m; else b = m; } return a; }
static NSUInteger end_of(Store *s, NSUInteger k) { return k + 1 < s->used ? s->runs[k + 1].at : [s->text length]; }
static BOOL same(NSDictionary *a, NSDictionary *b) { return a == b || [a isEqualToDictionary:b]; }
// Replaces `n` runs at `k` by room for `m` others.
static void splice(Store *s, NSUInteger k, NSUInteger n, NSUInteger m) {
  if (s->used - n + m > s->room) { s->room = (s->used - n + m) * 2 + 2; s->runs = realloc(s->runs, s->room * sizeof(Run)); }
  if (n != m && s->used > k + n) memmove(s->runs + k + m, s->runs + k + n, (s->used - k - n) * sizeof(Run));
  s->used = s->used - n + m;
}
// Makes a run begin at `i`, and returns its number.
static NSUInteger cut(Store *s, NSUInteger i) {
  if (i >= [s->text length]) return s->used;
  NSUInteger k = find(s, i); if (s->runs[k].at == i) return k;
  splice(s, k + 1, 0, 1); s->runs[k + 1] = (Run){i, [s->runs[k].attributes retain]}; return k + 1;
}
static void join(Store *s, NSUInteger k) { if (k && k < s->used && same(s->runs[k - 1].attributes, s->runs[k].attributes)) { [s->runs[k].attributes release]; splice(s, k, 1, 0); } }
static void set(Store *s, NSDictionary *a, NSRange r) {
  if (!r.length) return;
  a = [a copy]; NSUInteger from = cut(s, r.location), to = cut(s, NSMaxRange(r)); for (NSUInteger i = from; i < to; i++) [s->runs[i].attributes release];
  splice(s, from, to - from, 1); s->runs[from] = (Run){r.location, a}; join(s, from + 1); join(s, from);
}
// New characters take the attributes of the first one that they replace, or
// else of the one before.
static void replace(Store *s, NSRange r, NSString *by) {
  NSUInteger old = [s->text length], n = [by length]; by = [[by copy] autorelease];
  NSDictionary *a = old ? [[s->runs[find(s, r.length ? r.location : r.location ? r.location - 1 : 0)].attributes retain] autorelease] : [NSDictionary dictionary];
  NSUInteger from = cut(s, r.location), to = cut(s, NSMaxRange(r)); for (NSUInteger i = from; i < to; i++) [s->runs[i].attributes release];
  splice(s, from, to - from, n ? 1 : 0); if (n) s->runs[from] = (Run){r.location, [a retain]};
  for (NSUInteger i = from + (n ? 1 : 0); i < s->used; i++) s->runs[i].at = s->runs[i].at - r.length + n;
  [s->text replaceCharactersInRange:r withString:by]; if (n) join(s, from + 1); join(s, from);
}
static void fill(Store *s, NSAttributedString *from, NSString *text, NSDictionary *a) {
  s->text = [[NSMutableString alloc] initWithString:from ? [from string] : text]; NSUInteger n = [s->text length]; if (!n) return;
  if (!from) { splice(s, 0, 0, 1); s->runs[0] = (Run){0, a ? [a copy] : [[NSDictionary alloc] init]}; return; }
  for (NSUInteger i = 0; i < n;) { NSRange r; NSDictionary *d = [from attributesAtIndex:i effectiveRange:&r]; if (!s->used || !same(s->runs[s->used - 1].attributes, d)) { splice(s, s->used, 0, 1); s->runs[s->used - 1] = (Run){i, d ? [d copy] : [[NSDictionary alloc] init]}; } if (NSMaxRange(r) <= i) break; i = NSMaxRange(r); }
}
static void drop(Store *s) { for (NSUInteger i = 0; i < s->used; i++) [s->runs[i].attributes release]; free(s->runs); [s->text release]; }
static NSDictionary *look(Store *s, NSUInteger i, NSRangePointer r) { NSUInteger k = find(s, i); if (r) *r = NSMakeRange(s->runs[k].at, end_of(s, k) - s->runs[k].at); return s->runs[k].attributes; }

PRIVATE @interface MXEAttributedString : NSAttributedString { Store _store; }
@end
PRIVATE @interface MXEMutableAttributedString : NSMutableAttributedString { Store _store; }
@end
// The text of a mutable object. Changes go through its owner.
PRIVATE @interface MXEOwnedString : NSMutableString { @public NSMutableAttributedString *_owner; }
@end

@implementation NSAttributedString
+ (id)allocWithZone:(NSZone *)z { return self == [NSAttributedString class] ? [MXEAttributedString allocWithZone:z] : self == [NSMutableAttributedString class] ? [MXEMutableAttributedString allocWithZone:z] : [super allocWithZone:z]; }
+ (BOOL)supportsSecureCoding { return YES; }
- (NSString *)string { _MXEAbstract(self, _cmd); }
- (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r { _MXEAbstract(self, _cmd); }
- (id)copyWithZone:(NSZone *)z { return [[NSAttributedString alloc] initWithAttributedString:self]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableAttributedString alloc] initWithAttributedString:self]; }
- (Class)classForCoder { return [NSAttributedString class]; }
- (CFTypeID)_cfTypeID { return _kCFRuntimeIDCFAttributedString; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSAttributedString class]] && [self isEqualToAttributedString:o]); }
- (NSUInteger)hash { return [[self string] hash]; }
- (NSString *)description { NSMutableString *s = [NSMutableString string]; [self enumerateAttributesInRange:NSMakeRange(0, [self length]) options:0 usingBlock:^(NSDictionary *a, NSRange r, BOOL *stop) { [s appendFormat:@"%@%@", [[self string] substringWithRange:r], a]; }]; return s; }
// Lengths of the runs and numbers of their attributes, seven bits in a byte.
static BOOL number(const uint8_t **p, const uint8_t *end, NSUInteger *v) { *v = 0; for (int s = 0; *p < end && s < 63; s += 7) { uint8_t b = *(*p)++; *v |= (NSUInteger)(b & 127) << s; if (!(b & 128)) return YES; } return NO; }
static void put(NSMutableData *d, NSUInteger v) { do { uint8_t b = (uint8_t)((v & 127) | (v > 127 ? 128 : 0)); [d appendBytes:&b length:1]; v >>= 7; } while (v); }
- (void)encodeWithCoder:(NSCoder *)c {
  [c encodeObject:[NSString stringWithString:[self string]] forKey:@"NSString"]; NSMutableArray *all = [NSMutableArray array]; NSMutableData *info = [NSMutableData data];
  [self enumerateAttributesInRange:NSMakeRange(0, [self length]) options:0 usingBlock:^(NSDictionary *a, NSRange r, BOOL *stop) { NSUInteger i = [all indexOfObject:a]; if (i == NSNotFound) { i = [all count]; [all addObject:a]; } put(info, r.length); put(info, i); }];
  if ([all count] == 1) [c encodeObject:[all firstObject] forKey:@"NSAttributes"]; else if ([all count]) { [c encodeObject:all forKey:@"NSAttributes"]; [c encodeObject:info forKey:@"NSAttributeInfo"]; }
}
- (id)initWithCoder:(NSCoder *)c {
  NSString *s = DECODE(c, NSString, @"NSString"); if (!s) s = @"";
  // The classes of the values are those that the caller allows, and basic ones.
  NSSet *known = [NSSet setWithObjects:[NSArray class], [NSDictionary class], [NSString class], [NSNumber class], [NSData class], [NSURL class], nil]; id a = [c decodeObjectOfClasses:[c allowedClasses] ? [known setByAddingObjectsFromSet:[c allowedClasses]] : known forKey:@"NSAttributes"]; NSData *info = DECODE(c, NSData, @"NSAttributeInfo");
  if (!info) return [self initWithString:s attributes:[a isKindOfClass:[NSDictionary class]] ? a : nil];
  NSMutableAttributedString *m = [[[NSMutableAttributedString alloc] initWithString:s] autorelease]; const uint8_t *p = [info bytes], *end = p + [info length]; NSUInteger at = 0, n, k; BOOL good = [a isKindOfClass:[NSArray class]];
  while (good && p < end) { good = number(&p, end, &n) && number(&p, end, &k) && n <= [s length] - at && k < [a count] && [[a objectAtIndex:k] isKindOfClass:[NSDictionary class]]; if (good) { [m setAttributes:[a objectAtIndex:k] range:NSMakeRange(at, n)]; at += n; } }
  if (!good) [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]];
  return [self initWithAttributedString:m];
}
@end
@implementation NSAttributedString (NSExtendedAttributedString)
- (id)initWithString:(NSString *)s { return [self initWithString:s attributes:nil]; }
- (id)initWithString:(NSString *)s attributes:(NSDictionary *)a { _MXEAbstract(self, _cmd); }
- (id)initWithAttributedString:(NSAttributedString *)s { _MXEAbstract(self, _cmd); }
- (NSUInteger)length { return [[self string] length]; }
- (id)attribute:(NSString *)n atIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r { return n ? [[self attributesAtIndex:i effectiveRange:r] objectForKey:n] : nil; }
- (NSAttributedString *)attributedSubstringFromRange:(NSRange)r {
  CHECK_RANGE(r, [self length]); NSMutableAttributedString *m = [[[NSMutableAttributedString alloc] initWithString:[[self string] substringWithRange:r]] autorelease];
  [self enumerateAttributesInRange:r options:NSAttributedStringEnumerationLongestEffectiveRangeNotRequired usingBlock:^(NSDictionary *a, NSRange x, BOOL *stop) { [m setAttributes:a range:NSMakeRange(x.location - r.location, x.length)]; }]; return [[m copy] autorelease];
}
// Grows a range while `equal` holds for the attributes next to it.
- (NSRange)_grow:(NSRange)r in:(NSRange)in while:(BOOL (^)(NSDictionary *))equal {
  r = NSIntersectionRange(r, in); NSRange x;
  while (r.location > in.location && equal([self attributesAtIndex:r.location - 1 effectiveRange:&x])) { x = NSIntersectionRange(x, in); r = NSUnionRange(r, x); }
  while (NSMaxRange(r) < NSMaxRange(in) && equal([self attributesAtIndex:NSMaxRange(r) effectiveRange:&x])) { x = NSIntersectionRange(x, in); r = NSUnionRange(r, x); }
  return r;
}
- (NSDictionary *)attributesAtIndex:(NSUInteger)i longestEffectiveRange:(NSRangePointer)r inRange:(NSRange)in { CHECK_RANGE(in, [self length]); NSRange x; NSDictionary *a = [self attributesAtIndex:i effectiveRange:&x]; if (r) *r = [self _grow:x in:in while:^BOOL(NSDictionary *d) { return same(a, d); }]; return a; }
- (id)attribute:(NSString *)n atIndex:(NSUInteger)i longestEffectiveRange:(NSRangePointer)r inRange:(NSRange)in { CHECK_RANGE(in, [self length]); NSRange x; id v = [self attribute:n atIndex:i effectiveRange:&x]; if (r) *r = [self _grow:x in:in while:^BOOL(NSDictionary *d) { id w = [d objectForKey:n]; return v == w || [v isEqual:w]; }]; return v; }
- (BOOL)isEqualToAttributedString:(NSAttributedString *)o {
  NSUInteger n = [self length]; if (![[self string] isEqualToString:[o string]]) return NO;
  for (NSUInteger i = 0; i < n;) { NSRange a, b; if (!same([self attributesAtIndex:i effectiveRange:&a], [o attributesAtIndex:i effectiveRange:&b])) return NO; i = MIN(NSMaxRange(a), NSMaxRange(b)); } return YES;
}
// The block may change the attributes of its range, so each step looks anew.
- (void)_each:(NSString *)n in:(NSRange)r options:(NSUInteger)o block:(void (^)(id, NSRange, BOOL *))b {
  CHECK_RANGE(r, [self length]); BOOL stop = NO, back = (o & NSAttributedStringEnumerationReverse) != 0, quick = (o & NSAttributedStringEnumerationLongestEffectiveRangeNotRequired) != 0; NSUInteger from = r.location, to = NSMaxRange(r);
  while (!stop && from < to) {
    NSRange in = NSMakeRange(from, to - from), x; NSUInteger i = back ? to - 1 : from; id v = quick ? n ? [self attribute:n atIndex:i effectiveRange:&x] : [self attributesAtIndex:i effectiveRange:&x] : n ? [self attribute:n atIndex:i longestEffectiveRange:&x inRange:in] : [self attributesAtIndex:i longestEffectiveRange:&x inRange:in];
    x = NSIntersectionRange(x, in); if (back) to = x.location; else from = NSMaxRange(x); v = [v retain]; @try { b(v, x, &stop); } @finally { [v release]; } NSUInteger now = [self length]; to = MIN(to, now);
  }
}
- (void)enumerateAttributesInRange:(NSRange)r options:(NSAttributedStringEnumerationOptions)o usingBlock:(void (^)(NSDictionary *, NSRange, BOOL *))b { [self _each:nil in:r options:o block:b]; }
- (void)enumerateAttribute:(NSString *)n inRange:(NSRange)r options:(NSAttributedStringEnumerationOptions)o usingBlock:(void (^)(id, NSRange, BOOL *))b { CHECK_NIL(n); [self _each:n in:r options:o block:b]; }
@end

@implementation NSMutableAttributedString
- (Class)classForCoder { return [NSMutableAttributedString class]; }
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { _MXEAbstract(self, _cmd); }
- (void)setAttributes:(NSDictionary *)a range:(NSRange)r { _MXEAbstract(self, _cmd); }
@end
@implementation NSMutableAttributedString (NSExtendedMutableAttributedString)
// Missing letters are taken from other fonts while drawing.
- (void)fixAttributesInRange:(NSRange)r {}
- (NSMutableString *)mutableString { MXEOwnedString *s = [[[MXEOwnedString alloc] init] autorelease]; s->_owner = [self retain]; return s; }
- (void)_change:(NSRange)r with:(NSDictionary *(^)(NSDictionary *))b {
  CHECK_RANGE(r, [self length]); [self beginEditing];
  for (NSUInteger i = r.location; i < NSMaxRange(r);) { NSRange x; NSDictionary *a = [[[self attributesAtIndex:i effectiveRange:&x] retain] autorelease]; x = NSIntersectionRange(x, r); [self setAttributes:b(a) range:x]; i = NSMaxRange(x); }
  [self endEditing];
}
- (void)addAttribute:(NSString *)n value:(id)v range:(NSRange)r { CHECK_NIL(n); CHECK_NIL(v); [self addAttributes:[NSDictionary dictionaryWithObject:v forKey:n] range:r]; }
- (void)addAttributes:(NSDictionary *)new range:(NSRange)r { [self _change:r with:^NSDictionary *(NSDictionary *a) { if (![a count]) return new; NSMutableDictionary *m = [[a mutableCopy] autorelease]; [m addEntriesFromDictionary:new]; return m; }]; }
- (void)removeAttribute:(NSString *)n range:(NSRange)r { [self _change:r with:^NSDictionary *(NSDictionary *a) { if (![a objectForKey:n]) return a; NSMutableDictionary *m = [[a mutableCopy] autorelease]; [m removeObjectForKey:n]; return m; }]; }
- (void)replaceCharactersInRange:(NSRange)r withAttributedString:(NSAttributedString *)s {
  CHECK_NIL(s); if (s == self) s = [[s copy] autorelease];
  [self beginEditing]; [self replaceCharactersInRange:r withString:[s string]]; NSUInteger n = [s length]; if (n) [s enumerateAttributesInRange:NSMakeRange(0, n) options:NSAttributedStringEnumerationLongestEffectiveRangeNotRequired usingBlock:^(NSDictionary *a, NSRange x, BOOL *stop) { [self setAttributes:a range:NSMakeRange(r.location + x.location, x.length)]; }]; [self endEditing];
}
- (void)insertAttributedString:(NSAttributedString *)s atIndex:(NSUInteger)i { [self replaceCharactersInRange:NSMakeRange(i, 0) withAttributedString:s]; }
- (void)appendAttributedString:(NSAttributedString *)s { [self replaceCharactersInRange:NSMakeRange([self length], 0) withAttributedString:s]; }
- (void)deleteCharactersInRange:(NSRange)r { [self replaceCharactersInRange:r withString:@""]; }
- (void)setAttributedString:(NSAttributedString *)s { [self replaceCharactersInRange:NSMakeRange(0, [self length]) withAttributedString:s]; }
- (void)beginEditing {}
- (void)endEditing {}
@end

#define STORED \
  - (id)init { return [self initWithString:@"" attributes:nil]; } \
  - (id)initWithString:(NSString *)s attributes:(NSDictionary *)a { CHECK_NIL(s); if ((self = [super init])) fill(&_store, nil, s, a); return self; } \
  - (id)initWithAttributedString:(NSAttributedString *)s { if ((self = [super init])) fill(&_store, s, @"", nil); return self; } \
  - (void)dealloc { drop(&_store); [super dealloc]; } \
  - (NSString *)string { return _store.text; } \
  - (NSUInteger)length { return [_store.text length]; } \
  - (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r { if (i >= [_store.text length]) OUT_OF_RANGE(i, [_store.text length]); return look(&_store, i, r); }
@implementation MXEAttributedString
STORED
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
@end
@implementation MXEMutableAttributedString
STORED
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { CHECK_NIL(s); CHECK_RANGE(r, [_store.text length]); replace(&_store, r, s); }
- (void)setAttributes:(NSDictionary *)a range:(NSRange)r { CHECK_RANGE(r, [_store.text length]); set(&_store, a ? a : [NSDictionary dictionary], r); }
@end
@implementation MXEOwnedString
- (void)dealloc { [_owner release]; [super dealloc]; }
- (NSUInteger)length { return [_owner length]; }
- (unichar)characterAtIndex:(NSUInteger)i { return [[_owner string] characterAtIndex:i]; }
- (void)getCharacters:(unichar *)to range:(NSRange)r { [[_owner string] getCharacters:to range:r]; }
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { [_owner replaceCharactersInRange:r withString:s]; }
@end

// ---- The functions of CoreFoundation

#define A ((NSAttributedString *)s)
#define M ((NSMutableAttributedString *)s)
CFTypeID CFAttributedStringGetTypeID(void) { return _kCFRuntimeIDCFAttributedString; }
CFAttributedStringRef CFAttributedStringCreate(CFAllocatorRef a, CFStringRef s, CFDictionaryRef d) { return (CFAttributedStringRef)[[NSAttributedString alloc] initWithString:(NSString *)s attributes:(NSDictionary *)d]; }
CFAttributedStringRef CFAttributedStringCreateWithSubstring(CFAllocatorRef a, CFAttributedStringRef s, CFRange r) { return (CFAttributedStringRef)[[A attributedSubstringFromRange:ns_range(r)] retain]; }
CFAttributedStringRef CFAttributedStringCreateCopy(CFAllocatorRef a, CFAttributedStringRef s) { return (CFAttributedStringRef)[A copy]; }
CFStringRef CFAttributedStringGetString(CFAttributedStringRef s) { return (CFStringRef)[A string]; }
CFIndex CFAttributedStringGetLength(CFAttributedStringRef s) { return (CFIndex)[A length]; }
static void give(CFRange *to, NSRange r) { if (to) *to = cf_range(r); }
CFDictionaryRef CFAttributedStringGetAttributes(CFAttributedStringRef s, CFIndex i, CFRange *e) { NSRange r; id d = [A attributesAtIndex:(NSUInteger)i effectiveRange:&r]; give(e, r); return (CFDictionaryRef)d; }
CFTypeRef CFAttributedStringGetAttribute(CFAttributedStringRef s, CFIndex i, CFStringRef n, CFRange *e) { NSRange r; id v = [A attribute:(NSString *)n atIndex:(NSUInteger)i effectiveRange:&r]; give(e, r); return (CFTypeRef)v; }
CFDictionaryRef CFAttributedStringGetAttributesAndLongestEffectiveRange(CFAttributedStringRef s, CFIndex i, CFRange in, CFRange *e) { NSRange r; id d = [A attributesAtIndex:(NSUInteger)i longestEffectiveRange:&r inRange:ns_range(in)]; give(e, r); return (CFDictionaryRef)d; }
CFTypeRef CFAttributedStringGetAttributeAndLongestEffectiveRange(CFAttributedStringRef s, CFIndex i, CFStringRef n, CFRange in, CFRange *e) { NSRange r; id v = [A attribute:(NSString *)n atIndex:(NSUInteger)i longestEffectiveRange:&r inRange:ns_range(in)]; give(e, r); return (CFTypeRef)v; }
CFMutableAttributedStringRef CFAttributedStringCreateMutable(CFAllocatorRef a, CFIndex most) { return (CFMutableAttributedStringRef)[[NSMutableAttributedString alloc] init]; }
CFMutableAttributedStringRef CFAttributedStringCreateMutableCopy(CFAllocatorRef a, CFIndex most, CFAttributedStringRef s) { return (CFMutableAttributedStringRef)[A mutableCopy]; }
void CFAttributedStringReplaceString(CFMutableAttributedStringRef s, CFRange r, CFStringRef by) { [M replaceCharactersInRange:ns_range(r) withString:(NSString *)by]; }
CFMutableStringRef CFAttributedStringGetMutableString(CFMutableAttributedStringRef s) { return (CFMutableStringRef)[M mutableString]; }
void CFAttributedStringSetAttributes(CFMutableAttributedStringRef s, CFRange r, CFDictionaryRef d, Boolean clear) { if (clear) [M setAttributes:(NSDictionary *)d range:ns_range(r)]; else [M addAttributes:(NSDictionary *)d range:ns_range(r)]; }
void CFAttributedStringSetAttribute(CFMutableAttributedStringRef s, CFRange r, CFStringRef n, CFTypeRef v) { [M addAttribute:(NSString *)n value:(id)v range:ns_range(r)]; }
void CFAttributedStringRemoveAttribute(CFMutableAttributedStringRef s, CFRange r, CFStringRef n) { [M removeAttribute:(NSString *)n range:ns_range(r)]; }
void CFAttributedStringReplaceAttributedString(CFMutableAttributedStringRef s, CFRange r, CFAttributedStringRef by) { [M replaceCharactersInRange:ns_range(r) withAttributedString:(NSAttributedString *)by]; }
void CFAttributedStringBeginEditing(CFMutableAttributedStringRef s) { [M beginEditing]; }
void CFAttributedStringEndEditing(CFMutableAttributedStringRef s) { [M endEditing]; }
