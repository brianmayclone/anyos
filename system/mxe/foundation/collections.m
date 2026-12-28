// NSArray, NSDictionary and NSSet on top of CoreFoundation's collections.
#include "private.h"
#include "coding.h"
#include <CFBag.h>

FOUNDATION_EXPORT Boolean _MXEArrayIsMutable(CFArrayRef);
FOUNDATION_EXPORT Boolean _CFDictionaryIsMutable(CFDictionaryRef), _CFSetIsMutable(CFSetRef);
FOUNDATION_EXPORT unsigned long _CFArrayFastEnumeration(CFArrayRef, void *, void *, unsigned long), _CFDictionaryFastEnumeration(CFDictionaryRef, void *, void *, unsigned long), _CFSetFastEnumeration(CFSetRef, void *, void *, unsigned long);
@interface __NSCFArray : NSMutableArray
@end
@interface __NSCFDictionary : NSMutableDictionary
@end
@interface __NSCFSet : NSMutableSet
@end

// ---- descriptions, as property lists of the old kind

static NSString *quoted(NSString *s) {
  NSUInteger n = [s length]; BOOL plain = n > 0;
  for (NSUInteger i = 0; i < n && plain; i++) { unichar c = [s characterAtIndex:i]; plain = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' || c == '$' || c == '/' || c == ':' || c == '.'; }
  if (plain) return s;
  NSMutableString *m = [NSMutableString stringWithString:@"\""];
  for (NSUInteger i = 0; i < n; i++) {
    unichar c = [s characterAtIndex:i];
    if (c == '"' || c == '\\') [m appendFormat:@"\\%C", c]; else if (c == '\n') [m appendString:@"\\n"]; else if (c > 126 || (c < 32 && c != '\t')) [m appendFormat:c > 126 ? @"\\U%04x" : @"\\%03o", c]; else [m appendFormat:@"%C", c];
  }
  [m appendString:@"\""]; return m;
}
static NSString *describe(id o, id locale, NSUInteger level) {
  if ([o isKindOfClass:[NSString class]]) return quoted(o);
  if ([o respondsToSelector:@selector(descriptionWithLocale:indent:)]) return [o descriptionWithLocale:locale indent:level];
  if ([o respondsToSelector:@selector(descriptionWithLocale:)]) { NSString *s = [o descriptionWithLocale:locale]; return [o isKindOfClass:[NSDate class]] ? quoted(s) : s; }
  NSString *s = [o description]; return [o isKindOfClass:[NSNumber class]] || [o isKindOfClass:[NSData class]] ? s : quoted(s);
}
static NSString *space(NSUInteger n) { return [@"" stringByPaddingToLength:n * 4 withString:@" " startingAtIndex:0]; }

// ---- sorting: merges, so that equal objects keep their order

static void merge_sort(id *a, id *room, NSUInteger n, NSComparator c) {
  if (n < 2) return;
  if (n <= 8) { for (NSUInteger i = 1; i < n; i++) { id x = a[i]; NSUInteger k = i; while (k && c(a[k - 1], x) > 0) { a[k] = a[k - 1]; k--; } a[k] = x; } return; }
  NSUInteger h = n / 2; merge_sort(a, room, h, c); merge_sort(a + h, room, n - h, c);
  if (c(a[h - 1], a[h]) <= 0) return;  // already in order
  memcpy(room, a, h * sizeof(id));
  for (NSUInteger i = 0, j = h, k = 0; i < h;) a[k++] = j < n && c(room[i], a[j]) > 0 ? a[j++] : room[i++];
}
static NSArray *sorted(NSArray *a, NSComparator c) {
  NSUInteger n = [a count]; id *l = malloc((n * 2 + 1) * sizeof(id)); [a getObjects:l range:NSMakeRange(0, n)];
  @try { merge_sort(l, l + n, n, c); return [NSArray arrayWithObjects:l count:n]; } @finally { free(l); }
}

@interface MXEIndexEnumerator : NSEnumerator {
@public
  NSArray *_list; NSUInteger _at; BOOL _back;
}
@end
@implementation MXEIndexEnumerator
- (void)dealloc { [_list release]; [super dealloc]; }
- (id)nextObject {
  NSUInteger n = [_list count], i = _back ? _at - 1 : _at;
  if (_back ? _at == 0 || i >= n : i >= n) { [_list release]; _list = nil; return nil; }
  _at = _back ? i : i + 1; return [_list objectAtIndex:i];
}
@end
static NSEnumerator *enumerate(NSArray *a, BOOL back) { MXEIndexEnumerator *e = [[MXEIndexEnumerator alloc] init]; e->_list = [a retain]; e->_back = back; e->_at = back ? [a count] : 0; return [e autorelease]; }

// ---- NSArray

@interface MXEPlaceholderArray : NSMutableArray {
  long _mutable, _unused[2];
}
@end
@implementation NSArray
// Not documented, but Electron asks the file types of its dialogs for it.
- (NSArray *)allObjects { return [[self copy] autorelease]; }
PLACEHOLDER(NSArray, NSMutableArray, MXEPlaceholderArray)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { NSArray *a = [c _decodeObjectsForKey:@"NS.objects"]; return [self initWithArray:a ? a : [NSArray array]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c _encodeObjects:self forKey:@"NS.objects"]; }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (NSUInteger)count { _MXEAbstract(self, _cmd); }
- (id)objectAtIndex:(NSUInteger)i { _MXEAbstract(self, _cmd); }
- (CFTypeID)_cfTypeID { return CFArrayGetTypeID(); }
- (Class)classForCoder { return [NSArray class]; }
- (id)copyWithZone:(NSZone *)z { return [[NSArray alloc] initWithArray:self]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableArray alloc] initWithArray:self]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n {
  NSUInteger i = 0, all = [self count]; if (!s->state) s->mutationsPtr = &s->extra[0];
  s->itemsPtr = b; for (; i < n && s->state < all; i++) b[i] = [self objectAtIndex:s->state++]; return i;
}
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSArray class]] && [self isEqualToArray:o]); }
- (NSUInteger)hash { return [self count]; }
- (NSString *)description { return [self descriptionWithLocale:nil indent:0]; }
@end
@implementation MXEPlaceholderArray
PLACEHOLDER_OBJECT
- (id)init { return [self initWithObjects:NULL count:0]; }
- (id)initWithCapacity:(NSUInteger)n { return (id)CFArrayCreateMutable(DEFAULT, 0, &kCFTypeArrayCallBacks); }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n {
  for (NSUInteger i = 0; i < n; i++) if (!o[i]) _MXERaise(NSInvalidArgumentException, @"*** -[__NSPlaceholderArray initWithObjects:count:]: attempt to insert nil object from objects[%lu]", (unsigned long)i);
  if (!_mutable) return (id)CFArrayCreate(DEFAULT, (const void **)o, (CFIndex)n, &kCFTypeArrayCallBacks);
  CFMutableArrayRef a = CFArrayCreateMutable(DEFAULT, 0, &kCFTypeArrayCallBacks); if (n) CFArrayReplaceValues(a, CFRangeMake(0, 0), (const void **)o, (CFIndex)n); return (id)a;
}
@end

