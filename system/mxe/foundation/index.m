// NSIndexSet and the methods of arrays that use it. A set keeps sorted ranges
// that neither overlap nor touch.
#import "private.h"
#include "coding.h"

#define LIMIT ((NSUInteger)NSIntegerMax)
#define CHECK_INDEXES(r) do { if ((r).location >= LIMIT || (r).length > LIMIT - (r).location) \
    _MXERaise(NSRangeException, @"*** -[%@ %s]: range {%lu, %lu} is too large", [self class], sel_getName(_cmd), (unsigned long)(r).location, (unsigned long)(r).length); } while (0)

@implementation NSIndexSet
// The first range that ends behind `i`.
static NSUInteger find(NSIndexSet *s, NSUInteger i) {
  NSUInteger a = 0, b = s->_used;
  while (a < b) { NSUInteger m = (a + b) / 2; if (NSMaxRange(s->_ranges[m]) <= i) a = m + 1; else b = m; }
  return a;
}
// Replaces `n` ranges at `at` by `m` new ones.
static void splice(NSIndexSet *s, NSUInteger at, NSUInteger n, const NSRange *with, NSUInteger m) {
  NSUInteger used = s->_used - n + m;
  if (used > s->_room) { s->_room = used * 2; s->_ranges = reallocf(s->_ranges, s->_room * sizeof(NSRange)); if (!s->_ranges) abort(); }
  for (NSUInteger i = 0; i < n; i++) s->_count -= s->_ranges[at + i].length;
  for (NSUInteger i = 0; i < m; i++) s->_count += with[i].length;
  if (used) memmove(s->_ranges + at + m, s->_ranges + at + n, (s->_used - at - n) * sizeof(NSRange));
  if (m) memcpy(s->_ranges + at, with, m * sizeof(NSRange));
  s->_used = used;
}
static void add(NSIndexSet *s, NSRange r) {
  if (!r.length) return;
  NSUInteger first = r.location ? find(s, r.location - 1) : 0, last = first, end = NSMaxRange(r);
  while (last < s->_used && s->_ranges[last].location <= end) last++;
  if (last > first) { r.location = MIN(r.location, s->_ranges[first].location); end = MAX(end, NSMaxRange(s->_ranges[last - 1])); r.length = end - r.location; }
  splice(s, first, last - first, &r, 1);
}
static void cut(NSIndexSet *s, NSRange r) {
  if (!r.length) return;
  NSUInteger first = find(s, r.location), last = first, end = NSMaxRange(r), n = 0; NSRange rest[2];
  while (last < s->_used && s->_ranges[last].location < end) last++;
  if (last == first) return;
  NSRange a = s->_ranges[first], b = s->_ranges[last - 1];
  if (a.location < r.location) rest[n++] = NSMakeRange(a.location, r.location - a.location);
  if (NSMaxRange(b) > end) rest[n++] = NSMakeRange(end, NSMaxRange(b) - end);
  splice(s, first, last - first, rest, n);
}
+ (BOOL)supportsSecureCoding { return YES; }
+ (id)indexSet { return [[[self alloc] init] autorelease]; }
+ (id)indexSetWithIndex:(NSUInteger)i { return [[[self alloc] initWithIndex:i] autorelease]; }
+ (id)indexSetWithIndexesInRange:(NSRange)r { return [[[self alloc] initWithIndexesInRange:r] autorelease]; }
- (id)initWithIndex:(NSUInteger)i { return [self initWithIndexesInRange:NSMakeRange(i, 1)]; }
- (id)initWithIndexesInRange:(NSRange)r { CHECK_INDEXES(r); if ((self = [super init])) add(self, r); return self; }
- (id)initWithIndexSet:(NSIndexSet *)s { if ((self = [super init]) && s) splice(self, 0, 0, s->_ranges, s->_used); return self; }
// Several ranges are pairs of numbers with seven bits in each byte.
static BOOL number(const uint8_t **p, const uint8_t *end, NSUInteger *v) { *v = 0; for (int s = 0; *p < end && s < 64; s += 7) { uint8_t b = *(*p)++; *v |= (NSUInteger)(b & 127) << s; if (!(b & 128)) return YES; } return NO; }
- (id)initWithCoder:(NSCoder *)c {
  NSMutableIndexSet *s = [NSMutableIndexSet indexSet]; NSInteger n = [c decodeIntegerForKey:@"NSRangeCount"]; BOOL good = n >= 0; NSRange r;
#define ADD if (r.location > NSNotFound - 1 || r.length > NSNotFound - r.location) good = NO; else [s addIndexesInRange:r]
  if (n == 1) { r = NSMakeRange((NSUInteger)[c decodeIntegerForKey:@"NSLocation"], (NSUInteger)[c decodeIntegerForKey:@"NSLength"]); ADD; }
  else if (n > 1) { NSUInteger size = 0; const uint8_t *p = [c decodeBytesForKey:@"NSRangeData" returnedLength:&size], *end = p + size; if (!p) { NSData *d = DECODE(c, NSData, @"NSRangeData"); p = [d bytes]; end = p + [d length]; } for (NSInteger i = 0; good && i < n; i++) { good = number(&p, end, &r.location) && number(&p, end, &r.length); if (good) { ADD; } } }
#undef ADD
  if (!good) [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]];
  return [self initWithIndexSet:s];
}
- (void)encodeWithCoder:(NSCoder *)c {
  [c encodeInteger:(NSInteger)_used forKey:@"NSRangeCount"]; if (_used == 1) { [c encodeInteger:(NSInteger)_ranges[0].location forKey:@"NSLocation"]; [c encodeInteger:(NSInteger)_ranges[0].length forKey:@"NSLength"]; }
  if (_used < 2) return;
  NSMutableData *d = [NSMutableData data]; for (NSUInteger i = 0; i < _used * 2; i++) { NSUInteger v = i & 1 ? _ranges[i / 2].length : _ranges[i / 2].location; do { uint8_t b = (uint8_t)((v & 127) | (v > 127 ? 128 : 0)); [d appendBytes:&b length:1]; v >>= 7; } while (v); } [c encodeObject:d forKey:@"NSRangeData"];
}
- (void)dealloc { free(_ranges); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self isKindOfClass:[NSMutableIndexSet class]] ? [[NSIndexSet alloc] initWithIndexSet:self] : [self retain]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableIndexSet alloc] initWithIndexSet:self]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSIndexSet class]] && [self isEqualToIndexSet:o]); }
- (BOOL)isEqualToIndexSet:(NSIndexSet *)s { return s && s->_used == _used && s->_count == _count && (!_used || !memcmp(s->_ranges, _ranges, _used * sizeof(NSRange))); }
- (NSUInteger)hash { return _used ? _count * 31 + _ranges[0].location + NSMaxRange(_ranges[_used - 1]) : 0; }
- (NSString *)description {
  NSMutableString *s = [NSMutableString stringWithFormat:@"%@", [super description]]; if (!_count) { [s appendString:@"(no indexes)"]; return s; }
  [s appendFormat:@"[number of indexes: %lu (in %lu ranges), indexes: (", (unsigned long)_count, (unsigned long)_used];
  for (NSUInteger i = 0; i < _used; i++) { [s appendFormat:_ranges[i].length > 1 ? @"%s%lu-%lu" : @"%s%lu", i ? " " : "", (unsigned long)_ranges[i].location, (unsigned long)NSMaxRange(_ranges[i]) - 1]; }
  [s appendString:@")]"]; return s;
}
- (NSUInteger)count { return _count; }
- (NSUInteger)firstIndex { return _used ? _ranges[0].location : NSNotFound; }
- (NSUInteger)lastIndex { return _used ? NSMaxRange(_ranges[_used - 1]) - 1 : NSNotFound; }
- (NSUInteger)indexGreaterThanOrEqualToIndex:(NSUInteger)i { NSUInteger n = find(self, i); return n == _used ? NSNotFound : MAX(i, _ranges[n].location); }
- (NSUInteger)indexGreaterThanIndex:(NSUInteger)i { return i >= LIMIT ? NSNotFound : [self indexGreaterThanOrEqualToIndex:i + 1]; }
- (NSUInteger)indexLessThanOrEqualToIndex:(NSUInteger)i { NSUInteger n = find(self, i); if (n < _used && _ranges[n].location <= i) return i; return n ? NSMaxRange(_ranges[n - 1]) - 1 : NSNotFound; }
- (NSUInteger)indexLessThanIndex:(NSUInteger)i { return i ? [self indexLessThanOrEqualToIndex:i - 1] : NSNotFound; }
- (BOOL)containsIndex:(NSUInteger)i { NSUInteger n = find(self, i); return n < _used && _ranges[n].location <= i; }
- (BOOL)containsIndexesInRange:(NSRange)r { if (!r.length) return NO; NSUInteger n = find(self, r.location); return n < _used && _ranges[n].location <= r.location && NSMaxRange(_ranges[n]) >= NSMaxRange(r); }
- (BOOL)containsIndexes:(NSIndexSet *)s { for (NSUInteger i = 0; s && i < s->_used; i++) if (![self containsIndexesInRange:s->_ranges[i]]) return NO; return YES; }
- (BOOL)intersectsIndexesInRange:(NSRange)r { NSUInteger n = find(self, r.location); return r.length && n < _used && _ranges[n].location < NSMaxRange(r); }
- (NSUInteger)countOfIndexesInRange:(NSRange)r { NSUInteger c = 0; for (NSUInteger n = find(self, r.location); n < _used && _ranges[n].location < NSMaxRange(r); n++) c += NSIntersectionRange(_ranges[n], r).length; return c; }
- (NSUInteger)getIndexes:(NSUInteger *)to maxCount:(NSUInteger)max inIndexRange:(NSRangePointer)r {
  NSRange in = r ? *r : NSMakeRange(0, LIMIT); NSUInteger c = 0, next = in.location;
  for (NSUInteger n = find(self, in.location); n < _used && c < max; n++) { NSRange x = NSIntersectionRange(_ranges[n], in); if (!x.length) break; for (NSUInteger i = 0; i < x.length && c < max; i++) { to[c++] = x.location + i; next = x.location + i + 1; } }
  if (r) *r = c == max ? NSMakeRange(next, NSMaxRange(in) - next) : NSMakeRange(NSMaxRange(in), 0);
  return c;
}
// Works on a copy, so that the block may change the set.
- (void)_ranges:(NSRange)in options:(NSEnumerationOptions)o block:(void (NS_NOESCAPE ^)(NSRange r, BOOL *stop))b {
  NSIndexSet *s = [self copy]; BOOL stop = NO;
  @try { for (NSUInteger i = 0; i < s->_used && !stop; i++) { NSRange r = NSIntersectionRange(s->_ranges[o & NSEnumerationReverse ? s->_used - 1 - i : i], in); if (r.length) b(r, &stop); } }
  @finally { [s release]; }
}
- (void)enumerateRangesUsingBlock:(void (NS_NOESCAPE ^)(NSRange r, BOOL *stop))b { [self _ranges:NSMakeRange(0, LIMIT) options:0 block:b]; }
- (void)enumerateRangesWithOptions:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSRange r, BOOL *stop))b { [self _ranges:NSMakeRange(0, LIMIT) options:o block:b]; }
- (void)enumerateIndexesInRange:(NSRange)in options:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b {
  [self _ranges:in options:o block:^(NSRange r, BOOL *stop) { for (NSUInteger i = 0; i < r.length && !*stop; i++) b(o & NSEnumerationReverse ? NSMaxRange(r) - 1 - i : r.location + i, stop); }];
}
- (void)enumerateIndexesWithOptions:(NSEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b { [self enumerateIndexesInRange:NSMakeRange(0, LIMIT) options:o usingBlock:b]; }
- (void)enumerateIndexesUsingBlock:(void (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b { [self enumerateIndexesInRange:NSMakeRange(0, LIMIT) options:0 usingBlock:b]; }
- (NSUInteger)indexPassingTest:(BOOL (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b { __block NSUInteger found = NSNotFound; [self enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { if (b(i, stop)) { found = i; *stop = YES; } }]; return found; }
- (NSIndexSet *)indexesPassingTest:(BOOL (NS_NOESCAPE ^)(NSUInteger i, BOOL *stop))b { NSMutableIndexSet *s = [NSMutableIndexSet indexSet]; [self enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { if (b(i, stop)) [s addIndex:i]; }]; return s; }
@end
@implementation NSMutableIndexSet
- (void)addIndexesInRange:(NSRange)r { CHECK_INDEXES(r); add(self, r); }
- (void)removeIndexesInRange:(NSRange)r { CHECK_INDEXES(r); cut(self, r); }
- (void)addIndex:(NSUInteger)i { [self addIndexesInRange:NSMakeRange(i, 1)]; }
- (void)removeIndex:(NSUInteger)i { [self removeIndexesInRange:NSMakeRange(i, 1)]; }
- (void)addIndexes:(NSIndexSet *)s { [s enumerateRangesUsingBlock:^(NSRange r, BOOL *stop) { add(self, r); }]; }
- (void)removeIndexes:(NSIndexSet *)s { [s enumerateRangesUsingBlock:^(NSRange r, BOOL *stop) { cut(self, r); }]; }
- (void)removeAllIndexes { splice(self, 0, _used, NULL, 0); }
- (void)shiftIndexesStartingAtIndex:(NSUInteger)from by:(NSInteger)d {
  if (!d) return;
  if (d < 0) { NSUInteger n = MIN((NSUInteger)-d, from); cut(self, NSMakeRange(from - n, n)); }
  NSIndexSet *old = [self copy]; cut(self, NSMakeRange(from, LIMIT - from));
  [old enumerateRangesUsingBlock:^(NSRange r, BOOL *stop) {
    r = NSIntersectionRange(r, NSMakeRange(from, LIMIT - from)); if (!r.length) return;
    if (d < 0 && r.location < (NSUInteger)-d) return;
    add(self, NSMakeRange(r.location + (NSUInteger)d, r.length));
  }];
  [old release];
}
@end

@implementation NSArray (MXEIndexes)
- (NSArray *)objectsAtIndexes:(NSIndexSet *)s { CHECK_NIL(s); NSMutableArray *a = [NSMutableArray arrayWithCapacity:[s count]]; [s enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { [a addObject:[self objectAtIndex:i]]; }]; return a; }
- (NSUInteger)indexOfObjectAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(id o, NSUInteger i, BOOL *stop))b { __block NSUInteger at = NSNotFound; [self enumerateObjectsAtIndexes:s options:o usingBlock:^(id x, NSUInteger i, BOOL *stop) { if (b(x, i, stop)) { at = i; *stop = YES; } }]; return at; }
- (NSIndexSet *)indexesOfObjectsAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(id o, NSUInteger i, BOOL *stop))b { NSMutableIndexSet *r = [NSMutableIndexSet indexSet]; [self enumerateObjectsAtIndexes:s options:o usingBlock:^(id x, NSUInteger i, BOOL *stop) { if (b(x, i, stop)) [r addIndex:i]; }]; return r; }
- (NSIndexSet *)indexesOfObjectsPassingTest:(NS_NOESCAPE BOOL (^)(id o, NSUInteger i, BOOL *stop))b { return [self indexesOfObjectsWithOptions:0 passingTest:b]; }
- (NSIndexSet *)indexesOfObjectsWithOptions:(NSEnumerationOptions)o passingTest:(NS_NOESCAPE BOOL (^)(id o, NSUInteger i, BOOL *stop))b {
  NSMutableIndexSet *s = [NSMutableIndexSet indexSet]; [self enumerateObjectsWithOptions:o & NSEnumerationReverse usingBlock:^(id x, NSUInteger i, BOOL *stop) { if (b(x, i, stop)) [s addIndex:i]; }]; return s;
}
- (void)enumerateObjectsAtIndexes:(NSIndexSet *)s options:(NSEnumerationOptions)o usingBlock:(NS_NOESCAPE void (^)(id o, NSUInteger i, BOOL *stop))b { [s enumerateIndexesWithOptions:o usingBlock:^(NSUInteger i, BOOL *stop) { b([self objectAtIndex:i], i, stop); }]; }
@end
@implementation NSMutableArray (MXEIndexes)
#define CHECK_LAST(s, n) do { CHECK_NIL(s); if ([s count] && [s lastIndex] >= (n)) OUT_OF_RANGE([s lastIndex], n); } while (0)
#define CHECK_COUNT(s, a) do { if ([s count] != [a count]) _MXERaise(NSInvalidArgumentException, @"*** -[%@ %s]: %lu objects for %lu indexes", [self class], sel_getName(_cmd), (unsigned long)[a count], (unsigned long)[s count]); } while (0)
- (void)removeObjectsAtIndexes:(NSIndexSet *)s { CHECK_LAST(s, [self count]); [s enumerateRangesWithOptions:NSEnumerationReverse usingBlock:^(NSRange r, BOOL *stop) { [self removeObjectsInRange:r]; }]; }
- (void)replaceObjectsAtIndexes:(NSIndexSet *)s withObjects:(NSArray *)a { CHECK_LAST(s, [self count]); CHECK_COUNT(s, a); __block NSUInteger n = 0; [s enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { [self replaceObjectAtIndex:i withObject:[a objectAtIndex:n++]]; }]; }
- (void)insertObjects:(NSArray *)a atIndexes:(NSIndexSet *)s { CHECK_NIL(s); CHECK_COUNT(s, a); CHECK_LAST(s, [self count] + [a count]); __block NSUInteger n = 0; [s enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { [self insertObject:[a objectAtIndex:n++] atIndex:i]; }]; }
@end
