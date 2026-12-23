// Property lists, NSCoder and keyed archives. An archive is a property list:
// `$objects` holds every object once, and references are numbers into it.
#import "../private.h"
#import "../coding.h"

typedef CFKeyedArchiverUIDRef UID;

NSString *const NSInvalidArchiveOperationException = @"NSInvalidArchiveOperationException", *const NSInvalidUnarchiveOperationException = @"NSInvalidUnarchiveOperationException", *const NSKeyedArchiveRootObjectKey = @"root";
static NSError *corrupt(NSInteger code, NSString *f, ...) { COLLECT_FORMAT(f, text); return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:[NSDictionary dictionaryWithObject:text forKey:NSDebugDescriptionErrorKey]]; }

@implementation NSPropertyListSerialization
+ (BOOL)propertyList:(id)o isValidForFormat:(NSPropertyListFormat)f { return o && CFPropertyListIsValid((CFPropertyListRef)o, (CFPropertyListFormat)f); }
+ (NSData *)dataWithPropertyList:(id)o format:(NSPropertyListFormat)f options:(NSPropertyListWriteOptions)w error:(NSError **)e { CHECK_NIL(o); CFErrorRef x = NULL; NSData *d = [(id)CFPropertyListCreateData(DEFAULT, (CFPropertyListRef)o, (CFPropertyListFormat)f, w, &x) autorelease]; [(id)x autorelease]; if (!d && e) *e = (id)x; return d; }
+ (id)propertyListWithData:(NSData *)d options:(NSPropertyListReadOptions)r format:(NSPropertyListFormat *)f error:(NSError **)e {
  if (!d) { if (e) *e = corrupt(3840, @"No data"); return nil; }
  CFErrorRef x = NULL; CFPropertyListFormat was = 0; id o = [(id)CFPropertyListCreateWithData(DEFAULT, (CFDataRef)d, r, &was, &x) autorelease]; [(id)x autorelease]; if (f) *f = (NSPropertyListFormat)was; if (!o && e) *e = (id)x; return o;
}
+ (NSData *)dataFromPropertyList:(id)o format:(NSPropertyListFormat)f errorDescription:(NSString **)s { NSError *e = nil; NSData *d = [self dataWithPropertyList:o format:f options:0 error:&e]; if (s) *s = d ? nil : [[e description] copy]; return d; }
+ (id)propertyListFromData:(NSData *)d mutabilityOption:(NSPropertyListMutabilityOptions)r format:(NSPropertyListFormat *)f errorDescription:(NSString **)s { NSError *e = nil; id o = [self propertyListWithData:d options:r format:f error:&e]; if (s) *s = o ? nil : [[e description] copy]; return o; }
@end

// ---- NSCoder: everything rests on a few methods of the subclasses.