@implementation __NSCFArray
CF_OBJECT
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (NSUInteger)count { return (NSUInteger)CFArrayGetCount((CFArrayRef)self); }
- (id)objectAtIndex:(NSUInteger)i { NSUInteger n = (NSUInteger)CFArrayGetCount((CFArrayRef)self); if (i >= n) OUT_OF_RANGE(i, n); return (id)CFArrayGetValueAtIndex((CFArrayRef)self, (CFIndex)i); }
- (id)objectAtIndexedSubscript:(NSUInteger)i { NSUInteger n = (NSUInteger)CFArrayGetCount((CFArrayRef)self); if (i >= n) OUT_OF_RANGE(i, n); return (id)CFArrayGetValueAtIndex((CFArrayRef)self, (CFIndex)i); }
- (void)getObjects:(id *)o range:(NSRange)r { CHECK_RANGE(r, [self count]); CFArrayGetValues((CFArrayRef)self, cf_range(r), (const void **)o); }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n { return _CFArrayFastEnumeration((CFArrayRef)self, s, b, n); }
- (Class)classForCoder { return _MXEArrayIsMutable((CFArrayRef)self) ? [NSMutableArray class] : [NSArray class]; }
- (id)copyWithZone:(NSZone *)z { return _MXEArrayIsMutable((CFArrayRef)self) ? [super copyWithZone:z] : [self retain]; }
#define MUTABLE_ARRAY if (!_MXEArrayIsMutable((CFArrayRef)self)) _MXERaise(NSInvalidArgumentException, @"-[__NSCFArray %s]: mutating method sent to immutable object", sel_getName(_cmd))
#define A ((CFMutableArrayRef)self)
- (void)addObject:(id)o { MUTABLE_ARRAY; CHECK_NIL(o); CFArrayAppendValue(A, o); }
- (void)insertObject:(id)o atIndex:(NSUInteger)i { MUTABLE_ARRAY; CHECK_NIL(o); if (i > [self count]) OUT_OF_RANGE(i, [self count] + 1); CFArrayInsertValueAtIndex(A, (CFIndex)i, o); }
- (void)removeObjectAtIndex:(NSUInteger)i { MUTABLE_ARRAY; if (i >= [self count]) OUT_OF_RANGE(i, [self count]); CFArrayRemoveValueAtIndex(A, (CFIndex)i); }
- (void)removeLastObject { MUTABLE_ARRAY; NSUInteger n = [self count]; if (!n) OUT_OF_RANGE(0, 0); CFArrayRemoveValueAtIndex(A, (CFIndex)n - 1); }
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(id)o { MUTABLE_ARRAY; CHECK_NIL(o); if (i >= [self count]) OUT_OF_RANGE(i, [self count]); CFArraySetValueAtIndex(A, (CFIndex)i, o); }
- (void)removeAllObjects { MUTABLE_ARRAY; CFArrayRemoveAllValues(A); }
- (void)replaceObjectsInRange:(NSRange)r withObjects:(id *)o count:(NSUInteger)n { MUTABLE_ARRAY; CHECK_RANGE(r, [self count]); CFArrayReplaceValues(A, cf_range(r), (const void **)o, (CFIndex)n); }
@end

// The layouts below are those that Clang writes for constant collections.
@interface NSConstantArray : NSArray {
  NSUInteger _count; id const *_objects;
}
@end
@implementation NSConstantArray
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return NSUIntegerMax; }
- (id)copyWithZone:(NSZone *)z { return self; }
- (NSUInteger)count { return _count; }
- (id)objectAtIndex:(NSUInteger)i { if (i >= _count) OUT_OF_RANGE(i, _count); return _objects[i]; }
- (void)dealloc { if (0) [super dealloc]; }
@end
@interface NSConstantDictionary : NSDictionary {
  NSUInteger _options, _count; id const *_keys, *_objects;
}
@end
@implementation NSConstantDictionary
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return NSUIntegerMax; }
- (id)copyWithZone:(NSZone *)z { return self; }
- (NSUInteger)count { return _count; }
- (id)objectForKey:(id)k { for (NSUInteger i = 0; k && i < _count; i++) if (_keys[i] == k || [_keys[i] isEqual:k]) return _objects[i]; return nil; }
- (NSEnumerator *)keyEnumerator { return enumerate([NSArray arrayWithObjects:_keys count:_count], NO); }
- (void)dealloc { if (0) [super dealloc]; }
@end
extern char empty_array_class __asm("_OBJC_CLASS_$_NSConstantArray"), empty_dictionary_class __asm("_OBJC_CLASS_$_NSConstantDictionary");
FOUNDATION_EXPORT struct { void *isa; NSUInteger n; void *o; } __NSArray0__struct; FOUNDATION_EXPORT struct { void *isa; NSUInteger option, n; void *k, *o; } __NSDictionary0__struct;
__typeof__(__NSArray0__struct) __NSArray0__struct = {&empty_array_class, 0, 0}; __typeof__(__NSDictionary0__struct) __NSDictionary0__struct = {&empty_dictionary_class, 0, 0, 0, 0};
FOUNDATION_EXPORT void *const __NSArray0__, *const __NSDictionary0__;
void *const __NSArray0__ = &__NSArray0__struct, *const __NSDictionary0__ = &__NSDictionary0__struct;

