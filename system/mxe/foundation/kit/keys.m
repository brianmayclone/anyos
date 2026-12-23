// Values by their names (key-value coding).
#import "keys.h"
#include "../coding.h"
#include <ctype.h>

NSString *const NSTargetObjectUserInfoKey = @"NSTargetObjectUserInfoKey", *const NSUnknownUserInfoKey = @"NSUnknownUserInfoKey";
NSKeyValueOperator const NSAverageKeyValueOperator = @"avg", NSCountKeyValueOperator = @"count", NSDistinctUnionOfArraysKeyValueOperator = @"distinctUnionOfArrays", NSDistinctUnionOfObjectsKeyValueOperator = @"distinctUnionOfObjects",
    NSDistinctUnionOfSetsKeyValueOperator = @"distinctUnionOfSets", NSMaximumKeyValueOperator = @"max", NSMinimumKeyValueOperator = @"min", NSSumKeyValueOperator = @"sum", NSUnionOfArraysKeyValueOperator = @"unionOfArrays",
    NSUnionOfObjectsKeyValueOperator = @"unionOfObjects", NSUnionOfSetsKeyValueOperator = @"unionOfSets";

SEL _MXEKeySelector(const char *before, NSString *k, const char *after, BOOL capital) {
  const char *s = [k UTF8String]; if (!s || !*s) return NULL;
  size_t n = strlen(before) + strlen(s) + strlen(after) + 1; char small[128], *b = n > sizeof small ? malloc(n) : small;
  snprintf(b, n, "%s%s%s", before, s, after); if (capital) b[strlen(before)] = (char)toupper((unsigned char)b[strlen(before)]);
  SEL r = sel_registerName(b); if (b != small) free(b);
  return r;
}
const char *_MXEPlainType(const char *t) { while (t && *t && strchr("rnNoORVA", *t)) t++; return t ? t : ""; }