@implementation NSCoder
- (void)encodeValueOfObjCType:(const char *)t at:(const void *)p { _MXEAbstract(self, _cmd); }
- (void)decodeValueOfObjCType:(const char *)t at:(void *)p size:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (void)decodeValueOfObjCType:(const char *)t at:(void *)p { NSUInteger n = 0; NSGetSizeAndAlignment(t, &n, NULL); [self decodeValueOfObjCType:t at:p size:n]; }
- (void)encodeDataObject:(NSData *)d { [self encodeObject:d]; }
- (NSData *)decodeDataObject { return [self decodeObject]; }
- (NSInteger)versionForClassName:(NSString *)n { return NSNotFound; }
- (unsigned)systemVersion { return 2000; }
- (void)encodeObject:(id)o { [self encodeValueOfObjCType:"@" at:&o]; }
- (void)encodeRootObject:(id)o { [self encodeObject:o]; }
- (void)encodeConditionalObject:(id)o { [self encodeObject:o]; }
- (id)decodeObject { id o = nil; [self decodeValueOfObjCType:"@" at:&o size:sizeof o]; return [o autorelease]; }
- (BOOL)allowsKeyedCoding { return NO; }
- (BOOL)requiresSecureCoding { return NO; }
- (NSSet *)allowedClasses { return nil; }
- (NSDecodingFailurePolicy)decodingFailurePolicy { return NSDecodingFailurePolicyRaiseException; }
- (NSError *)error { return nil; }
- (void)failWithError:(NSError *)e { _MXERaise(NSInvalidUnarchiveOperationException, @"%@", [[e userInfo] objectForKey:NSDebugDescriptionErrorKey] ? [[e userInfo] objectForKey:NSDebugDescriptionErrorKey] : [e localizedDescription]); }
- (void)encodeObject:(id)o forKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (void)encodeConditionalObject:(id)o forKey:(NSString *)k { [self encodeObject:o forKey:k]; }
- (void)_plain:(id)v forKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (id)_plainForKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (void)_encodeObjects:(id<NSFastEnumeration>)a forKey:(NSString *)k { NSMutableArray *m = [NSMutableArray array]; for (id o in a) [m addObject:o]; [self encodeObject:m forKey:k]; }
- (NSArray *)_decodeObjectsForKey:(NSString *)k { return [self decodeObjectForKey:k]; }
- (void)encodeBool:(BOOL)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithBool:v] forKey:k]; }
- (void)encodeInt:(int)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithInt:v] forKey:k]; }
- (void)encodeInt32:(int32_t)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithInt:v] forKey:k]; }
- (void)encodeInt64:(int64_t)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithLongLong:v] forKey:k]; }
- (void)encodeInteger:(NSInteger)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithInteger:v] forKey:k]; }
- (void)encodeFloat:(float)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithFloat:v] forKey:k]; }
- (void)encodeDouble:(double)v forKey:(NSString *)k { [self _plain:[NSNumber numberWithDouble:v] forKey:k]; }
- (void)encodeBytes:(const uint8_t *)b length:(NSUInteger)n forKey:(NSString *)k { [self _plain:[NSData dataWithBytes:b length:n] forKey:k]; }
- (void)encodePoint:(NSPoint)p forKey:(NSString *)k { [self encodeObject:[NSString stringWithFormat:@"{%.17g, %.17g}", p.x, p.y] forKey:k]; }
- (void)encodeSize:(NSSize)s forKey:(NSString *)k { [self encodeObject:[NSString stringWithFormat:@"{%.17g, %.17g}", s.width, s.height] forKey:k]; }
- (void)encodeRect:(NSRect)r forKey:(NSString *)k { [self encodeObject:[NSString stringWithFormat:@"{{%.17g, %.17g}, {%.17g, %.17g}}", r.origin.x, r.origin.y, r.size.width, r.size.height] forKey:k]; }
- (BOOL)containsValueForKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (id)decodeObjectForKey:(NSString *)k { _MXEAbstract(self, _cmd); }
- (id)decodeTopLevelObjectForKey:(NSString *)k error:(NSError **)e { @try { id o = [self decodeObjectForKey:k]; if (!o && e) *e = [self error]; return o; } @catch (NSException *x) { if (e) *e = corrupt(NSCoderReadCorruptError, @"%@", [x reason]); return nil; } }
- (id)decodeObjectOfClass:(Class)c forKey:(NSString *)k { return [self decodeObjectOfClasses:c ? [NSSet setWithObject:c] : nil forKey:k]; }
- (id)decodeObjectOfClasses:(NSSet *)c forKey:(NSString *)k { return [self decodeObjectForKey:k]; }
- (NSArray *)decodeArrayOfObjectsOfClass:(Class)c forKey:(NSString *)k { return [self decodeObjectOfClasses:[NSSet setWithObjects:[NSArray class], c, nil] forKey:k]; }
- (NSDictionary *)decodeDictionaryWithKeysOfClass:(Class)a objectsOfClass:(Class)b forKey:(NSString *)k { return [self decodeObjectOfClasses:[NSSet setWithObjects:[NSDictionary class], a, b, nil] forKey:k]; }
- (id)decodePropertyListForKey:(NSString *)k { return [self decodeObjectOfClasses:[NSSet setWithObjects:[NSArray class], [NSDictionary class], [NSString class], [NSNumber class], [NSData class], [NSDate class], nil] forKey:k]; }
- (NSNumber *)_numberForKey:(NSString *)k { id v = [self _plainForKey:k]; if (v && ![v isKindOfClass:[NSNumber class]]) { [self failWithError:corrupt(NSCoderReadCorruptError, @"The value for key (%@) is not a number", k)]; return nil; } return v; }
- (BOOL)decodeBoolForKey:(NSString *)k { return [[self _numberForKey:k] boolValue]; }
- (int64_t)decodeInt64ForKey:(NSString *)k { return [[self _numberForKey:k] longLongValue]; }
- (NSInteger)decodeIntegerForKey:(NSString *)k { return [self decodeInt64ForKey:k]; }
- (int)decodeIntForKey:(NSString *)k { int64_t v = [self decodeInt64ForKey:k]; if (v != (int)v) { [self failWithError:corrupt(NSCoderReadCorruptError, @"The value %lld for key (%@) does not fit", (long long)v, k)]; return 0; } return (int)v; }
- (int32_t)decodeInt32ForKey:(NSString *)k { return [self decodeIntForKey:k]; }
- (float)decodeFloatForKey:(NSString *)k { return [[self _numberForKey:k] floatValue]; }
- (double)decodeDoubleForKey:(NSString *)k { return [[self _numberForKey:k] doubleValue]; }
- (const uint8_t *)decodeBytesForKey:(NSString *)k returnedLength:(NSUInteger *)n { if (n) *n = 0; id d = [self _plainForKey:k]; if (!d) return NULL; if (![d isKindOfClass:[NSData class]]) { [self failWithError:corrupt(NSCoderReadCorruptError, @"The value for key (%@) is not data", k)]; return NULL; } if (n) *n = [d length]; return [d bytes]; }
// Points and rectangles are texts like `{1, 2}`.
- (void)_decode:(double *)v count:(int)n forKey:(NSString *)k {
  NSString *s = [self decodeObjectOfClass:[NSString class] forKey:k]; const char *p = [s isKindOfClass:[NSString class]] ? [s UTF8String] : NULL;
  for (int i = 0; i < n; i++) { v[i] = 0; if (!p) continue; while (*p && strchr("{}, ", *p)) p++; char *end; v[i] = strtod(p, &end); p = end; }
}
- (NSPoint)decodePointForKey:(NSString *)k { double v[2]; [self _decode:v count:2 forKey:k]; return NSMakePoint(v[0], v[1]); }
- (NSSize)decodeSizeForKey:(NSString *)k { double v[2]; [self _decode:v count:2 forKey:k]; return NSMakeSize(v[0], v[1]); }
- (NSRect)decodeRectForKey:(NSString *)k { double v[4]; [self _decode:v count:4 forKey:k]; return NSMakeRect(v[0], v[1], v[2], v[3]); }
@end