@implementation NSArray (NSArrayCreation)
+ (id)array { return [[[self alloc] init] autorelease]; }
+ (id)arrayWithObject:(id)o { return [[[self alloc] initWithObjects:&o count:1] autorelease]; }
+ (id)arrayWithObjects:(const id *)o count:(NSUInteger)n { return [[[self alloc] initWithObjects:o count:n] autorelease]; }
+ (id)arrayWithObjects:(id)first, ... { COLLECT(first, n, l); id a = [[self alloc] initWithObjects:l count:n]; COLLECTED(l); return [a autorelease]; }
+ (id)arrayWithArray:(NSArray *)a { return [[[self alloc] initWithArray:a] autorelease]; }
+ (id)arrayWithContentsOfFile:(NSString *)p { return [[[self alloc] initWithContentsOfFile:p] autorelease]; }
+ (id)arrayWithContentsOfURL:(NSURL *)u error:(NSError **)e { return [[[self alloc] initWithContentsOfURL:u error:e] autorelease]; }
+ (id)arrayWithContentsOfURL:(NSURL *)u { return [[[self alloc] initWithContentsOfURL:u] autorelease]; }
- (id)initWithObjects:(id)first, ... { COLLECT(first, n, l); self = [self initWithObjects:l count:n]; COLLECTED(l); return self; }
- (id)initWithArray:(NSArray *)a { return [self initWithArray:a copyItems:NO]; }
- (id)initWithArray:(NSArray *)a copyItems:(BOOL)copy {
  NSUInteger n = [a count]; id *l = malloc((n + 1) * sizeof(id)); [a getObjects:l range:NSMakeRange(0, n)];
  if (copy) for (NSUInteger i = 0; i < n; i++) l[i] = [l[i] copy];
  self = [self initWithObjects:l count:n];
  if (copy) for (NSUInteger i = 0; i < n; i++) [l[i] release];
  free(l); return self;
}
static id plist_or_error(NSURL *u, Class c, NSError **e) {
  if (e) *e = nil; NSData *d = [NSData dataWithContentsOfURL:u options:0 error:e]; if (!d) return nil;
  id p = [(id)CFPropertyListCreateWithData(DEFAULT, (CFDataRef)d, 0, NULL, (CFErrorRef *)e) autorelease]; if (p && e) *e = nil; else if (e) [*e autorelease];
  if (!p || [p isKindOfClass:c]) return p;
  if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:3840 userInfo:nil]; return nil;
}
static id plist(NSData *d, Class c, BOOL m) { id p = d ? [(id)CFPropertyListCreateWithData(DEFAULT, (CFDataRef)d, m ? kCFPropertyListMutableContainers : 0, NULL, NULL) autorelease] : nil; return [p isKindOfClass:c] ? p : nil; }
#define FROM_FILE(cluster, how) \
  - (id)initWithContentsOfFile:(NSString *)p { id x = plist([NSData dataWithContentsOfFile:p], [cluster class], YES); if (!x) { [self release]; return nil; } return [self how:x]; } \
  - (id)initWithContentsOfURL:(NSURL *)u { id x = plist([NSData dataWithContentsOfURL:u], [cluster class], YES); if (!x) { [self release]; return nil; } return [self how:x]; } \
  - (id)initWithContentsOfURL:(NSURL *)u error:(NSError **)e { id x = plist_or_error(u, [cluster class], e); if (!x) { [self release]; return nil; } return [self how:x]; }
FROM_FILE(NSArray, initWithArray)
@end

static BOOL write_plist(id p, NSString *path, NSURL *url, BOOL atomic) { NSData *d = [(id)CFPropertyListCreateData(DEFAULT, p, kCFPropertyListXMLFormat_v1_0, 0, NULL) autorelease]; return d && (path ? [d writeToFile:path atomically:atomic] : [d writeToURL:url atomically:atomic]); }
@implementation NSArray (NSExtendedArray)
- (void)getObjects:(id *)o range:(NSRange)r { CHECK_RANGE(r, [self count]); for (NSUInteger i = 0; i < r.length; i++) o[i] = [self objectAtIndex:r.location + i]; }
- (void)getObjects:(id *)o { [self getObjects:o range:NSMakeRange(0, [self count])]; }
- (id)objectAtIndexedSubscript:(NSUInteger)i { return [self objectAtIndex:i]; }
- (NSArray *)arrayByAddingObject:(id)o { CHECK_NIL(o); NSMutableArray *m = [NSMutableArray arrayWithArray:self]; [m addObject:o]; return [[m copy] autorelease]; }
- (NSArray *)arrayByAddingObjectsFromArray:(NSArray *)a { NSMutableArray *m = [NSMutableArray arrayWithArray:self]; [m addObjectsFromArray:a]; return [[m copy] autorelease]; }
- (NSString *)componentsJoinedByString:(NSString *)s { NSMutableString *m = [NSMutableString string]; BOOL more = NO; for (id o in self) { if (more && s) [m appendString:s]; [m appendString:[o description]]; more = YES; } return [[m copy] autorelease]; }
- (NSUInteger)indexOfObject:(id)o inRange:(NSRange)r { CHECK_RANGE(r, [self count]); for (NSUInteger i = r.location; o && i < NSMaxRange(r); i++) { id x = [self objectAtIndex:i]; if (x == o || [o isEqual:x]) return i; } return NSNotFound; }
- (NSUInteger)indexOfObject:(id)o { return [self indexOfObject:o inRange:NSMakeRange(0, [self count])]; }
- (NSUInteger)indexOfObjectIdenticalTo:(id)o inRange:(NSRange)r { CHECK_RANGE(r, [self count]); for (NSUInteger i = r.location; i < NSMaxRange(r); i++) if ([self objectAtIndex:i] == o) return i; return NSNotFound; }
- (NSUInteger)indexOfObjectIdenticalTo:(id)o { return [self indexOfObjectIdenticalTo:o inRange:NSMakeRange(0, [self count])]; }
- (BOOL)containsObject:(id)o { return [self indexOfObject:o] != NSNotFound; }
- (NSString *)descriptionWithLocale:(id)l { return [self descriptionWithLocale:l indent:0]; }
- (NSString *)descriptionWithLocale:(id)l indent:(NSUInteger)n {
  NSMutableString *m = [NSMutableString stringWithFormat:@"%@(\n", n ? @"" : @""]; NSUInteger i = 0, all = [self count];
  for (id o in self) [m appendFormat:@"%@%@%@\n", space(n + 1), describe(o, l, n + 1), ++i < all ? @"," : @""];
  [m appendFormat:@"%@)", space(n)]; return m;
}
- (id)firstObjectCommonWithArray:(NSArray *)a { for (id o in self) if ([a containsObject:o]) return o; return nil; }
- (BOOL)isEqualToArray:(NSArray *)a { NSUInteger n = [self count]; if (n != [a count]) return NO; for (NSUInteger i = 0; i < n; i++) { id x = [self objectAtIndex:i], y = [a objectAtIndex:i]; if (x != y && ![x isEqual:y]) return NO; } return YES; }
- (id)firstObject { return [self count] ? [self objectAtIndex:0] : nil; }
- (id)lastObject { NSUInteger n = [self count]; return n ? [self objectAtIndex:n - 1] : nil; }
- (NSEnumerator *)objectEnumerator { return enumerate(self, NO); }
- (NSEnumerator *)reverseObjectEnumerator { return enumerate(self, YES); }
- (NSArray *)sortedArrayUsingFunction:(NSInteger (*)(id, id, void *))f context:(void *)c { return sorted(self, ^NSComparisonResult(id a, id b) { return (NSComparisonResult)f(a, b, c); }); }
- (NSArray *)sortedArrayUsingSelector:(SEL)s { return sorted(self, ^NSComparisonResult(id a, id b) { return ((NSComparisonResult (*)(id, SEL, id))objc_msgSend)(a, s, b); }); }
- (NSArray *)sortedArrayUsingComparator:(NSComparator)c { return sorted(self, c); }
- (NSArray *)sortedArrayWithOptions:(NSSortOptions)o usingComparator:(NSComparator)c { return sorted(self, c); }
- (NSArray *)subarrayWithRange:(NSRange)r { CHECK_RANGE(r, [self count]); id *l = malloc((r.length + 1) * sizeof(id)); [self getObjects:l range:r]; NSArray *a = [NSArray arrayWithObjects:l count:r.length]; free(l); return a; }
- (void)makeObjectsPerformSelector:(SEL)s { for (id o in self) ((void (*)(id, SEL))objc_msgSend)(o, s); }
- (void)makeObjectsPerformSelector:(SEL)s withObject:(id)a { for (id o in self) ((void (*)(id, SEL, id))objc_msgSend)(o, s, a); }
- (void)enumerateObjectsUsingBlock:(void (^)(id, NSUInteger, BOOL *))b { [self enumerateObjectsWithOptions:0 usingBlock:b]; }
- (void)enumerateObjectsWithOptions:(NSEnumerationOptions)o usingBlock:(void (^)(id, NSUInteger, BOOL *))b {
  CHECK_NIL(b); BOOL stop = NO; NSUInteger i = 0;
  if (o & NSEnumerationReverse) { for (i = [self count]; i-- > 0 && !stop;) b([self objectAtIndex:i], i, &stop); return; }
  for (id x in self) { b(x, i++, &stop); if (stop) break; }
}
- (NSUInteger)indexOfObjectPassingTest:(BOOL (^)(id, NSUInteger, BOOL *))b { return [self indexOfObjectWithOptions:0 passingTest:b]; }
- (NSUInteger)indexOfObjectWithOptions:(NSEnumerationOptions)o passingTest:(BOOL (^)(id, NSUInteger, BOOL *))b { __block NSUInteger at = NSNotFound; [self enumerateObjectsWithOptions:o usingBlock:^(id x, NSUInteger i, BOOL *stop) { if (b(x, i, stop)) { at = i; *stop = YES; } }]; return at; }
- (NSUInteger)indexOfObject:(id)o inSortedRange:(NSRange)r options:(NSBinarySearchingOptions)opt usingComparator:(NSComparator)c {
  CHECK_RANGE(r, [self count]); NSUInteger lo = r.location, hi = NSMaxRange(r); BOOL last = (opt & NSBinarySearchingLastEqual) != 0;
  while (lo < hi) { NSUInteger m = lo + (hi - lo) / 2; NSComparisonResult k = c([self objectAtIndex:m], o); if (k < 0 || (last && k == 0)) lo = m + 1; else hi = m; }
  if (opt & NSBinarySearchingInsertionIndex) return lo;
  if (last) return lo > r.location && c([self objectAtIndex:lo - 1], o) == 0 ? lo - 1 : NSNotFound;
  return lo < NSMaxRange(r) && c([self objectAtIndex:lo], o) == 0 ? lo : NSNotFound;
}
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a { return write_plist(self, p, nil, a); }
- (BOOL)writeToURL:(NSURL *)u atomically:(BOOL)a { return write_plist(self, nil, u, a); }
- (NSArray *)pathsMatchingExtensions:(NSArray *)e { NSMutableArray *m = [NSMutableArray array]; for (NSString *s in self) if ([e containsObject:[s pathExtension]]) [m addObject:s]; return m; }
@end