// Makes an object from a value in memory.
static id box(const char *t, const void *p) {
  switch (*t) {
#define NUMBER(code, type, Name) case code: return [NSNumber numberWith##Name:*(const type *)p];
    NUMBER('c', char, Char) NUMBER('C', unsigned char, UnsignedChar) NUMBER('s', short, Short) NUMBER('S', unsigned short, UnsignedShort) NUMBER('i', int, Int) NUMBER('I', unsigned, UnsignedInt)
    NUMBER('l', long, Long) NUMBER('L', unsigned long, UnsignedLong) NUMBER('q', long long, LongLong) NUMBER('Q', unsigned long long, UnsignedLongLong) NUMBER('f', float, Float) NUMBER('d', double, Double) NUMBER('B', bool, Bool)
#undef NUMBER
    case '@': case '#': return *(const id *)p;
    default: return [NSValue valueWithBytes:p objCType:t];
  }
}
// Writes the value of an object to memory. Objects are not retained.
static void unbox(const char *t, id v, void *p) {
  switch (*t) {
#define NUMBER(code, type, name) case code: *(type *)p = (type)[v name]; break;
    NUMBER('c', char, charValue) NUMBER('C', unsigned char, unsignedCharValue) NUMBER('s', short, shortValue) NUMBER('S', unsigned short, unsignedShortValue) NUMBER('i', int, intValue) NUMBER('I', unsigned, unsignedIntValue)
    NUMBER('l', long, longLongValue) NUMBER('L', unsigned long, unsignedLongLongValue) NUMBER('q', long long, longLongValue) NUMBER('Q', unsigned long long, unsignedLongLongValue) NUMBER('f', float, floatValue) NUMBER('d', double, doubleValue) NUMBER('B', bool, boolValue)
#undef NUMBER
    case '@': case '#': *(id *)p = v; break;
    default: { NSUInteger n, a; NSGetSizeAndAlignment(t, &n, &a); [v getValue:p size:n]; }
  }
}
static id get(id o, SEL s, Method m) {
  char *full = method_copyReturnType(m); const char *t = _MXEPlainType(full); id r = nil; IMP f = method_getImplementation(m);
  switch (*t) {
#define CALL(code, type) case code: { type v = ((type (*)(id, SEL))f)(o, s); r = box(t, &v); break; }
    CALL('@', id) CALL('#', id) CALL('c', char) CALL('C', unsigned char) CALL('s', short) CALL('S', unsigned short) CALL('i', int) CALL('I', unsigned) CALL('l', long) CALL('L', unsigned long)
    CALL('q', long long) CALL('Q', unsigned long long) CALL('f', float) CALL('d', double) CALL('B', bool)
#undef CALL
    default: {
      NSInvocation *i = [NSInvocation invocationWithMethodSignature:[NSMethodSignature signatureWithObjCTypes:method_getTypeEncoding(m)]]; [i setSelector:s]; [i invokeWithTarget:o];
      NSUInteger n, a; NSGetSizeAndAlignment(t, &n, &a); void *p = calloc(1, MAX(n, 16)); [i getReturnValue:p]; r = box(t, p); free(p);
    }
  }
  free(full); return r;
}
static BOOL returns(Method m) { char t[4] = ""; method_getReturnType(m, t, sizeof t); return *t && *t != 'v' && method_getNumberOfArguments(m) == 2; }
static BOOL is_scalar(const char *t) { return *t != '@' && *t != '#'; }
static Ivar variable(id o, NSString *k) {
  if (![object_getClass(o) accessInstanceVariablesDirectly]) return NULL;
  const char *forms[] = {"_", "_is", "", "is"};
  for (int i = 0; i < 4; i++) { Ivar v = class_getInstanceVariable(object_getClass(o), sel_getName(_MXEKeySelector(forms[i], k, "", i & 1))); if (v) return v; }
  return NULL;
}
static void unknown(id o, NSString *k, NSString *text) {
  NSDictionary *info = [NSDictionary dictionaryWithObjectsAndKeys:o, NSTargetObjectUserInfoKey, k ? k : (id)[NSNull null], NSUnknownUserInfoKey, nil];
  [[NSException exceptionWithName:NSUndefinedKeyException reason:[NSString stringWithFormat:@"[<%s %p> %@]: this class is not key value coding-compliant for the key %@.", object_getClassName(o), o, text, k] userInfo:info] raise];
}
static BOOL split(NSString *p, NSString **first, NSString **rest) { NSRange r = [p rangeOfString:@"."]; if (!r.length) return NO; *first = [p substringToIndex:r.location]; *rest = [p substringFromIndex:r.location + 1]; return YES; }