@implementation NSObject (NSKeyedCoding)
- (id)replacementObjectForKeyedArchiver:(NSKeyedArchiver *)a { return [self replacementObjectForCoder:a]; }
+ (NSArray *)classFallbacksForKeyedArchiver { return nil; }
+ (Class)classForKeyedUnarchiver { return self; }
@end

// What an object writes or reads: its values, and a counter for those without
// a key.
PRIVATE @interface MXERecord : NSObject { @public id _values; NSUInteger _next; }
@end
@implementation MXERecord
- (void)dealloc { [_values release]; [super dealloc]; }
@end
static MXERecord *record(id values) { MXERecord *r = [[[MXERecord alloc] init] autorelease]; r->_values = [values retain]; return r; }
static NSString *next_key(NSArray *stack) { MXERecord *r = [stack lastObject]; return [NSString stringWithFormat:@"$%lu", (unsigned long)r->_next++]; }
// Keys of a program that begin with `$` get a second one.
static NSString *own_key(id self, SEL _cmd, NSString *k) { CHECK_NIL(k); return [k hasPrefix:@"$"] ? [@"$" stringByAppendingString:k] : k; }
static char kind(const char *t) { while (*t && strchr("rnNoORV", *t)) t++; return *t; }

static NSMutableDictionary *written_names, *read_classes;
@implementation NSKeyedArchiver
+ (void)initialize { if (self == [NSKeyedArchiver class]) written_names = [[NSMutableDictionary alloc] init]; }
- (id)initRequiringSecureCoding:(BOOL)s {
  if (!(self = [super init])) return nil;
  _secure = s; _format = NSPropertyListBinaryFormat_v1_0; _objects = [[NSMutableArray alloc] initWithObjects:@"$null", nil]; _top = [[NSMutableDictionary alloc] init]; _classes = [[NSMutableDictionary alloc] init]; _names = [[NSMutableDictionary alloc] init]; _strings = [[NSMutableDictionary alloc] init]; _kept = [[NSMutableArray alloc] init];
  _stack = [[NSMutableArray alloc] initWithObjects:record(_top), nil]; _known = CFDictionaryCreateMutable(NULL, 0, NULL, NULL); _later = CFDictionaryCreateMutable(NULL, 0, NULL, &kCFTypeDictionaryValueCallBacks); return self;
}
- (id)init { return [self initRequiringSecureCoding:NO]; }
- (id)initForWritingWithMutableData:(NSMutableData *)d { if ((self = [self initRequiringSecureCoding:NO])) _target = [d retain]; return self; }
- (void)dealloc { [_objects release]; [_top release]; [_classes release]; [_names release]; [_strings release]; [_kept release]; [_stack release]; [_target release]; [_done release]; if (_known) CFRelease(_known); if (_later) CFRelease(_later); [super dealloc]; }
+ (NSData *)archivedDataWithRootObject:(id)o requiringSecureCoding:(BOOL)s error:(NSError **)e {
  NSKeyedArchiver *a = [[[self alloc] initRequiringSecureCoding:s] autorelease];
  @try { [a encodeObject:o forKey:NSKeyedArchiveRootObjectKey]; return [a encodedData]; } @catch (NSException *x) { if (e) *e = corrupt(NSCoderInvalidValueError, @"%@", [x reason]); return nil; }
}
+ (NSData *)archivedDataWithRootObject:(id)o { NSKeyedArchiver *a = [[[self alloc] init] autorelease]; [a encodeObject:o forKey:NSKeyedArchiveRootObjectKey]; return [a encodedData]; }
+ (BOOL)archiveRootObject:(id)o toFile:(NSString *)p { return [[self archivedDataWithRootObject:o] writeToFile:p atomically:YES]; }
- (BOOL)allowsKeyedCoding { return YES; }
- (BOOL)requiresSecureCoding { return _secure; }
- (void)setRequiresSecureCoding:(BOOL)s { _secure = s; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (NSPropertyListFormat)outputFormat { return _format; }
- (void)setOutputFormat:(NSPropertyListFormat)f { if (f != NSPropertyListXMLFormat_v1_0 && f != NSPropertyListBinaryFormat_v1_0) _MXERaise(NSInvalidArgumentException, @"Unknown format %lu", (unsigned long)f); _format = f; }
+ (void)setClassName:(NSString *)n forClass:(Class)c { @synchronized(written_names) { if (n) [written_names setObject:n forKey:NSStringFromClass(c)]; else [written_names removeObjectForKey:NSStringFromClass(c)]; } }
+ (NSString *)classNameForClass:(Class)c { @synchronized(written_names) { return [[[written_names objectForKey:NSStringFromClass(c)] retain] autorelease]; } }
- (void)setClassName:(NSString *)n forClass:(Class)c { if (n) [_names setObject:n forKey:NSStringFromClass(c)]; else [_names removeObjectForKey:NSStringFromClass(c)]; }
- (NSString *)classNameForClass:(Class)c { return [_names objectForKey:NSStringFromClass(c)]; }
static id uid(NSUInteger n) { if (n > UINT32_MAX) _MXERaise(NSInvalidArchiveOperationException, @"Too many objects"); return [(id)_CFKeyedArchiverUIDCreate(NULL, (uint32_t)n) autorelease]; }
- (void)_check { if (_done) _MXERaise(NSInvalidArchiveOperationException, @"*** The archive is already finished"); }
- (id)_class:(Class)c {
  NSString *n = [self classNameForClass:c]; if (!n) n = [[self class] classNameForClass:c]; if (!n) n = NSStringFromClass(c);
  id u = [_classes objectForKey:n]; if (u) return u;
  NSMutableArray *all = [NSMutableArray arrayWithObject:n]; for (Class s = [c superclass]; s; s = [s superclass]) [all addObject:NSStringFromClass(s)];
  NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObjectsAndKeys:n, @"$classname", all, @"$classes", nil]; NSArray *hints = [c classFallbacksForKeyedArchiver]; if ([hints count]) [d setObject:hints forKey:@"$classhints"];
  u = uid([_objects count]); [_objects addObject:d]; [_classes setObject:u forKey:n]; return u;
}
- (id)_reference:(id)o {
  if (!o) return uid(0);
  const void *n; if (CFDictionaryGetValueIfPresent(_known, o, &n)) return uid((NSUInteger)n);
  id was = o; if ([_delegate respondsToSelector:@selector(archiver:willEncodeObject:)]) o = [_delegate archiver:self willEncodeObject:o];
  o = [o replacementObjectForKeyedArchiver:self]; if (!o) return uid(0);
  // The table knows objects by their address, so they must stay.
  [_kept addObject:was]; if (o != was) { [_kept addObject:o]; if (CFDictionaryGetValueIfPresent(_known, o, &n)) { CFDictionarySetValue(_known, was, n); return uid((NSUInteger)n); } }
  Class c = [o classForKeyedArchiver]; BOOL text = c == [NSString class]; NSUInteger at = [_objects count];
  if (text) { id same = [_strings objectForKey:o]; if (same) return same; [_strings setObject:uid(at) forKey:o]; }
  CFDictionarySetValue(_known, was, (void *)at); CFDictionarySetValue(_known, o, (void *)at);
  if (text || c == [NSNumber class] || c == [NSData class]) [_objects addObject:[[o copy] autorelease]];
  else {
    if (![o respondsToSelector:@selector(encodeWithCoder:)]) _MXERaise(NSInvalidArgumentException, @"-[%@ encodeWithCoder:]: unrecognized selector sent to instance %p", [o class], o);
    if (_secure && !([c respondsToSelector:@selector(supportsSecureCoding)] && [c supportsSecureCoding])) _MXERaise(NSInvalidArchiveOperationException, @"This decoder will only decode classes that adopt NSSecureCoding. Class '%@' does not adopt it.", c);
    NSMutableDictionary *d = [NSMutableDictionary dictionary]; [_objects addObject:d]; [_stack addObject:record(d)]; @try { [o encodeWithCoder:self]; } @finally { [_stack removeLastObject]; } [d setObject:[self _class:c] forKey:@"$class"];
  }
  id u = uid(at); NSArray *wait = (id)CFDictionaryGetValue(_later, was); for (NSArray *w in wait) [[w objectAtIndex:0] setObject:u forKey:[w objectAtIndex:1]]; CFDictionaryRemoveValue(_later, was);
  if ([_delegate respondsToSelector:@selector(archiver:didEncodeObject:)]) [_delegate archiver:self didEncodeObject:o];
  return u;
}
- (void)_put:(id)v key:(NSString *)k { [((MXERecord *)[_stack lastObject])->_values setObject:v forKey:k]; }
- (void)_plain:(id)v forKey:(NSString *)k { [self _check]; [self _put:v key:own_key(self, _cmd, k)]; }
- (void)encodeObject:(id)o forKey:(NSString *)k { [self _check]; k = own_key(self, _cmd, k); [self _put:[self _reference:o] key:k]; }
- (void)_conditional:(id)o key:(NSString *)k {
  const void *n; if (!o || CFDictionaryGetValueIfPresent(_known, o, &n)) { [self _put:[self _reference:o] key:k]; return; }
  // Nothing, until somebody else writes the object.
  [self _put:uid(0) key:k]; NSMutableArray *a = (id)CFDictionaryGetValue(_later, o); if (!a) { a = [NSMutableArray array]; CFDictionarySetValue(_later, o, a); [_kept addObject:o]; } [a addObject:[NSArray arrayWithObjects:((MXERecord *)[_stack lastObject])->_values, k, nil]];
}
- (void)encodeConditionalObject:(id)o forKey:(NSString *)k { [self _check]; [self _conditional:o key:own_key(self, _cmd, k)]; }
- (void)encodeConditionalObject:(id)o { [self _check]; [self _conditional:o key:next_key(_stack)]; }
- (void)encodeObject:(id)o { [self _check]; NSString *k = next_key(_stack); [self _put:[self _reference:o] key:k]; }
- (void)_encodeObjects:(id<NSFastEnumeration>)a forKey:(NSString *)k { [self _check]; NSMutableArray *m = [NSMutableArray array]; for (id o in a) [m addObject:[self _reference:o]]; [self _put:m key:k]; }
- (void)encodeValueOfObjCType:(const char *)t at:(const void *)p {
  id v = nil;
  switch (kind(t)) {
    case '@': [self encodeObject:*(id *)p]; return;
    case '#': [self encodeObject:*(Class *)p ? NSStringFromClass(*(Class *)p) : nil]; return;
    case ':': [self encodeObject:*(SEL *)p ? NSStringFromSelector(*(SEL *)p) : nil]; return;
    case '*': [self encodeObject:*(char **)p ? [NSString stringWithUTF8String:*(char **)p] : nil]; return;
    case 'c': v = [NSNumber numberWithChar:*(char *)p]; break; case 'C': v = [NSNumber numberWithUnsignedChar:*(unsigned char *)p]; break; case 'B': v = [NSNumber numberWithBool:*(bool *)p]; break;
    case 's': v = [NSNumber numberWithShort:*(short *)p]; break; case 'S': v = [NSNumber numberWithUnsignedShort:*(unsigned short *)p]; break; case 'i': v = [NSNumber numberWithInt:*(int *)p]; break; case 'I': v = [NSNumber numberWithUnsignedInt:*(unsigned *)p]; break;
    case 'l': case 'q': v = [NSNumber numberWithLongLong:*(long long *)p]; break; case 'L': case 'Q': v = [NSNumber numberWithUnsignedLongLong:*(unsigned long long *)p]; break;
    case 'f': v = [NSNumber numberWithFloat:*(float *)p]; break; case 'd': v = [NSNumber numberWithDouble:*(double *)p]; break;
    default: _MXERaise(NSInvalidArgumentException, @"*** -[NSKeyedArchiver encodeValueOfObjCType:at:]: this archiver cannot encode values of type '%s'", t);
  }
  [self _check]; [self _put:v key:next_key(_stack)];
}
- (void)finishEncoding {
  if (_done) return;
  if ([_delegate respondsToSelector:@selector(archiverWillFinish:)]) [_delegate archiverWillFinish:self];
  NSDictionary *all = [NSDictionary dictionaryWithObjectsAndKeys:NSStringFromClass([self class]), @"$archiver", [NSNumber numberWithInt:100000], @"$version", _top, @"$top", _objects, @"$objects", nil];
  CFErrorRef e = NULL; _done = (NSData *)CFPropertyListCreateData(DEFAULT, (CFPropertyListRef)all, (CFPropertyListFormat)_format, 0, &e); [(id)e autorelease];
  if (!_done) _MXERaise(NSInvalidArchiveOperationException, @"The archive cannot be written: %@", (id)e);
  [_target setData:_done]; if ([_delegate respondsToSelector:@selector(archiverDidFinish:)]) [_delegate archiverDidFinish:self];
}
- (NSData *)encodedData { [self finishEncoding]; return _done; }
@end