@implementation NSMutableArray
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (Class)classForCoder { return [NSMutableArray class]; }
- (id)copyWithZone:(NSZone *)z { return [[NSArray alloc] initWithArray:self]; }
- (void)addObject:(id)o { [self insertObject:o atIndex:[self count]]; }
- (void)insertObject:(id)o atIndex:(NSUInteger)i { _MXEAbstract(self, _cmd); }
- (void)removeObjectAtIndex:(NSUInteger)i { _MXEAbstract(self, _cmd); }
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(id)o { _MXEAbstract(self, _cmd); }
- (void)removeLastObject { NSUInteger n = [self count]; if (!n) OUT_OF_RANGE(0, 0); [self removeObjectAtIndex:n - 1]; }
@end
@implementation NSMutableArray (NSExtendedMutableArray)
+ (id)arrayWithCapacity:(NSUInteger)n { return [[[self alloc] initWithCapacity:n] autorelease]; }
- (void)replaceObjectsInRange:(NSRange)r withObjects:(id *)o count:(NSUInteger)n { CHECK_RANGE(r, [self count]); for (NSUInteger i = NSMaxRange(r); i-- > r.location;) [self removeObjectAtIndex:i]; for (NSUInteger i = 0; i < n; i++) [self insertObject:o[i] atIndex:r.location + i]; }
- (void)replaceObjectsInRange:(NSRange)r withObjectsFromArray:(NSArray *)a { NSUInteger n = [a count]; id *l = malloc((n + 1) * sizeof(id)); [a getObjects:l range:NSMakeRange(0, n)]; @try { [self replaceObjectsInRange:r withObjects:l count:n]; } @finally { free(l); } }
- (void)replaceObjectsInRange:(NSRange)r withObjectsFromArray:(NSArray *)a range:(NSRange)f { [self replaceObjectsInRange:r withObjectsFromArray:[a subarrayWithRange:f]]; }
- (void)addObjectsFromArray:(NSArray *)a { if (a) [self replaceObjectsInRange:NSMakeRange([self count], 0) withObjectsFromArray:a]; }
- (void)exchangeObjectAtIndex:(NSUInteger)i withObjectAtIndex:(NSUInteger)k { id a = [[self objectAtIndex:i] retain]; [self replaceObjectAtIndex:i withObject:[self objectAtIndex:k]]; [self replaceObjectAtIndex:k withObject:a]; [a release]; }
- (void)removeAllObjects { [self removeObjectsInRange:NSMakeRange(0, [self count])]; }
- (void)removeObjectsInRange:(NSRange)r { [self replaceObjectsInRange:r withObjects:NULL count:0]; }
- (void)removeObject:(id)o inRange:(NSRange)r { CHECK_RANGE(r, [self count]); [o retain]; for (NSUInteger i = NSMaxRange(r); i-- > r.location;) if ([o isEqual:[self objectAtIndex:i]]) [self removeObjectAtIndex:i]; [o release]; }
- (void)removeObject:(id)o { [self removeObject:o inRange:NSMakeRange(0, [self count])]; }
- (void)removeObjectIdenticalTo:(id)o inRange:(NSRange)r { CHECK_RANGE(r, [self count]); for (NSUInteger i = NSMaxRange(r); i-- > r.location;) if (o == [self objectAtIndex:i]) [self removeObjectAtIndex:i]; }
- (void)removeObjectIdenticalTo:(id)o { [self removeObjectIdenticalTo:o inRange:NSMakeRange(0, [self count])]; }
- (void)removeObjectsInArray:(NSArray *)a { NSSet *s = [NSSet setWithArray:a]; for (NSUInteger i = [self count]; i-- > 0;) if ([s containsObject:[self objectAtIndex:i]]) [self removeObjectAtIndex:i]; }
- (void)setArray:(NSArray *)a { if (a != self) [self replaceObjectsInRange:NSMakeRange(0, [self count]) withObjectsFromArray:a]; }
- (void)setObject:(id)o atIndex:(NSUInteger)i { if (i == [self count]) [self addObject:o]; else [self replaceObjectAtIndex:i withObject:o]; }
- (void)setObject:(id)o atIndexedSubscript:(NSUInteger)i { [self setObject:o atIndex:i]; }
- (void)sortUsingFunction:(NSInteger (*)(id, id, void *))f context:(void *)c { [self setArray:[self sortedArrayUsingFunction:f context:c]]; }
- (void)sortUsingSelector:(SEL)s { [self setArray:[self sortedArrayUsingSelector:s]]; }
- (void)sortUsingComparator:(NSComparator)c { [self setArray:sorted(self, c)]; }
- (void)sortWithOptions:(NSSortOptions)o usingComparator:(NSComparator)c { [self setArray:sorted(self, c)]; }
@end