@implementation NSObject (NSKeyValueCoding)
+ (BOOL)accessInstanceVariablesDirectly { return YES; }
- (id)valueForKey:(NSString *)k {
  Class c = object_getClass(self); const char *forms[] = {"get", "", "is", "_"};
  if (![k length]) return [self valueForUndefinedKey:k];
  for (int i = 0; i < 4; i++) { SEL s = _MXEKeySelector(forms[i], k, "", !(i & 1)); Method m = class_getInstanceMethod(c, s); if (m && returns(m)) return get(self, s, m); }
  SEL count = _MXEKeySelector("countOf", k, "", YES), at = _MXEKeySelector("objectIn", k, "AtIndex:", YES), some = _MXEKeySelector("", k, "AtIndexes:", NO), each = _MXEKeySelector("enumeratorOf", k, "", YES);
  if (class_getInstanceMethod(c, count)) {
    NSUInteger n = ((NSUInteger (*)(id, SEL))objc_msgSend)(self, count);
    if (class_getInstanceMethod(c, at)) { NSMutableArray *a = [NSMutableArray arrayWithCapacity:n]; for (NSUInteger i = 0; i < n; i++) [a addObject:((id (*)(id, SEL, NSUInteger))objc_msgSend)(self, at, i)]; return a; }
    if (class_getInstanceMethod(c, some)) return ((id (*)(id, SEL, id))objc_msgSend)(self, some, [NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, n)]);
    if (class_getInstanceMethod(c, each)) return [NSSet setWithArray:[((id (*)(id, SEL))objc_msgSend)(self, each) allObjects]];
  }
  Ivar v = variable(self, k);
  if (v) { const char *t = _MXEPlainType(ivar_getTypeEncoding(v)); return is_scalar(t) ? box(t, (char *)self + ivar_getOffset(v)) : object_getIvar(self, v); }
  return [self valueForUndefinedKey:k];
}
- (void)setValue:(id)x forKey:(NSString *)k {
  Class c = object_getClass(self); const char *forms[] = {"set", "_set", "setIs"};
  if (![k length]) { [self setValue:x forUndefinedKey:k]; return; }
  for (int i = 0; i < 3; i++) {
    SEL s = _MXEKeySelector(forms[i], k, ":", YES); Method m = class_getInstanceMethod(c, s); if (!m || method_getNumberOfArguments(m) != 3) continue;
    char *full = method_copyArgumentType(m, 2); const char *t = _MXEPlainType(full);
    if (is_scalar(t) && !x) { free(full); [self setNilValueForKey:k]; return; }
    IMP f = method_getImplementation(m);
    switch (*t) {
#define CALL(code, type) case code: { type v; unbox(t, x, &v); ((void (*)(id, SEL, type))f)(self, s, v); break; }
      CALL('@', id) CALL('#', id) CALL('c', char) CALL('C', unsigned char) CALL('s', short) CALL('S', unsigned short) CALL('i', int) CALL('I', unsigned) CALL('l', long) CALL('L', unsigned long)
      CALL('q', long long) CALL('Q', unsigned long long) CALL('f', float) CALL('d', double) CALL('B', bool)
#undef CALL
      default: {
        NSInvocation *i = [NSInvocation invocationWithMethodSignature:[NSMethodSignature signatureWithObjCTypes:method_getTypeEncoding(m)]]; [i setSelector:s];
        NSUInteger n, a; NSGetSizeAndAlignment(t, &n, &a); void *p = calloc(1, MAX(n, 16)); unbox(t, x, p); [i setArgument:p atIndex:2]; free(p); [i invokeWithTarget:self];
      }
    }
    free(full); return;
  }
  Ivar v = variable(self, k); if (!v) { [self setValue:x forUndefinedKey:k]; return; }
  const char *t = _MXEPlainType(ivar_getTypeEncoding(v)); if (is_scalar(t) && !x) { [self setNilValueForKey:k]; return; }
  BOOL tell = [object_getClass(self) automaticallyNotifiesObserversForKey:k]; if (tell) [self willChangeValueForKey:k];
  if (is_scalar(t)) unbox(t, x, (char *)self + ivar_getOffset(v)); else object_setIvarWithStrongDefault(self, v, x);
  if (tell) [self didChangeValueForKey:k];
}
- (id)valueForUndefinedKey:(NSString *)k { unknown(self, k, @"valueForUndefinedKey:"); return nil; }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { unknown(self, k, @"setValue:forUndefinedKey:"); }
- (void)setNilValueForKey:(NSString *)k { _MXERaise(NSInvalidArgumentException, @"[<%s %p> setNilValueForKey]: could not set nil as the value for the key %@.", object_getClassName(self), self, k); }
- (id)valueForKeyPath:(NSString *)p { NSString *a, *b; return split(p, &a, &b) ? [[self valueForKey:a] valueForKeyPath:b] : [self valueForKey:p]; }
- (void)setValue:(id)v forKeyPath:(NSString *)p { NSString *a, *b; if (split(p, &a, &b)) [[self valueForKey:a] setValue:v forKeyPath:b]; else [self setValue:v forKey:p]; }
- (BOOL)validateValue:(id *)v forKey:(NSString *)k error:(NSError **)e { SEL s = _MXEKeySelector("validate", k, ":error:", YES); return s && [self respondsToSelector:s] ? ((BOOL (*)(id, SEL, id *, NSError **))objc_msgSend)(self, s, v, e) : YES; }
- (BOOL)validateValue:(id *)v forKeyPath:(NSString *)p error:(NSError **)e { NSString *a, *b; if (!split(p, &a, &b)) return [self validateValue:v forKey:p error:e]; id o = [self valueForKey:a]; return o ? [o validateValue:v forKeyPath:b error:e] : YES; }
- (NSMutableArray *)mutableArrayValueForKey:(NSString *)k { return [[[MXEKeyArray alloc] initWithObject:self key:k] autorelease]; }
- (NSMutableSet *)mutableSetValueForKey:(NSString *)k { return [[[MXEKeySet alloc] initWithObject:self key:k] autorelease]; }
- (NSMutableArray *)mutableArrayValueForKeyPath:(NSString *)p { NSString *a, *b; return split(p, &a, &b) ? [[self valueForKey:a] mutableArrayValueForKeyPath:b] : [self mutableArrayValueForKey:p]; }
- (NSMutableSet *)mutableSetValueForKeyPath:(NSString *)p { NSString *a, *b; return split(p, &a, &b) ? [[self valueForKey:a] mutableSetValueForKeyPath:b] : [self mutableSetValueForKey:p]; }
- (NSDictionary *)dictionaryWithValuesForKeys:(NSArray *)keys { NSMutableDictionary *d = [NSMutableDictionary dictionary]; for (NSString *k in keys) { id v = [self valueForKey:k]; [d setObject:v ? v : [NSNull null] forKey:k]; } return d; }
- (void)setValuesForKeysWithDictionary:(NSDictionary *)d { for (NSString *k in d) { id v = [d objectForKey:k]; [self setValue:v == [NSNull null] ? nil : v forKey:k]; } }
@end