@implementation NSKeyedUnarchiver
+ (void)initialize { if (self == [NSKeyedUnarchiver class]) read_classes = [[NSMutableDictionary alloc] init]; }
- (id)initForReadingFromData:(NSData *)d error:(NSError **)e {
  if (!(self = [super init])) return nil;
  NSError *why = nil; id all = [NSPropertyListSerialization propertyListWithData:d options:0 format:NULL error:&why]; id top = nil, objects = nil;
  if ([all isKindOfClass:[NSDictionary class]]) { top = [all objectForKey:@"$top"]; objects = [all objectForKey:@"$objects"]; }
  if (![top isKindOfClass:[NSDictionary class]] || ![objects isKindOfClass:[NSArray class]]) { if (e) *e = why ? why : corrupt(NSCoderReadCorruptError, @"The data is not a keyed archive"); [self release]; return nil; }
  _objects = [objects retain]; _stack = [[NSMutableArray alloc] initWithObjects:record(top), nil]; _read = [[NSMutableDictionary alloc] init]; _names = [[NSMutableDictionary alloc] init]; _secure = YES; _policy = NSDecodingFailurePolicySetErrorAndReturn; return self;
}
- (id)initForReadingWithData:(NSData *)d { NSError *e = nil; if (!(self = [self initForReadingFromData:d error:&e])) _MXERaise(NSInvalidArgumentException, @"*** -[NSKeyedUnarchiver initForReadingWithData:]: incomprehensible archive"); _secure = NO; _policy = NSDecodingFailurePolicyRaiseException; return self; }
- (id)init { return [self initForReadingWithData:nil]; }
- (void)dealloc { [_objects release]; [_stack release]; [_read release]; [_names release]; [_allowed release]; [_error release]; [super dealloc]; }
+ (id)unarchivedObjectOfClasses:(NSSet *)c fromData:(NSData *)d error:(NSError **)e {
  NSKeyedUnarchiver *u = [[[self alloc] initForReadingFromData:d error:e] autorelease]; if (!u) return nil;
  id o = nil; NSError *why = nil; @try { o = [u decodeObjectOfClasses:c forKey:NSKeyedArchiveRootObjectKey]; why = [u error]; if (!o && !why) why = corrupt(NSCoderValueNotFoundError, @"The archive has no root object"); } @catch (NSException *x) { why = corrupt(NSCoderReadCorruptError, @"%@", [x reason]); }
  if (why) { if (e) *e = why; return nil; }
  [u finishDecoding]; return o;
}
+ (id)unarchivedObjectOfClass:(Class)c fromData:(NSData *)d error:(NSError **)e { return [self unarchivedObjectOfClasses:[NSSet setWithObject:c] fromData:d error:e]; }
+ (NSArray *)unarchivedArrayOfObjectsOfClass:(Class)c fromData:(NSData *)d error:(NSError **)e { return [self unarchivedObjectOfClasses:[NSSet setWithObjects:[NSArray class], c, nil] fromData:d error:e]; }
+ (id)unarchiveObjectWithData:(NSData *)d { if (!d) return nil; NSKeyedUnarchiver *u = [[[self alloc] initForReadingWithData:d] autorelease]; id o = [u decodeObjectForKey:NSKeyedArchiveRootObjectKey]; [u finishDecoding]; return o; }
+ (id)unarchiveObjectWithFile:(NSString *)p { return [self unarchiveObjectWithData:[NSData dataWithContentsOfFile:p]]; }
+ (id)unarchiveTopLevelObjectWithData:(NSData *)d error:(NSError **)e { @try { return [self unarchiveObjectWithData:d]; } @catch (NSException *x) { if (e) *e = corrupt(NSCoderReadCorruptError, @"%@", [x reason]); return nil; } }
- (BOOL)allowsKeyedCoding { return YES; }
- (BOOL)requiresSecureCoding { return _secure; }
- (void)setRequiresSecureCoding:(BOOL)s { _secure = s; }
- (NSSet *)allowedClasses { return _allowed; }
- (NSDecodingFailurePolicy)decodingFailurePolicy { return _policy; }
- (void)setDecodingFailurePolicy:(NSDecodingFailurePolicy)p { _policy = p; }
- (NSError *)error { return _error; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
+ (void)setClass:(Class)c forClassName:(NSString *)n { @synchronized(read_classes) { if (c) [read_classes setObject:c forKey:n]; else [read_classes removeObjectForKey:n]; } }
+ (Class)classForClassName:(NSString *)n { @synchronized(read_classes) { return [read_classes objectForKey:n]; } }
- (void)setClass:(Class)c forClassName:(NSString *)n { if (c) [_names setObject:c forKey:n]; else [_names removeObjectForKey:n]; }
- (Class)classForClassName:(NSString *)n { return [_names objectForKey:n]; }
- (void)failWithError:(NSError *)e { if (_policy == NSDecodingFailurePolicyRaiseException) [super failWithError:e]; else if (!_error) _error = [e retain]; }
- (id)_wrong:(NSString *)f, ... { COLLECT_FORMAT(f, text); [self failWithError:corrupt(NSCoderReadCorruptError, @"%@", text)]; return nil; }

static BOOL is_uid(id v) { return v && CFGetTypeID((CFTypeRef)v) == _CFKeyedArchiverUIDGetTypeID(); }
- (BOOL)_allows:(Class)c { if (!_secure) return YES; for (Class a in _allowed) for (Class s = c; s; s = class_getSuperclass(s)) if (s == a) return YES; return NO; }
- (Class)_classOf:(NSDictionary *)d key:(NSString *)k {
  id u = [d objectForKey:@"$class"]; uint32_t at = is_uid(u) ? _CFKeyedArchiverUIDGetValue((UID)(const void *)u) : UINT32_MAX; id info = at < [_objects count] ? [_objects objectAtIndex:at] : nil;
  NSString *n = [info isKindOfClass:[NSDictionary class]] ? [info objectForKey:@"$classname"] : nil; if (![n isKindOfClass:[NSString class]]) return [self _wrong:@"The object for key (%@) has no class", k];
  Class c = [self classForClassName:n]; if (!c) c = [[self class] classForClassName:n]; if (!c) c = NSClassFromString(n);
  if (!c) { id hints = [info objectForKey:@"$classhints"]; if ([hints isKindOfClass:[NSArray class]]) for (id h in hints) if (!c && [h isKindOfClass:[NSString class]]) c = NSClassFromString(h); }
  id all = [info objectForKey:@"$classes"]; if (!c && [_delegate respondsToSelector:@selector(unarchiver:cannotDecodeObjectOfClassName:originalClasses:)]) c = [_delegate unarchiver:self cannotDecodeObjectOfClassName:n originalClasses:[all isKindOfClass:[NSArray class]] ? all : [NSArray array]];
  if (!c) return [self _wrong:@"cannot decode object of class (%@) for key (%@); the class may be defined in source code or a library that is not linked", n, k];
  return [c classForKeyedUnarchiver];
}
- (id)_object:(id)u key:(NSString *)k {
  if (_error) return nil;
  if (!is_uid(u)) return [self _wrong:@"The value for key (%@) is not an object", k];
  uint32_t at = _CFKeyedArchiverUIDGetValue((UID)(const void *)u); if (!at) return nil;
  if (at >= [_objects count]) return [self _wrong:@"The object for key (%@) is missing", k];
  NSNumber *n = [NSNumber numberWithUnsignedInt:at]; id o = [_read objectForKey:n], v = [_objects objectAtIndex:at];
  if (o == [NSNull null] && _depth) return [self _wrong:@"The object for key (%@) contains itself before it exists", k];
  if (o && o != [NSNull null]) return [self _allows:[o classForCoder]] ? o : [self _wrong:@"value for key '%@' was of unexpected class '%@'. Allowed classes are '%@'.", k, [o class], _allowed];
  if (![v isKindOfClass:[NSDictionary class]]) { if (![v isKindOfClass:[NSString class]] && ![v isKindOfClass:[NSNumber class]] && ![v isKindOfClass:[NSData class]]) return [self _wrong:@"The object for key (%@) has an unknown form", k]; return [self _allows:[v classForCoder]] ? v : [self _wrong:@"value for key '%@' was of unexpected class '%@'. Allowed classes are '%@'.", k, [v class], _allowed]; }
  Class c = [self _classOf:v key:k]; if (!c) return nil;
  if (![self _allows:c]) return [self _wrong:@"value for key '%@' was of unexpected class '%@'. Allowed classes are '%@'.", k, c, _allowed];
  if (_secure && !([c respondsToSelector:@selector(supportsSecureCoding)] && [c supportsSecureCoding])) return [self _wrong:@"Class '%@' does not adopt NSSecureCoding", c];
  if (![c instancesRespondToSelector:@selector(initWithCoder:)]) return [self _wrong:@"Class '%@' cannot be read from an archive", c];
  // A damaged archive must not use up the stack.
  if (_depth >= 1000) return [self _wrong:@"The archive is nested too deeply"];
  _depth++; [_stack addObject:record(v)]; id made = [c alloc];
  // Objects may refer to one that is still being read. Class clusters have
  // no object at this point.
  BOOL cluster = !strncmp(object_getClassName(made), "MXEPlaceholder", 14); [_read setObject:cluster ? [NSNull null] : made forKey:n];
  @try { @try { made = [made initWithCoder:self]; } @finally { _depth--; [_stack removeLastObject]; } } @catch (id x) { [_read removeObjectForKey:n]; @throw; }
  id final = made ? [made awakeAfterUsingCoder:self] : nil; if (final != made) { [final retain]; [made release]; } [final autorelease];
  if (final && [_delegate respondsToSelector:@selector(unarchiver:didDecodeObject:)]) final = [[_delegate unarchiver:self didDecodeObject:final] autorelease];
  if (_error) final = nil;
  if (final) [_read setObject:final forKey:n]; else [_read removeObjectForKey:n];
  return final;
}
- (id)_valueFor:(NSString *)k { if (_over) _MXERaise(NSInvalidUnarchiveOperationException, @"*** The archive is already finished"); return [((MXERecord *)[_stack lastObject])->_values objectForKey:k]; }
- (id)_plainForKey:(NSString *)k { k = own_key(self, _cmd, k); id v = [self _valueFor:k]; if (!is_uid(v)) return v;
  // Numbers and data are always safe, whatever classes the caller allows.
  NSSet *old = _allowed; _allowed = [[NSSet alloc] initWithObjects:[NSNumber class], [NSData class], [NSString class], nil]; @try { return [self _object:v key:k]; } @finally { [_allowed release]; _allowed = old; }
}
- (BOOL)containsValueForKey:(NSString *)k { return [self _valueFor:own_key(self, _cmd, k)] != nil; }
- (id)decodeObjectForKey:(NSString *)k { k = own_key(self, _cmd, k); id v = [self _valueFor:k]; return v ? [self _object:v key:k] : nil; }
- (id)decodeObjectOfClasses:(NSSet *)c forKey:(NSString *)k { NSSet *old = _allowed; _allowed = [c copy]; @try { return [self decodeObjectForKey:k]; } @finally { [_allowed release]; _allowed = old; } }
- (NSArray *)_decodeObjectsForKey:(NSString *)k {
  id a = [self _valueFor:k]; if (!a) return nil;
  if (![a isKindOfClass:[NSArray class]]) return [self _wrong:@"The value for key (%@) is not a list", k];
  NSMutableArray *r = [NSMutableArray array]; for (id u in a) { id o = [self _object:u key:k]; if (_error) return nil; [r addObject:o ? o : [NSNull null]]; } return r;
}
- (id)decodeObject { NSString *k = next_key(_stack); id v = [self _valueFor:k]; return v ? [self _object:v key:k] : nil; }
- (void)decodeValueOfObjCType:(const char *)t at:(void *)p size:(NSUInteger)size {
  NSUInteger n = 0; NSGetSizeAndAlignment(t, &n, NULL); if (size < n) _MXERaise(NSInvalidArgumentException, @"*** The value of type '%s' needs %lu bytes", t, (unsigned long)n);
  char c = kind(t); memset(p, 0, n); if (c == '@') { *(id *)p = [[self decodeObject] retain]; return; }
  if (c == '#' || c == ':' || c == '*') { NSString *s = [self decodeObject]; if (![s isKindOfClass:[NSString class]]) return; if (c == '#') *(Class *)p = NSClassFromString(s); else if (c == ':') *(SEL *)p = NSSelectorFromString(s); else *(const char **)p = [s UTF8String]; return; }
  NSString *k = next_key(_stack); id v = [self _valueFor:k]; if (!v) return; if (![v isKindOfClass:[NSNumber class]]) { [self _wrong:@"The value for key (%@) is not a number", k]; return; }
  switch (c) {
    case 'c': *(char *)p = [v charValue]; break; case 'C': *(unsigned char *)p = [v unsignedCharValue]; break; case 'B': *(bool *)p = [v boolValue]; break; case 's': *(short *)p = [v shortValue]; break; case 'S': *(unsigned short *)p = [v unsignedShortValue]; break;
    case 'i': *(int *)p = [v intValue]; break; case 'I': *(unsigned *)p = [v unsignedIntValue]; break; case 'l': case 'q': *(long long *)p = [v longLongValue]; break; case 'L': case 'Q': *(unsigned long long *)p = [v unsignedLongLongValue]; break;
    case 'f': *(float *)p = [v floatValue]; break; case 'd': *(double *)p = [v doubleValue]; break; default: _MXERaise(NSInvalidArgumentException, @"*** This unarchiver cannot decode values of type '%s'", t);
  }
}
- (void)finishDecoding { if (_over) return; if ([_delegate respondsToSelector:@selector(unarchiverWillFinish:)]) [_delegate unarchiverWillFinish:self]; _over = YES; if ([_delegate respondsToSelector:@selector(unarchiverDidFinish:)]) [_delegate unarchiverDidFinish:self]; }
@end