// ---- NSDictionary

static const void *key_copy(CFAllocatorRef a, const void *k) { return [(id)k copyWithZone:NULL]; }
static void object_release(CFAllocatorRef a, const void *k) { [(id)k release]; }
static Boolean object_equal(const void *a, const void *b) { return a == b || [(id)a isEqual:(id)b]; }
static CFHashCode object_hash(const void *a) { return [(id)a hash]; }
static const CFDictionaryKeyCallBacks keys = {0, key_copy, object_release, CFCopyDescription, object_equal, object_hash};

@interface MXEPlaceholderDictionary : NSMutableDictionary {
  long _mutable, _unused[2];
}
@end
@implementation NSDictionary
PLACEHOLDER(NSDictionary, NSMutableDictionary, MXEPlaceholderDictionary)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { NSArray *k = [c _decodeObjectsForKey:@"NS.keys"], *v = [c _decodeObjectsForKey:@"NS.objects"]; if ([k count] != [v count]) { [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]]; k = v = nil; } return [self initWithObjects:v ? v : [NSArray array] forKeys:k ? k : [NSArray array]]; }
- (void)encodeWithCoder:(NSCoder *)c { NSArray *k = [self allKeys]; NSMutableArray *v = [NSMutableArray array]; for (id x in k) [v addObject:[self objectForKey:x]]; [c _encodeObjects:k forKey:@"NS.keys"]; [c _encodeObjects:v forKey:@"NS.objects"]; }
- (id)initWithObjects:(const id *)o forKeys:(const id<NSCopying> *)k count:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (NSUInteger)count { _MXEAbstract(self, _cmd); }
- (id)objectForKey:(id)k { _MXEAbstract(self, _cmd); }
- (NSEnumerator *)keyEnumerator { _MXEAbstract(self, _cmd); }
- (CFTypeID)_cfTypeID { return CFDictionaryGetTypeID(); }
- (Class)classForCoder { return [NSDictionary class]; }
- (id)copyWithZone:(NSZone *)z { return [[NSDictionary alloc] initWithDictionary:self]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableDictionary alloc] initWithDictionary:self]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n {
  if (!s->state) { s->state = 1; s->extra[1] = (unsigned long)[self keyEnumerator]; } s->mutationsPtr = &s->extra[0]; s->itemsPtr = b;
  NSUInteger i = 0; for (id k; i < n && (k = [(id)s->extra[1] nextObject]);) b[i++] = k; return i;
}
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSDictionary class]] && [self isEqualToDictionary:o]); }
- (NSUInteger)hash { return [self count]; }
- (NSString *)description { return [self descriptionWithLocale:nil indent:0]; }
@end
@implementation MXEPlaceholderDictionary
PLACEHOLDER_OBJECT
- (id)init { return [self initWithObjects:NULL forKeys:NULL count:0]; }
- (id)initWithCapacity:(NSUInteger)n { return (id)CFDictionaryCreateMutable(DEFAULT, 0, &keys, &kCFTypeDictionaryValueCallBacks); }
- (id)initWithObjects:(const id *)o forKeys:(const id<NSCopying> *)k count:(NSUInteger)n {
  for (NSUInteger i = 0; i < n; i++) if (!o[i] || !k[i]) _MXERaise(NSInvalidArgumentException, @"*** -[__NSPlaceholderDictionary initWithObjects:forKeys:count:]: attempt to insert nil object from %s[%lu]", o[i] ? "keys" : "objects", (unsigned long)i);
  if (!_mutable) return (id)CFDictionaryCreate(DEFAULT, (const void **)k, (const void **)o, (CFIndex)n, &keys, &kCFTypeDictionaryValueCallBacks);
  CFMutableDictionaryRef d = CFDictionaryCreateMutable(DEFAULT, 0, &keys, &kCFTypeDictionaryValueCallBacks); for (NSUInteger i = 0; i < n; i++) CFDictionarySetValue(d, k[i], o[i]); return (id)d;
}
@end
@implementation __NSCFDictionary
CF_OBJECT
#define D ((CFMutableDictionaryRef)self)
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (NSUInteger)count { return (NSUInteger)CFDictionaryGetCount(D); }
- (id)objectForKey:(id)k { return k ? (id)CFDictionaryGetValue(D, k) : nil; }
- (NSEnumerator *)keyEnumerator { return enumerate([self allKeys], NO); }
- (void)getObjects:(id *)o andKeys:(id *)k { CFDictionaryGetKeysAndValues(D, (const void **)k, (const void **)o); }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n { return _CFDictionaryFastEnumeration(D, s, b, n); }
- (Class)classForCoder { return _CFDictionaryIsMutable(D) ? [NSMutableDictionary class] : [NSDictionary class]; }
- (id)copyWithZone:(NSZone *)z { return _CFDictionaryIsMutable(D) ? [super copyWithZone:z] : [self retain]; }
#define MUTABLE_DICTIONARY if (!_CFDictionaryIsMutable(D)) _MXERaise(NSInvalidArgumentException, @"-[__NSCFDictionary %s]: mutating method sent to immutable object", sel_getName(_cmd))
- (void)setObject:(id)o forKey:(id)k { MUTABLE_DICTIONARY; CHECK_NIL(o); if (!k) _MXERaise(NSInvalidArgumentException, @"*** -[%@ setObject:forKey:]: key cannot be nil", [self class]); CFDictionarySetValue(D, k, o); }
- (void)removeObjectForKey:(id)k { MUTABLE_DICTIONARY; if (!k) _MXERaise(NSInvalidArgumentException, @"*** -[%@ removeObjectForKey:]: key cannot be nil", [self class]); CFDictionaryRemoveValue(D, k); }
- (void)removeAllObjects { MUTABLE_DICTIONARY; CFDictionaryRemoveAllValues(D); }
@end
@implementation NSDictionary (NSDictionaryCreation)
+ (id)dictionary { return [[[self alloc] init] autorelease]; }
+ (id)dictionaryWithObject:(id)o forKey:(id<NSCopying>)k { return [[[self alloc] initWithObjects:&o forKeys:&k count:1] autorelease]; }
+ (id)dictionaryWithObjects:(const id *)o forKeys:(const id<NSCopying> *)k count:(NSUInteger)n { return [[[self alloc] initWithObjects:o forKeys:k count:n] autorelease]; }
static id pairs(NSDictionary *d, id *l, NSUInteger n) {
  if (n & 1) _MXERaise(NSInvalidArgumentException, @"+[NSDictionary dictionaryWithObjectsAndKeys:]: second object of each pair must be non-nil.");
  id *t = malloc((n + 1) * sizeof(id)); for (NSUInteger i = 0; i < n / 2; i++) { t[i] = l[i * 2]; t[n / 2 + i] = l[i * 2 + 1]; }
  d = [d initWithObjects:t forKeys:t + n / 2 count:n / 2]; free(t); return d;
}
+ (id)dictionaryWithObjectsAndKeys:(id)first, ... { COLLECT(first, n, l); id d = pairs([self alloc], l, n); COLLECTED(l); return [d autorelease]; }
- (id)initWithObjectsAndKeys:(id)first, ... { COLLECT(first, n, l); self = pairs(self, l, n); COLLECTED(l); return self; }
+ (id)dictionaryWithDictionary:(NSDictionary *)d { return [[[self alloc] initWithDictionary:d] autorelease]; }
+ (id)dictionaryWithObjects:(NSArray *)o forKeys:(NSArray *)k { return [[[self alloc] initWithObjects:o forKeys:k] autorelease]; }
+ (id)dictionaryWithContentsOfFile:(NSString *)p { return [[[self alloc] initWithContentsOfFile:p] autorelease]; }
+ (id)dictionaryWithContentsOfURL:(NSURL *)u error:(NSError **)e { return [[[self alloc] initWithContentsOfURL:u error:e] autorelease]; }
+ (id)dictionaryWithContentsOfURL:(NSURL *)u { return [[[self alloc] initWithContentsOfURL:u] autorelease]; }
+ (id)sharedKeySetForKeys:(NSArray *)k { return k; }
- (id)initWithDictionary:(NSDictionary *)d { return [self initWithDictionary:d copyItems:NO]; }
- (id)initWithDictionary:(NSDictionary *)d copyItems:(BOOL)copy {
  NSUInteger n = [d count]; id *l = malloc((n * 2 + 1) * sizeof(id)); [d getObjects:l andKeys:l + n];
  if (copy) for (NSUInteger i = 0; i < n; i++) l[i] = [l[i] copy];
  self = [self initWithObjects:l forKeys:l + n count:n];
  if (copy) for (NSUInteger i = 0; i < n; i++) [l[i] release];
  free(l); return self;
}
- (id)initWithObjects:(NSArray *)o forKeys:(NSArray *)k {
  NSUInteger n = [o count]; if (n != [k count]) _MXERaise(NSInvalidArgumentException, @"*** -[NSDictionary initWithObjects:forKeys:]: count of objects (%lu) differs from count of keys (%lu)", (unsigned long)n, (unsigned long)[k count]);
  id *l = malloc((n * 2 + 1) * sizeof(id)); [o getObjects:l range:NSMakeRange(0, n)]; [k getObjects:l + n range:NSMakeRange(0, n)]; self = [self initWithObjects:l forKeys:l + n count:n]; free(l); return self;
}
FROM_FILE(NSDictionary, initWithDictionary)
@end
@implementation NSDictionary (NSExtendedDictionary)
- (void)getObjects:(id *)o andKeys:(id *)k { NSUInteger i = 0; for (id x in self) { if (k) k[i] = x; if (o) o[i] = [self objectForKey:x]; i++; } }
- (void)getObjects:(id *)o andKeys:(id *)k count:(NSUInteger)n { NSUInteger i = 0; for (id x in self) { if (i >= n) break; if (k) k[i] = x; if (o) o[i] = [self objectForKey:x]; i++; } }
static NSArray *half(NSDictionary *d, BOOL want_keys) { NSUInteger n = [d count]; id *l = malloc((n + 1) * sizeof(id)); [d getObjects:want_keys ? NULL : l andKeys:want_keys ? l : NULL]; NSArray *a = [NSArray arrayWithObjects:l count:n]; free(l); return a; }
- (NSArray *)allKeys { return half(self, YES); }
- (NSArray *)allValues { return half(self, NO); }
- (NSArray *)allKeysForObject:(id)o { NSMutableArray *a = [NSMutableArray array]; for (id k in self) if ([[self objectForKey:k] isEqual:o]) [a addObject:k]; return a; }
- (NSString *)descriptionInStringsFileFormat { NSMutableString *m = [NSMutableString string]; for (id k in self) [m appendFormat:@"\"%@\" = \"%@\";\n", k, [self objectForKey:k]]; return m; }
- (NSString *)descriptionWithLocale:(id)l { return [self descriptionWithLocale:l indent:0]; }
- (NSString *)descriptionWithLocale:(id)l indent:(NSUInteger)n {
  NSArray *k = [self allKeys]; BOOL text = YES; for (id x in k) if (![x isKindOfClass:[NSString class]]) text = NO;
  if (text) k = [k sortedArrayUsingSelector:@selector(compare:)];
  NSMutableString *m = [NSMutableString stringWithString:@"{\n"];
  for (id x in k) [m appendFormat:@"%@%@ = %@%@;\n", space(n + 1), describe(x, l, n + 1), @"", describe([self objectForKey:x], l, n + 1)];
  [m appendFormat:@"%@}", space(n)]; return m;
}
- (BOOL)isEqualToDictionary:(NSDictionary *)d { if ([self count] != [d count]) return NO; for (id k in self) { id a = [self objectForKey:k], b = [d objectForKey:k]; if (a != b && ![a isEqual:b]) return NO; } return YES; }
- (NSEnumerator *)objectEnumerator { return enumerate([self allValues], NO); }
- (NSArray *)objectsForKeys:(NSArray *)k notFoundMarker:(id)m { NSMutableArray *a = [NSMutableArray array]; for (id x in k) { id o = [self objectForKey:x]; [a addObject:o ? o : m]; } return a; }
- (NSArray *)keysSortedByValueUsingSelector:(SEL)s { return [self keysSortedByValueUsingComparator:^NSComparisonResult(id a, id b) { return ((NSComparisonResult (*)(id, SEL, id))objc_msgSend)(a, s, b); }]; }
- (NSArray *)keysSortedByValueUsingComparator:(NSComparator)c { return sorted([self allKeys], ^NSComparisonResult(id a, id b) { return c([self objectForKey:a], [self objectForKey:b]); }); }
- (id)objectForKeyedSubscript:(id)k { return [self objectForKey:k]; }
- (void)enumerateKeysAndObjectsUsingBlock:(void (^)(id, id, BOOL *))b { [self enumerateKeysAndObjectsWithOptions:0 usingBlock:b]; }
- (void)enumerateKeysAndObjectsWithOptions:(NSEnumerationOptions)o usingBlock:(void (^)(id, id, BOOL *))b { CHECK_NIL(b); BOOL stop = NO; for (id k in self) { b(k, [self objectForKey:k], &stop); if (stop) break; } }
- (NSSet *)keysOfEntriesPassingTest:(BOOL (^)(id, id, BOOL *))b { NSMutableSet *s = [NSMutableSet set]; [self enumerateKeysAndObjectsWithOptions:0 usingBlock:^(id k, id o, BOOL *stop) { if (b(k, o, stop)) [s addObject:k]; }]; return s; }
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a { return write_plist(self, p, nil, a); }
- (BOOL)writeToURL:(NSURL *)u atomically:(BOOL)a { return write_plist(self, nil, u, a); }
// What CoreFoundation asks of dictionaries that are not its own
- (BOOL)__getValue:(id *)v forKey:(id)k { id o = [self objectForKey:k]; if (o && v) *v = o; return o != nil; }
- (NSUInteger)countForKey:(id)k { return [self objectForKey:k] != nil; }
- (NSUInteger)countForObject:(id)o { return [[self allKeysForObject:o] count]; }
- (BOOL)containsKey:(id)k { return [self objectForKey:k] != nil; }
- (BOOL)containsObject:(id)o { return [self countForObject:o] != 0; }
- (void)__apply:(void (*)(const void *, const void *, void *))f context:(void *)c { for (id k in self) f(k, [self objectForKey:k], c); }
@end
@implementation NSMutableDictionary
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (Class)classForCoder { return [NSMutableDictionary class]; }
- (void)setObject:(id)o forKey:(id<NSCopying>)k { _MXEAbstract(self, _cmd); }
- (void)removeObjectForKey:(id)k { _MXEAbstract(self, _cmd); }
@end
@implementation NSMutableDictionary (NSExtendedMutableDictionary)
+ (id)dictionaryWithCapacity:(NSUInteger)n { return [[[self alloc] initWithCapacity:n] autorelease]; }
- (void)addEntriesFromDictionary:(NSDictionary *)d { for (id k in d) [self setObject:[d objectForKey:k] forKey:k]; }
- (void)removeAllObjects { [self removeObjectsForKeys:[self allKeys]]; }
- (void)removeObjectsForKeys:(NSArray *)a { for (id k in a) [self removeObjectForKey:k]; }
- (void)setDictionary:(NSDictionary *)d { if (d == self) return; [self removeAllObjects]; [self addEntriesFromDictionary:d]; }
- (void)setObject:(id)o forKeyedSubscript:(id<NSCopying>)k { if (o) [self setObject:o forKey:k]; else [self removeObjectForKey:k]; }
- (void)__addObject:(id)o forKey:(id)k { if (![self objectForKey:k]) [self setObject:o forKey:k]; }
- (void)__setObject:(id)o forKey:(id)k { [self setObject:o forKey:k]; }
- (void)replaceObject:(id)o forKey:(id)k { if ([self objectForKey:k]) [self setObject:o forKey:k]; }
@end