// ---- Collections: a key stands for that value of every object

static id total(id all, NSString *rest) { id sum = [NSNumber numberWithInt:0]; double d = 0; long long n = 0; BOOL whole = YES; for (id o in all) { id v = rest ? [o valueForKeyPath:rest] : o; if (!v || v == [NSNull null]) continue; d += [v doubleValue]; if (whole && ([v isKindOfClass:[NSNumber class]] ? CFNumberIsFloatType((CFNumberRef)v) || __builtin_add_overflow(n, [v longLongValue], &n) : YES)) whole = NO; } sum = whole ? [NSNumber numberWithLongLong:n] : [NSNumber numberWithDouble:d]; return sum; }
static id operate(id all, NSString *p) {
  NSString *name, *rest = nil; if (!split(p, &name, &rest)) name = p;
  name = [name substringFromIndex:1];
  if ([name isEqualToString:@"count"]) return [NSNumber numberWithUnsignedInteger:[all count]];
  if ([name isEqualToString:@"sum"]) return total(all, rest);
  if ([name isEqualToString:@"avg"]) return [NSNumber numberWithDouble:[all count] ? [total(all, rest) doubleValue] / (double)[all count] : 0];
  if ([name isEqualToString:@"max"] || [name isEqualToString:@"min"]) {
    NSComparisonResult want = [name isEqualToString:@"max"] ? NSOrderedDescending : NSOrderedAscending; id best = nil;
    for (id o in all) { id v = rest ? [o valueForKeyPath:rest] : o; if (v && v != [NSNull null] && (!best || [v compare:best] == want)) best = v; }
    return best;
  }
  BOOL distinct = [name hasPrefix:@"distinctUnion"], arrays = [name hasSuffix:@"OfArrays"] || [name hasSuffix:@"OfSets"];
  if (arrays || [name hasSuffix:@"nionOfObjects"]) {
    NSMutableArray *a = [NSMutableArray array]; NSMutableSet *seen = distinct ? [NSMutableSet set] : nil;
    void (^add)(id) = ^(id o) { id v = rest ? [o valueForKeyPath:rest] : o; if (!v || (seen && [seen containsObject:v])) return; [seen addObject:v]; [a addObject:v]; };
    for (id o in all) if (arrays) { for (id i in o) add(i); } else add(o);
    return [name hasSuffix:@"OfSets"] ? (id)[NSSet setWithArray:a] : a;
  }
  _MXERaise(NSInvalidArgumentException, @"[<%s %p> valueForKeyPath:]: this class does not implement the %@ operation.", object_getClassName(all), all, name);
}
static id each(id all, id into, NSString *k) { for (id o in all) { id v = [o valueForKey:k]; if (v || [into isKindOfClass:[NSArray class]]) [into addObject:v ? v : [NSNull null]]; } return into; }
@implementation NSArray (NSKeyValueCoding)
- (id)valueForKey:(NSString *)k { return [k hasPrefix:@"@"] ? operate(self, k) : each(self, [NSMutableArray arrayWithCapacity:[self count]], k); }
- (id)valueForKeyPath:(NSString *)p { return [p hasPrefix:@"@"] ? operate(self, p) : [super valueForKeyPath:p]; }
- (void)setValue:(id)v forKey:(NSString *)k { for (id o in self) [o setValue:v forKey:k]; }
@end
@implementation NSSet (NSKeyValueCoding)
- (id)valueForKey:(NSString *)k { return [k hasPrefix:@"@"] ? operate(self, k) : each(self, [NSMutableSet set], k); }
- (id)valueForKeyPath:(NSString *)p { return [p hasPrefix:@"@"] ? operate(self, p) : [super valueForKeyPath:p]; }
- (void)setValue:(id)v forKey:(NSString *)k { for (id o in self) [o setValue:v forKey:k]; }
@end
// Stands for a missing value in the results above.
@implementation NSNull (NSKeyValueCoding)
- (id)valueForKey:(NSString *)k { return self; }
@end
@implementation NSDictionary (NSKeyValueCoding)
- (id)valueForKey:(NSString *)k { return [k hasPrefix:@"@"] ? [super valueForKey:[k substringFromIndex:1]] : [self objectForKey:k]; }
@end
@implementation NSMutableDictionary (NSKeyValueCoding)
- (void)setValue:(id)v forKey:(NSString *)k { [self willChangeValueForKey:k]; if (v) [self setObject:v forKey:k]; else [self removeObjectForKey:k]; [self didChangeValueForKey:k]; }
@end
@implementation NSUserDefaults (NSKeyValueCoding)
- (id)valueForKey:(NSString *)k { return [self objectForKey:k]; }
- (void)setValue:(id)v forKey:(NSString *)k { [self setObject:v forKey:k]; }
@end

// ---- Collections of an object that can be changed by their name

@implementation MXEKeyArray
- (id)initWithObject:(id)o key:(NSString *)k {
  if ((self = [super init])) {
    _object = [o retain]; _key = [k copy];
    _insert = _MXEKeySelector("insertObject:in", k, "AtIndex:", YES); _remove = _MXEKeySelector("removeObjectFrom", k, "AtIndex:", YES);
    if (![o respondsToSelector:_insert] || ![o respondsToSelector:_remove]) _insert = _remove = NULL;
  }
  return self;
}
- (void)dealloc { [_object release]; [_key release]; [super dealloc]; }
- (NSArray *)_now { return [_object valueForKey:_key]; }
- (NSUInteger)count { return [[self _now] count]; }
- (id)objectAtIndex:(NSUInteger)i { return [[self _now] objectAtIndex:i]; }
- (void)_change:(NSKeyValueChange)kind at:(NSIndexSet *)i by:(void (^)(NSMutableArray *))b {
  NSMutableArray *a = [[self _now] mutableCopy]; if (!a) a = [[NSMutableArray alloc] init];
  BOOL tell = [object_getClass(_object) automaticallyNotifiesObserversForKey:_key];
  @try {
    b(a); if (tell) [_object willChange:kind valuesAtIndexes:i forKey:_key];
    _MXEQuietly(_object, _key, ^{ [_object setValue:a forKey:_key]; });
    if (tell) [_object didChange:kind valuesAtIndexes:i forKey:_key];
  } @finally { [a release]; }
}
- (void)insertObject:(id)o atIndex:(NSUInteger)i { if (_insert) ((void (*)(id, SEL, id, NSUInteger))objc_msgSend)(_object, _insert, o, i); else [self _change:NSKeyValueChangeInsertion at:[NSIndexSet indexSetWithIndex:i] by:^(NSMutableArray *a) { [a insertObject:o atIndex:i]; }]; }
- (void)removeObjectAtIndex:(NSUInteger)i { if (_remove) ((void (*)(id, SEL, NSUInteger))objc_msgSend)(_object, _remove, i); else [self _change:NSKeyValueChangeRemoval at:[NSIndexSet indexSetWithIndex:i] by:^(NSMutableArray *a) { [a removeObjectAtIndex:i]; }]; }
- (void)addObject:(id)o { [self insertObject:o atIndex:[self count]]; }
- (void)removeLastObject { NSUInteger n = [self count]; if (n) [self removeObjectAtIndex:n - 1]; }
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(id)o { if (_insert) { [self removeObjectAtIndex:i]; [self insertObject:o atIndex:i]; } else [self _change:NSKeyValueChangeReplacement at:[NSIndexSet indexSetWithIndex:i] by:^(NSMutableArray *a) { [a replaceObjectAtIndex:i withObject:o]; }]; }
- (void)insertObjects:(NSArray *)o atIndexes:(NSIndexSet *)i { if (_insert) [super insertObjects:o atIndexes:i]; else [self _change:NSKeyValueChangeInsertion at:i by:^(NSMutableArray *a) { [a insertObjects:o atIndexes:i]; }]; }
- (void)removeObjectsAtIndexes:(NSIndexSet *)i { if (_insert) [super removeObjectsAtIndexes:i]; else [self _change:NSKeyValueChangeRemoval at:i by:^(NSMutableArray *a) { [a removeObjectsAtIndexes:i]; }]; }
- (void)addObjectsFromArray:(NSArray *)o { if ([o count]) [self insertObjects:o atIndexes:[NSIndexSet indexSetWithIndexesInRange:NSMakeRange([self count], [o count])]]; }
- (void)removeAllObjects { NSUInteger n = [self count]; if (n) [self removeObjectsAtIndexes:[NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, n)]]; }
- (void)setArray:(NSArray *)a { [_object setValue:a forKey:_key]; }
@end
@implementation MXEKeySet
- (id)initWithObject:(id)o key:(NSString *)k {
  if ((self = [super init])) {
    _object = [o retain]; _key = [k copy]; _add = _MXEKeySelector("add", k, "Object:", YES); _remove = _MXEKeySelector("remove", k, "Object:", YES);
    if (![o respondsToSelector:_add] || ![o respondsToSelector:_remove]) _add = _remove = NULL;
  }
  return self;
}
- (void)dealloc { [_object release]; [_key release]; [super dealloc]; }
- (NSUInteger)count { return [[_object valueForKey:_key] count]; }
- (id)member:(id)o { return [[_object valueForKey:_key] member:o]; }
- (NSEnumerator *)objectEnumerator { return [[[[_object valueForKey:_key] copy] autorelease] objectEnumerator]; }
- (void)_change:(NSKeyValueSetMutationKind)kind with:(id)o by:(void (^)(NSMutableSet *))b {
  NSMutableSet *s = [[_object valueForKey:_key] mutableCopy], *with = [NSSet setWithObject:o]; if (!s) s = [[NSMutableSet alloc] init];
  BOOL tell = [object_getClass(_object) automaticallyNotifiesObserversForKey:_key];
  @try {
    b(s); if (tell) [_object willChangeValueForKey:_key withSetMutation:kind usingObjects:with];
    _MXEQuietly(_object, _key, ^{ [_object setValue:s forKey:_key]; });
    if (tell) [_object didChangeValueForKey:_key withSetMutation:kind usingObjects:with];
  } @finally { [s release]; }
}
- (void)addObject:(id)o { CHECK_NIL(o); if (_add) ((void (*)(id, SEL, id))objc_msgSend)(_object, _add, o); else [self _change:NSKeyValueUnionSetMutation with:o by:^(NSMutableSet *s) { [s addObject:o]; }]; }
- (void)removeObject:(id)o { CHECK_NIL(o); if (_remove) ((void (*)(id, SEL, id))objc_msgSend)(_object, _remove, o); else [self _change:NSKeyValueMinusSetMutation with:o by:^(NSMutableSet *s) { [s removeObject:o]; }]; }
@end