// ---- NSSet

@interface MXEPlaceholderSet : NSMutableSet {
  long _mutable, _unused[2];
}
@end
@implementation NSSet
PLACEHOLDER(NSSet, NSMutableSet, MXEPlaceholderSet)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { NSArray *a = [c _decodeObjectsForKey:@"NS.objects"]; return [self initWithArray:a ? a : [NSArray array]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c _encodeObjects:[self allObjects] forKey:@"NS.objects"]; }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (NSUInteger)count { _MXEAbstract(self, _cmd); }
- (id)member:(id)o { _MXEAbstract(self, _cmd); }
- (NSEnumerator *)objectEnumerator { _MXEAbstract(self, _cmd); }
- (CFTypeID)_cfTypeID { return CFSetGetTypeID(); }
- (Class)classForCoder { return [NSSet class]; }
- (id)copyWithZone:(NSZone *)z { return [[NSSet alloc] initWithSet:self]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableSet alloc] initWithSet:self]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n {
  if (!s->state) { s->state = 1; s->extra[1] = (unsigned long)[self objectEnumerator]; } s->mutationsPtr = &s->extra[0]; s->itemsPtr = b;
  NSUInteger i = 0; for (id k; i < n && (k = [(id)s->extra[1] nextObject]);) b[i++] = k; return i;
}
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSSet class]] && [self isEqualToSet:o]); }
- (NSUInteger)hash { return [self count]; }
- (NSString *)description { return [self descriptionWithLocale:nil]; }
@end
@implementation MXEPlaceholderSet
PLACEHOLDER_OBJECT
- (id)init { return [self initWithObjects:NULL count:0]; }
- (id)initWithCapacity:(NSUInteger)n { return (id)CFSetCreateMutable(DEFAULT, 0, &kCFTypeSetCallBacks); }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n {
  for (NSUInteger i = 0; i < n; i++) if (!o[i]) _MXERaise(NSInvalidArgumentException, @"*** -[__NSPlaceholderSet initWithObjects:count:]: attempt to insert nil object from objects[%lu]", (unsigned long)i);
  if (!_mutable) return (id)CFSetCreate(DEFAULT, (const void **)o, (CFIndex)n, &kCFTypeSetCallBacks);
  CFMutableSetRef s = CFSetCreateMutable(DEFAULT, 0, &kCFTypeSetCallBacks); for (NSUInteger i = 0; i < n; i++) CFSetAddValue(s, o[i]); return (id)s;
}
@end
@implementation __NSCFSet
CF_OBJECT
#define S ((CFMutableSetRef)self)
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (NSUInteger)count { return (NSUInteger)CFSetGetCount(S); }
- (id)member:(id)o { return o ? (id)CFSetGetValue(S, o) : nil; }
- (BOOL)containsObject:(id)o { return o && CFSetContainsValue(S, o); }
- (NSArray *)allObjects { NSUInteger n = [self count]; id *l = malloc((n + 1) * sizeof(id)); CFSetGetValues(S, (const void **)l); NSArray *a = [NSArray arrayWithObjects:l count:n]; free(l); return a; }
- (NSEnumerator *)objectEnumerator { return enumerate([self allObjects], NO); }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n { return _CFSetFastEnumeration(S, s, b, n); }
- (Class)classForCoder { return _CFSetIsMutable(S) ? [NSMutableSet class] : [NSSet class]; }
- (id)copyWithZone:(NSZone *)z { return _CFSetIsMutable(S) ? [super copyWithZone:z] : [self retain]; }
#define MUTABLE_SET if (!_CFSetIsMutable(S)) _MXERaise(NSInvalidArgumentException, @"-[__NSCFSet %s]: mutating method sent to immutable object", sel_getName(_cmd))
- (void)addObject:(id)o { MUTABLE_SET; CHECK_NIL(o); CFSetAddValue(S, o); }
- (void)removeObject:(id)o { MUTABLE_SET; if (o) CFSetRemoveValue(S, o); }
- (void)removeAllObjects { MUTABLE_SET; CFSetRemoveAllValues(S); }
@end
@implementation NSSet (NSExtendedSet)
+ (id)set { return [[[self alloc] init] autorelease]; }
+ (id)setWithObject:(id)o { return [[[self alloc] initWithObjects:&o count:1] autorelease]; }
+ (id)setWithObjects:(const id *)o count:(NSUInteger)n { return [[[self alloc] initWithObjects:o count:n] autorelease]; }
+ (id)setWithObjects:(id)first, ... { COLLECT(first, n, l); id s = [[self alloc] initWithObjects:l count:n]; COLLECTED(l); return [s autorelease]; }
+ (id)setWithSet:(NSSet *)s { return [[[self alloc] initWithSet:s] autorelease]; }
+ (id)setWithArray:(NSArray *)a { return [[[self alloc] initWithArray:a] autorelease]; }
- (id)initWithObjects:(id)first, ... { COLLECT(first, n, l); self = [self initWithObjects:l count:n]; COLLECTED(l); return self; }
- (id)initWithSet:(NSSet *)s { return [self initWithArray:s ? [s allObjects] : nil]; }
- (id)initWithSet:(NSSet *)s copyItems:(BOOL)copy { return [self initWithArray:copy ? [[[NSArray alloc] initWithArray:[s allObjects] copyItems:YES] autorelease] : [s allObjects]]; }
- (id)initWithArray:(NSArray *)a { NSUInteger n = [a count]; id *l = malloc((n + 1) * sizeof(id)); [a getObjects:l range:NSMakeRange(0, n)]; self = [self initWithObjects:l count:n]; free(l); return self; }
- (NSArray *)allObjects { return [[self objectEnumerator] allObjects]; }
- (id)anyObject { for (id o in self) return o; return nil; }
- (BOOL)containsObject:(id)o { return [self member:o] != nil; }
- (NSString *)descriptionWithLocale:(id)l { NSMutableString *m = [NSMutableString stringWithString:@"{(\n"]; NSUInteger i = 0, n = [self count]; for (id o in self) [m appendFormat:@"    %@%@\n", describe(o, l, 1), ++i < n ? @"," : @""]; [m appendString:@")}"]; return m; }
- (BOOL)intersectsSet:(NSSet *)s { for (id o in self) if ([s containsObject:o]) return YES; return NO; }
- (BOOL)isSubsetOfSet:(NSSet *)s { for (id o in self) if (![s containsObject:o]) return NO; return YES; }
- (BOOL)isEqualToSet:(NSSet *)s { return [self count] == [s count] && [self isSubsetOfSet:s]; }
- (void)makeObjectsPerformSelector:(SEL)s { [[self allObjects] makeObjectsPerformSelector:s]; }
- (void)makeObjectsPerformSelector:(SEL)s withObject:(id)a { [[self allObjects] makeObjectsPerformSelector:s withObject:a]; }
- (NSSet *)setByAddingObject:(id)o { NSMutableSet *s = [NSMutableSet setWithSet:self]; [s addObject:o]; return s; }
- (NSSet *)setByAddingObjectsFromSet:(NSSet *)o { NSMutableSet *s = [NSMutableSet setWithSet:self]; [s unionSet:o]; return s; }
- (NSSet *)setByAddingObjectsFromArray:(NSArray *)a { NSMutableSet *s = [NSMutableSet setWithSet:self]; [s addObjectsFromArray:a]; return s; }
- (void)enumerateObjectsUsingBlock:(void (^)(id, BOOL *))b { BOOL stop = NO; for (id o in self) { b(o, &stop); if (stop) break; } }
- (void)enumerateObjectsWithOptions:(NSEnumerationOptions)x usingBlock:(void (^)(id, BOOL *))b { [self enumerateObjectsUsingBlock:b]; }
- (NSSet *)objectsPassingTest:(BOOL (^)(id, BOOL *))b { NSMutableSet *s = [NSMutableSet set]; [self enumerateObjectsUsingBlock:^(id o, BOOL *stop) { if (b(o, stop)) [s addObject:o]; }]; return s; }
- (NSUInteger)countForObject:(id)o { return [self containsObject:o]; }
- (BOOL)__getValue:(id *)v forObj:(id)o { id m = [self member:o]; if (m && v) *v = m; return m != nil; }
- (void)__applyValues:(void (*)(const void *, void *))f context:(void *)c { for (id o in self) f(o, c); }
- (void)getObjects:(id *)l { for (id o in self) *l++ = o; }
@end
@implementation NSMutableSet
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (Class)classForCoder { return [NSMutableSet class]; }
- (void)addObject:(id)o { _MXEAbstract(self, _cmd); }
- (void)removeObject:(id)o { _MXEAbstract(self, _cmd); }
@end
@implementation NSMutableSet (NSExtendedMutableSet)
+ (id)setWithCapacity:(NSUInteger)n { return [[[self alloc] initWithCapacity:n] autorelease]; }
- (void)addObjectsFromArray:(NSArray *)a { for (id o in a) [self addObject:o]; }
- (void)unionSet:(NSSet *)s { if (s != self) for (id o in s) [self addObject:o]; }
- (void)minusSet:(NSSet *)s { for (id o in [s allObjects]) [self removeObject:o]; }
- (void)intersectSet:(NSSet *)s { for (id o in [self allObjects]) if (![s containsObject:o]) [self removeObject:o]; }
- (void)removeAllObjects { for (id o in [self allObjects]) [self removeObject:o]; }
- (void)setSet:(NSSet *)s { if (s == self) return; [self removeAllObjects]; [self unionSet:s]; }
- (void)replaceObject:(id)o { if ([self containsObject:o]) [self setObject:o]; }
- (void)setObject:(id)o { [o retain]; [self removeObject:o]; [self addObject:o]; [o release]; }
@end