// ---- NSSortDescriptor

@implementation NSSortDescriptor
+ (id)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a { return [[[self alloc] initWithKey:k ascending:a] autorelease]; }
+ (id)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a selector:(SEL)s { return [[[self alloc] initWithKey:k ascending:a selector:s] autorelease]; }
+ (id)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a comparator:(NSComparator)c { return [[[self alloc] initWithKey:k ascending:a comparator:c] autorelease]; }
- (id)initWithKey:(NSString *)k ascending:(BOOL)a { return [self initWithKey:k ascending:a selector:@selector(compare:)]; }
- (id)initWithKey:(NSString *)k ascending:(BOOL)a selector:(SEL)s { if ((self = [super init])) { _key = [k copy]; _ascending = a; _selector = s; } return self; }
- (id)initWithKey:(NSString *)k ascending:(BOOL)a comparator:(NSComparator)c { if ((self = [super init])) { _key = [k copy]; _ascending = a; _comparator = [c copy]; } return self; }
- (void)dealloc { [_key release]; [_comparator release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSString *)key { return _key; }
- (BOOL)ascending { return _ascending; }
- (SEL)selector { return _selector; }
- (NSComparator)comparator { if (_comparator) return _comparator; SEL s = _selector; return [[^NSComparisonResult(id a, id b) { return ((NSComparisonResult (*)(id, SEL, id))objc_msgSend)(a, s, b); } copy] autorelease]; }
- (id)reversedSortDescriptor { return _comparator ? [[[[self class] alloc] initWithKey:_key ascending:!_ascending comparator:_comparator] autorelease] : [[[[self class] alloc] initWithKey:_key ascending:!_ascending selector:_selector] autorelease]; }
- (NSComparisonResult)compareObject:(id)a toObject:(id)b {
  if (_key) { a = [a valueForKeyPath:_key]; b = [b valueForKeyPath:_key]; }
  if (a == [NSNull null]) a = nil;
  if (b == [NSNull null]) b = nil;
  // Missing values come first.
  NSComparisonResult r = !a || !b ? (a ? NSOrderedDescending : b ? NSOrderedAscending : NSOrderedSame) : _comparator ? _comparator(a, b) : ((NSComparisonResult (*)(id, SEL, id))objc_msgSend)(a, _selector, b);
  return _ascending ? r : -r;
}
- (BOOL)isEqual:(id)o { if (o == self) return YES; if (![o isKindOfClass:[NSSortDescriptor class]]) return NO; NSSortDescriptor *d = o; return (d->_key == _key || [d->_key isEqual:_key]) && d->_ascending == _ascending && d->_selector == _selector && d->_comparator == _comparator; }
- (NSUInteger)hash { return [_key hash] + _ascending; }
- (NSString *)description { return [NSString stringWithFormat:@"(%@, %@, %@)", _key, _ascending ? @"ascending" : @"descending", _comparator ? @"block" : NSStringFromSelector(_selector)]; }
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c { if (_comparator) _MXERaise(NSInvalidArgumentException, @"A sort descriptor with a block cannot be archived"); [c encodeObject:_key forKey:@"NSKey"]; [c encodeBool:_ascending forKey:@"NSAscending"]; [c encodeObject:NSStringFromSelector(_selector) forKey:@"NSSelector"]; }
- (id)initWithCoder:(NSCoder *)c { NSString *s = DECODE(c, NSString, @"NSSelector"); return [self initWithKey:DECODE(c, NSString, @"NSKey") ascending:[c decodeBoolForKey:@"NSAscending"] selector:s ? NSSelectorFromString(s) : @selector(compare:)]; }
@end
static NSComparator by(NSArray *d) { return [[^NSComparisonResult(id a, id b) { for (NSSortDescriptor *s in d) { NSComparisonResult r = [s compareObject:a toObject:b]; if (r) return r; } return NSOrderedSame; } copy] autorelease]; }
@implementation NSArray (NSSortDescriptorSorting)
- (NSArray *)sortedArrayUsingDescriptors:(NSArray *)d { return [self sortedArrayUsingComparator:by(d)]; }
@end
@implementation NSMutableArray (NSSortDescriptorSorting)
- (void)sortUsingDescriptors:(NSArray *)d { [self sortUsingComparator:by(d)]; }
@end
@implementation NSSet (NSSortDescriptorSorting)
- (NSArray *)sortedArrayUsingDescriptors:(NSArray *)d { return [[self allObjects] sortedArrayUsingComparator:by(d)]; }
@end