@implementation NSCountedSet
- (id)init { if ((self = [super init])) _counts = (NSMutableDictionary *)CFDictionaryCreateMutable(DEFAULT, 0, &kCFTypeDictionaryKeyCallBacks, NULL); return self; }
- (id)initWithObjects:(const id *)o count:(NSUInteger)n { if ((self = [self init])) for (NSUInteger i = 0; i < n; i++) [self addObject:o[i]]; return self; }
- (void)dealloc { if (_counts) CFRelease(_counts); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSCountedSet *s = [[NSCountedSet alloc] init]; for (id o in self) CFDictionarySetValue((CFMutableDictionaryRef)s->_counts, o, (void *)[self countForObject:o]); return s; }
- (id)mutableCopyWithZone:(NSZone *)z { return [self copyWithZone:z]; }
- (NSUInteger)count { return (NSUInteger)CFDictionaryGetCount((CFDictionaryRef)_counts); }
- (NSUInteger)countForObject:(id)o { return o ? (NSUInteger)CFDictionaryGetValue((CFDictionaryRef)_counts, o) : 0; }
- (id)member:(id)o { const void *k; return o && CFDictionaryGetKeyIfPresent((CFDictionaryRef)_counts, o, &k) ? (id)k : nil; }
- (NSEnumerator *)objectEnumerator { NSUInteger n = [self count]; id *l = malloc((n + 1) * sizeof(id)); CFDictionaryGetKeysAndValues((CFDictionaryRef)_counts, (const void **)l, NULL); NSArray *a = [NSArray arrayWithObjects:l count:n]; free(l); return enumerate(a, NO); }
- (void)addObject:(id)o { CHECK_NIL(o); CFDictionarySetValue((CFMutableDictionaryRef)_counts, o, (void *)([self countForObject:o] + 1)); }
- (void)removeObject:(id)o { NSUInteger n = [self countForObject:o]; if (n > 1) CFDictionarySetValue((CFMutableDictionaryRef)_counts, o, (void *)(n - 1)); else if (n) CFDictionaryRemoveValue((CFMutableDictionaryRef)_counts, o); }
@end
