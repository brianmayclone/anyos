// Values: numbers, data, dates and errors.
#include "private.h"
#include "coding.h"
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

FOUNDATION_EXPORT Boolean _MXEDataIsMutable(CFDataRef);
FOUNDATION_EXPORT CFNumberType _CFNumberGetType2(CFNumberRef);

// ---- NSValue

@interface MXEValue : NSValue {
@public
  char *_type; void *_bytes; NSUInteger _size;
}
@end
@implementation NSValue
+ (id)allocWithZone:(NSZone *)z { return self == [NSValue class] ? [MXEValue allocWithZone:z] : [super allocWithZone:z]; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c {
  // The numbers name a point, a size, a rectangle and a range.
  switch ([c decodeIntegerForKey:@"NS.special"]) {
    case 1: { NSPoint v = [c decodePointForKey:@"NS.pointval"]; return [self initWithBytes:&v objCType:@encode(NSPoint)]; }
    case 2: { NSSize v = [c decodeSizeForKey:@"NS.sizeval"]; return [self initWithBytes:&v objCType:@encode(NSSize)]; }
    case 3: { NSRect v = [c decodeRectForKey:@"NS.rectval"]; return [self initWithBytes:&v objCType:@encode(NSRect)]; }
    case 4: { NSRange v = {(NSUInteger)[DECODE(c, NSNumber, @"NS.rangeval.location") integerValue], (NSUInteger)[DECODE(c, NSNumber, @"NS.rangeval.length") integerValue]}; return [self initWithBytes:&v objCType:@encode(NSRange)]; }
  }
  [c failWithError:[NSError errorWithDomain:NSCocoaErrorDomain code:NSCoderReadCorruptError userInfo:nil]]; NOTHING;
}
- (void)encodeWithCoder:(NSCoder *)c {
  const char *t = [self objCType]; NSUInteger n = 0; NSGetSizeAndAlignment(t, &n, NULL); union { NSPoint point; NSSize size; NSRect rect; NSRange range; } v;
#define IS(type) (!strcmp(t, @encode(type)))
  int k = IS(NSPoint) ? 1 : IS(NSSize) ? 2 : IS(NSRect) ? 3 : IS(NSRange) ? 4 : 0;
#undef IS
  if (!k) _MXERaise(NSInvalidArgumentException, @"-[NSValue encodeWithCoder:]: cannot encode a value of type '%s'", t);
  [self getValue:&v size:n]; [c encodeInteger:k forKey:@"NS.special"];
  if (k == 1) [c encodePoint:v.point forKey:@"NS.pointval"]; else if (k == 2) [c encodeSize:v.size forKey:@"NS.sizeval"]; else if (k == 3) [c encodeRect:v.rect forKey:@"NS.rectval"];
  else { [c encodeObject:[NSNumber numberWithUnsignedInteger:v.range.location] forKey:@"NS.rangeval.location"]; [c encodeObject:[NSNumber numberWithUnsignedInteger:v.range.length] forKey:@"NS.rangeval.length"]; }
}
- (id)initWithBytes:(const void *)v objCType:(const char *)t { _MXEAbstract(self, _cmd); }
- (void)getValue:(void *)to size:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (const char *)objCType { _MXEAbstract(self, _cmd); }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (Class)classForCoder { return [NSValue class]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSValue class]] && [self isEqualToValue:o]); }
- (NSUInteger)hash { NSUInteger n = 0; NSGetSizeAndAlignment([self objCType], &n, NULL); uint8_t *b = calloc(1, n + 1); [self getValue:b size:n]; NSUInteger h = CFHashBytes(b, (CFIndex)n); free(b); return h; }
- (NSString *)description { NSUInteger n = 0; NSGetSizeAndAlignment([self objCType], &n, NULL); NSMutableData *d = [NSMutableData dataWithLength:n]; [self getValue:[d mutableBytes] size:n]; return [d description]; }
@end
@implementation MXEValue
- (id)initWithBytes:(const void *)v objCType:(const char *)t { if ((self = [super init])) { NSGetSizeAndAlignment(t, &_size, NULL); _type = strdup(t); _bytes = malloc(_size + 1); memcpy(_bytes, v, _size); } return self; }
- (void)dealloc { free(_type); free(_bytes); [super dealloc]; }
- (void)getValue:(void *)to size:(NSUInteger)n { if (n != _size) _MXERaise(NSInvalidArgumentException, @"Cannot get value with size %lu. The type encoded as %s is expected to be %lu bytes", (unsigned long)n, _type, (unsigned long)_size); memcpy(to, _bytes, n); }
- (const char *)objCType { return _type; }
@end
@implementation NSValue (NSValueCreation)
+ (NSValue *)valueWithBytes:(const void *)v objCType:(const char *)t { return [[[NSValue alloc] initWithBytes:v objCType:t] autorelease]; }
+ (NSValue *)value:(const void *)v withObjCType:(const char *)t { return [self valueWithBytes:v objCType:t]; }
+ (NSValue *)valueWithNonretainedObject:(id)o { return [self valueWithBytes:&o objCType:"@"]; }
+ (NSValue *)valueWithPointer:(const void *)p { return [self valueWithBytes:&p objCType:"^v"]; }
+ (NSValue *)valueWithRange:(NSRange)r { return [self valueWithBytes:&r objCType:@encode(NSRange)]; }
- (void)getValue:(void *)to { NSUInteger n = 0; NSGetSizeAndAlignment([self objCType], &n, NULL); [self getValue:to size:n]; }
- (id)nonretainedObjectValue { id o; [self getValue:&o size:sizeof o]; return o; }
- (void *)pointerValue { void *p; [self getValue:&p size:sizeof p]; return p; }
- (NSRange)rangeValue { NSRange r; [self getValue:&r size:sizeof r]; return r; }
- (BOOL)isEqualToValue:(NSValue *)v {
  if (strcmp([self objCType], [v objCType])) return NO;
  NSUInteger n = 0; NSGetSizeAndAlignment([self objCType], &n, NULL); char *b = calloc(2, n + 1); [self getValue:b size:n]; [v getValue:b + n size:n]; BOOL same = !memcmp(b, b + n, n); free(b); return same;
}
@end

// ---- NSNumber

@interface __NSCFNumber : NSNumber
@end
@interface __NSCFBoolean : NSNumber
@end
@interface MXEPlaceholderNumber : NSNumber
@end
#define NUMBERS(X) \
  X(Char, char, char, kCFNumberCharType) X(UnsignedChar, unsignedChar, unsigned char, 0) X(Short, short, short, kCFNumberShortType) X(UnsignedShort, unsignedShort, unsigned short, 0) \
  X(Int, int, int, kCFNumberIntType) X(UnsignedInt, unsignedInt, unsigned, 0) X(Long, long, long, kCFNumberLongType) X(LongLong, longLong, long long, kCFNumberLongLongType) X(Integer, integer, NSInteger, kCFNumberNSIntegerType)
@implementation NSNumber
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSNumber class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderNumber class], 0); return p; }
// A signed type of the next size holds every unsigned value; only the largest need 128 bits.
static CFNumberRef unsigned_number(unsigned long long v) { if (v <= LLONG_MAX) return CFNumberCreate(DEFAULT, kCFNumberLongLongType, &v); CFSInt128Struct s = {0, v}; return CFNumberCreate(DEFAULT, kCFNumberSInt128Type, &s); }
static CFNumberRef signed_number(long long v, CFNumberType t) { if (t == 0) t = kCFNumberLongLongType; char c = (char)v; short s = (short)v; int i = (int)v; return CFNumberCreate(DEFAULT, t, t == kCFNumberCharType ? (void *)&c : t == kCFNumberShortType ? (void *)&s : t == kCFNumberIntType ? (void *)&i : (void *)&v); }
#define MAKE(Name, name, type, kind) - (id)initWith##Name:(type)v { return (id)signed_number(v, kind == 0 ? (sizeof v < 2 ? kCFNumberShortType : sizeof v < 4 ? kCFNumberIntType : kCFNumberLongLongType) : kind); } \
  + (NSNumber *)numberWith##Name:(type)v { return [[[self alloc] initWith##Name:v] autorelease]; } \
  - (type)name##Value { return (type)[self _integer]; }
NUMBERS(MAKE)
#define MAKE_LARGE(Name, name, type) - (id)initWith##Name:(type)v { return (id)unsigned_number(v); } + (NSNumber *)numberWith##Name:(type)v { return [[[self alloc] initWith##Name:v] autorelease]; } - (type)name##Value { return (type)[self _integer]; }
MAKE_LARGE(UnsignedLong, unsignedLong, unsigned long) MAKE_LARGE(UnsignedLongLong, unsignedLongLong, unsigned long long) MAKE_LARGE(UnsignedInteger, unsignedInteger, NSUInteger)
- (id)initWithFloat:(float)v { return (id)CFNumberCreate(DEFAULT, kCFNumberFloatType, &v); }
- (id)initWithDouble:(double)v { return (id)CFNumberCreate(DEFAULT, kCFNumberDoubleType, &v); }
- (id)initWithBool:(BOOL)v { return (id)CFRetain(v ? kCFBooleanTrue : kCFBooleanFalse); }
- (id)initWithBytes:(const void *)v objCType:(const char *)t {
  switch (*t) {
  case 'c': return [self initWithChar:*(char *)v]; case 'C': return [self initWithUnsignedChar:*(unsigned char *)v]; case 's': return [self initWithShort:*(short *)v]; case 'S': return [self initWithUnsignedShort:*(unsigned short *)v];
  case 'i': case 'l': return [self initWithInt:*(int *)v]; case 'I': case 'L': return [self initWithUnsignedInt:*(unsigned *)v]; case 'q': return [self initWithLongLong:*(long long *)v]; case 'Q': return [self initWithUnsignedLongLong:*(unsigned long long *)v];
  case 'f': return [self initWithFloat:*(float *)v]; case 'd': return [self initWithDouble:*(double *)v]; case 'B': return [self initWithBool:*(BOOL *)v];
  }
  return nil;
}
+ (NSNumber *)numberWithFloat:(float)v { return [[[self alloc] initWithFloat:v] autorelease]; }
+ (NSNumber *)numberWithDouble:(double)v { return [[[self alloc] initWithDouble:v] autorelease]; }
+ (NSNumber *)numberWithBool:(BOOL)v { return (NSNumber *)(v ? kCFBooleanTrue : kCFBooleanFalse); }
- (CFTypeID)_cfTypeID { return CFNumberGetTypeID(); }
- (Class)classForCoder { return [NSNumber class]; }
// A subclass describes its value with `objCType` and `getValue:size:`.
- (unsigned long long)_integer {
  union { char c; unsigned char C; short s; unsigned short S; int i; unsigned I; long long q; unsigned long long Q; float f; double d; char room[16]; } u; memset(&u, 0, sizeof u);
  NSUInteger n = 0; const char *t = [self objCType]; NSGetSizeAndAlignment(t, &n, NULL); [self getValue:&u size:n];
  switch (*t) { case 'c': return (unsigned long long)u.c; case 'C': case 'B': return u.C; case 's': return (unsigned long long)u.s; case 'S': return u.S; case 'i': case 'l': return (unsigned long long)u.i; case 'I': case 'L': return u.I; case 'f': u.d = u.f; case 'd': return u.d >= 9223372036854775808.0 ? (unsigned long long)u.d : (unsigned long long)(long long)u.d; }
  return u.Q;
}
- (double)doubleValue {
  char t = *[self objCType]; if (t == 'd') { double d; [self getValue:&d size:sizeof d]; return d; } if (t == 'f') { float f; [self getValue:&f size:sizeof f]; return f; }
  return t == 'Q' ? (double)[self _integer] : (double)(long long)[self _integer];
}
- (float)floatValue { return (float)[self doubleValue]; }
- (BOOL)boolValue { char t = *[self objCType]; return t == 'd' || t == 'f' ? [self doubleValue] != 0 : [self _integer] != 0; }
- (NSString *)stringValue { return [self descriptionWithLocale:nil]; }
- (NSString *)description { return [self descriptionWithLocale:nil]; }
- (NSString *)descriptionWithLocale:(id)l {
  switch (*[self objCType]) { case 'd': return [NSString stringWithFormat:@"%.17g" , [self doubleValue]]; case 'f': return [NSString stringWithFormat:@"%.7g", [self doubleValue]]; case 'Q': return [NSString stringWithFormat:@"%llu", [self unsignedLongLongValue]]; }
  return [NSString stringWithFormat:@"%lld", [self longLongValue]];
}
static BOOL real(NSNumber *n) { char t = *[n objCType]; return t == 'd' || t == 'f'; }
- (NSComparisonResult)compare:(NSNumber *)o {
  CHECK_NIL(o);
  if (real(self) || real(o)) { double a = [self doubleValue], b = [o doubleValue]; return a < b || (a != a && b == b) ? NSOrderedAscending : a > b || (b != b && a == a) ? NSOrderedDescending : NSOrderedSame; }
  BOOL large = *[self objCType] == 'Q', other = *[o objCType] == 'Q'; long long a = [self longLongValue], b = [o longLongValue];
  if (large || other) { if (!other && b < 0) return NSOrderedDescending; if (!large && a < 0) return NSOrderedAscending; unsigned long long x = (unsigned long long)a, y = (unsigned long long)b; return x < y ? NSOrderedAscending : x > y ? NSOrderedDescending : NSOrderedSame; }
  return a < b ? NSOrderedAscending : a > b ? NSOrderedDescending : NSOrderedSame;
}
- (BOOL)isEqualToNumber:(NSNumber *)n { return n == self || (n && [self compare:n] == NSOrderedSame); }
- (BOOL)isEqualToValue:(NSValue *)v { return [v isKindOfClass:[NSNumber class]] ? [self isEqualToNumber:(NSNumber *)v] : [super isEqualToValue:v]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSNumber class]] && [self isEqualToNumber:o]); }
- (NSUInteger)hash { if (real(self)) { double d = [self doubleValue]; return CFHash([(id)CFNumberCreate(DEFAULT, kCFNumberDoubleType, &d) autorelease]); } return CFHash([(id)unsigned_number([self _integer]) autorelease]); }
// What CoreFoundation asks of numbers that are not its own
- (NSInteger)_reverseCompare:(NSNumber *)n { return [n compare:self]; }
- (CFIndex)_cfNumberType { switch (*[self objCType]) { case 'c': case 'B': return kCFNumberCharType; case 's': return kCFNumberShortType; case 'C': case 'S': case 'i': case 'l': return kCFNumberIntType; case 'Q': return kCFNumberSInt128Type; case 'f': return kCFNumberFloatType; case 'd': return kCFNumberDoubleType; } return kCFNumberLongLongType; }
- (BOOL)_getValue:(void *)v forType:(CFIndex)t { double d = [self doubleValue]; CFNumberRef n = real(self) ? CFNumberCreate(DEFAULT, kCFNumberDoubleType, &d) : *[self objCType] == 'Q' ? unsigned_number([self _integer]) : signed_number([self longLongValue], 0); BOOL ok = CFNumberGetValue(n, t, v); CFRelease(n); return ok; }
@end
@implementation MXEPlaceholderNumber
PLACEHOLDER_OBJECT
- (id)init { return nil; }
@end
@implementation __NSCFNumber
CF_OBJECT
#define N ((CFNumberRef)self)
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (const char *)objCType {
  switch (_CFNumberGetType2(N)) {
  case kCFNumberSInt8Type: case kCFNumberCharType: return "c"; case kCFNumberSInt16Type: case kCFNumberShortType: return "s"; case kCFNumberSInt32Type: case kCFNumberIntType: return "i";
  case kCFNumberFloat32Type: case kCFNumberFloatType: return "f"; case kCFNumberFloat64Type: case kCFNumberDoubleType: case kCFNumberCGFloatType: return "d"; case kCFNumberSInt128Type: return "Q";
  }
  return "q";
}
- (void)getValue:(void *)to size:(NSUInteger)n { CFNumberType t = _CFNumberGetType2(N); if (t == kCFNumberSInt128Type) { CFSInt128Struct s; CFNumberGetValue(N, t, &s); *(unsigned long long *)to = s.low; } else CFNumberGetValue(N, t, to); }
- (unsigned long long)_integer {
  if (CFNumberIsFloatType(N)) { double d; CFNumberGetValue(N, kCFNumberDoubleType, &d); return d >= 9223372036854775808.0 ? (unsigned long long)d : (unsigned long long)(long long)d; }
  if (_CFNumberGetType2(N) == kCFNumberSInt128Type) { CFSInt128Struct s; CFNumberGetValue(N, kCFNumberSInt128Type, &s); return s.low; }
  long long v = 0; CFNumberGetValue(N, kCFNumberLongLongType, &v); return (unsigned long long)v;
}
- (double)doubleValue { double d = 0; CFNumberGetValue(N, kCFNumberDoubleType, &d); return d; }
- (NSString *)descriptionWithLocale:(id)l {
  if (!CFNumberIsFloatType(N)) return [super descriptionWithLocale:l];
  double d = [self doubleValue]; char b[64]; if (d != d) return @"nan"; if (d > 1.7976931348623157e308) return @"inf"; if (d < -1.7976931348623157e308) return @"-inf";
  // The shortest text that gives the same number again.
  BOOL f = *[self objCType] == 'f'; for (int p = f ? 6 : 15; p <= 17; p++) { snprintf(b, sizeof b, "%.*g", p, d); if (f ? strtof(b, NULL) == (float)d : strtod(b, NULL) == d) break; }
  return [NSString stringWithUTF8String:b];
}
@end
@implementation __NSCFBoolean
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return NSUIntegerMax; }
- (void)dealloc { if (0) [super dealloc]; }
- (CFTypeID)_cfTypeID { return CFBooleanGetTypeID(); }
- (const char *)objCType { return "c"; }
- (void)getValue:(void *)to size:(NSUInteger)n { *(char *)to = self == (id)kCFBooleanTrue; }
- (BOOL)boolValue { return self == (id)kCFBooleanTrue; }
- (unsigned long long)_integer { return self == (id)kCFBooleanTrue; }
@end
// The layouts below are those that Clang writes for constant numbers.
#define CONSTANT - (id)retain { return self; } - (oneway void)release {} - (id)autorelease { return self; } - (NSUInteger)retainCount { return NSUIntegerMax; } - (void)dealloc { if (0) [super dealloc]; }
@interface NSConstantIntegerNumber : NSNumber {
  const char *_type; long long _value;
}
@end
@implementation NSConstantIntegerNumber
CONSTANT
- (const char *)objCType { return _type; }
- (void)getValue:(void *)to size:(NSUInteger)n { memcpy(to, &_value, n); }
- (unsigned long long)_integer { return (unsigned long long)_value; }
@end
@interface NSConstantDoubleNumber : NSNumber {
  double _value;
}
@end
@implementation NSConstantDoubleNumber
CONSTANT
- (const char *)objCType { return "d"; }
- (void)getValue:(void *)to size:(NSUInteger)n { memcpy(to, &_value, n); }
- (double)doubleValue { return _value; }
- (NSString *)descriptionWithLocale:(id)l { return [[NSNumber numberWithDouble:_value] descriptionWithLocale:l]; }
@end
@interface NSConstantFloatNumber : NSNumber {
  float _value;
}
@end
@implementation NSConstantFloatNumber
CONSTANT
- (const char *)objCType { return "f"; }
- (void)getValue:(void *)to size:(NSUInteger)n { memcpy(to, &_value, n); }
- (double)doubleValue { return _value; }
- (NSString *)descriptionWithLocale:(id)l { return [[NSNumber numberWithFloat:_value] descriptionWithLocale:l]; }
@end

// ---- NSData

@interface __NSCFData : NSMutableData
@end
@interface MXEPlaceholderData : NSMutableData {
  long _mutable, _unused[2];
}
@end
// Frees the bytes the way a block says.
@interface MXEBlockData : NSData {
@public
  void *_bytes; NSUInteger _length; void (^_free)(void *, NSUInteger);
}
@end
@implementation MXEBlockData
- (void)dealloc { if (_free) _free(_bytes, _length); [_free release]; [super dealloc]; }
- (NSUInteger)length { return _length; }
- (const void *)bytes { return _bytes; }
@end
static NSError *file_error(int e, BOOL writing, NSString *path) {
  NSInteger code = writing ? (e == ENOENT ? 4 : e == EACCES || e == EPERM ? 513 : e == ENOSPC ? 640 : e == EROFS ? 642 : e == EEXIST ? 516 : 512) : (e == ENOENT || e == ENOTDIR ? 260 : e == EACCES || e == EPERM ? 257 : 256);
  return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:[NSDictionary dictionaryWithObjectsAndKeys:[NSError errorWithDomain:NSPOSIXErrorDomain code:e userInfo:nil], NSUnderlyingErrorKey, path, NSFilePathErrorKey, nil]];
}
@implementation NSData
PLACEHOLDER(NSData, NSMutableData, MXEPlaceholderData)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { id d = [c _plainForKey:@"NS.data"]; if (!d) d = [c _plainForKey:@"NS.bytes"]; return [self initWithData:[d isKindOfClass:[NSData class]] ? d : [NSData data]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c _plain:[NSData dataWithData:self] forKey:@"NS.data"]; }
- (NSUInteger)length { _MXEAbstract(self, _cmd); }
- (const void *)bytes { _MXEAbstract(self, _cmd); }
- (CFTypeID)_cfTypeID { return CFDataGetTypeID(); }
- (Class)classForCoder { return [NSData class]; }
- (id)copyWithZone:(NSZone *)z { return [[NSData alloc] initWithBytes:[self bytes] length:[self length]]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [[NSMutableData alloc] initWithBytes:[self bytes] length:[self length]]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSData class]] && [self isEqualToData:o]); }
- (NSUInteger)hash { return CFHashBytes((UInt8 *)[self bytes], (CFIndex)MIN([self length], 80ul)); }
- (NSString *)description {
  NSUInteger n = [self length]; const uint8_t *b = [self bytes]; NSMutableString *m = [NSMutableString stringWithFormat:@"{length = %lu, bytes = 0x", (unsigned long)n];
  for (NSUInteger i = 0; i < n; i++) { if (n > 24 && i == 16) { [m appendString:@" ... "]; i = n - 8; } else if (i && i % 4 == 0 && n > 24) [m appendString:@" "]; [m appendFormat:@"%02x", b[i]]; }
  [m appendString:@"}"]; return m;
}
@end
@implementation MXEPlaceholderData
PLACEHOLDER_OBJECT
- (id)init { return [self initWithBytes:NULL length:0]; }
- (id)initWithCapacity:(NSUInteger)n { return (id)CFDataCreateMutable(DEFAULT, 0); }
- (id)initWithLength:(NSUInteger)n { CFMutableDataRef d = CFDataCreateMutable(DEFAULT, 0); CFDataSetLength(d, (CFIndex)n); return (id)d; }
- (id)initWithBytes:(const void *)b length:(NSUInteger)n { if (!_mutable) return (id)CFDataCreate(DEFAULT, b, (CFIndex)n); CFMutableDataRef d = CFDataCreateMutable(DEFAULT, 0); if (n) CFDataAppendBytes(d, b, (CFIndex)n); return (id)d; }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n freeWhenDone:(BOOL)f { if (_mutable) { id d = [self initWithBytes:b length:n]; if (f) free(b); return d; } return (id)CFDataCreateWithBytesNoCopy(DEFAULT, b, (CFIndex)n, f ? kCFAllocatorMalloc : kCFAllocatorNull); }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n deallocator:(void (^)(void *, NSUInteger))f { if (_mutable) { id d = [self initWithBytes:b length:n]; if (f) f(b, n); return d; } MXEBlockData *d = [[MXEBlockData alloc] init]; d->_bytes = b; d->_length = n; d->_free = [f copy]; return d; }
@end
@implementation __NSCFData
CF_OBJECT
#define B ((CFMutableDataRef)self)
#define MUTABLE_DATA if (!_MXEDataIsMutable(B)) _MXERaise(NSInvalidArgumentException, @"-[__NSCFData %s]: mutating method sent to immutable object", sel_getName(_cmd))
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (NSUInteger)length { return (NSUInteger)CFDataGetLength(B); }
- (const void *)bytes { return CFDataGetBytePtr(B); }
- (void *)mutableBytes { MUTABLE_DATA; return CFDataGetMutableBytePtr(B); }
- (void)setLength:(NSUInteger)n { MUTABLE_DATA; CFDataSetLength(B, (CFIndex)n); }
- (void)appendBytes:(const void *)b length:(NSUInteger)n { MUTABLE_DATA; if (n) CFDataAppendBytes(B, b, (CFIndex)n); }
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b length:(NSUInteger)n { MUTABLE_DATA; if (r.location > [self length]) CHECK_RANGE(r, [self length]); if (NSMaxRange(r) > [self length]) [self setLength:NSMaxRange(r)]; CFDataReplaceBytes(B, cf_range(r), b, (CFIndex)n); }
- (Class)classForCoder { return _MXEDataIsMutable(B) ? [NSMutableData class] : [NSData class]; }
- (id)copyWithZone:(NSZone *)z { return _MXEDataIsMutable(B) ? [super copyWithZone:z] : [self retain]; }
@end
@implementation NSData (NSExtendedData)
+ (id)data { return [[[self alloc] init] autorelease]; }
+ (id)dataWithBytes:(const void *)b length:(NSUInteger)n { return [[[self alloc] initWithBytes:b length:n] autorelease]; }
+ (id)dataWithBytesNoCopy:(void *)b length:(NSUInteger)n { return [[[self alloc] initWithBytesNoCopy:b length:n freeWhenDone:YES] autorelease]; }
+ (id)dataWithBytesNoCopy:(void *)b length:(NSUInteger)n freeWhenDone:(BOOL)f { return [[[self alloc] initWithBytesNoCopy:b length:n freeWhenDone:f] autorelease]; }
+ (id)dataWithContentsOfFile:(NSString *)p options:(NSDataReadingOptions)o error:(NSError **)e { return [[[self alloc] initWithContentsOfFile:p options:o error:e] autorelease]; }
+ (id)dataWithContentsOfURL:(NSURL *)u options:(NSDataReadingOptions)o error:(NSError **)e { return [[[self alloc] initWithContentsOfURL:u options:o error:e] autorelease]; }
+ (id)dataWithContentsOfFile:(NSString *)p { return [self dataWithContentsOfFile:p options:0 error:NULL]; }
+ (id)dataWithContentsOfURL:(NSURL *)u { return [self dataWithContentsOfURL:u options:0 error:NULL]; }
+ (id)dataWithData:(NSData *)d { return [[[self alloc] initWithData:d] autorelease]; }
- (id)initWithBytes:(const void *)b length:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n { return [self initWithBytesNoCopy:b length:n freeWhenDone:YES]; }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n freeWhenDone:(BOOL)f { self = [self initWithBytes:b length:n]; if (f) free(b); return self; }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n deallocator:(void (^)(void *, NSUInteger))f { self = [self initWithBytes:b length:n]; if (f) f(b, n); return self; }
- (id)initWithData:(NSData *)d { return [self initWithBytes:[d bytes] length:[d length]]; }
- (id)initWithContentsOfFile:(NSString *)p { return [self initWithContentsOfFile:p options:0 error:NULL]; }
- (id)initWithContentsOfURL:(NSURL *)u { return [self initWithContentsOfURL:u options:0 error:NULL]; }
- (id)initWithContentsOfFile:(NSString *)p options:(NSDataReadingOptions)o error:(NSError **)e {
  int fd = p ? open([p fileSystemRepresentation], O_RDONLY | O_CLOEXEC) : -1, problem = p ? errno : ENOENT; struct stat s; char *b = NULL; size_t n = 0, room;
  if (fd >= 0) {
    if (fstat(fd, &s) || S_ISDIR(s.st_mode)) { problem = EISDIR; close(fd); fd = -1; }
    else for (b = malloc(room = (size_t)MAX(s.st_size, 0) + 4096);;) { if (n == room) b = realloc(b, room *= 2); ssize_t k = read(fd, b + n, room - n); if (k < 0 && errno == EINTR) continue; if (k < 0) { problem = errno; free(b); close(fd); fd = -1; } if (k <= 0) break; n += (size_t)k; }
  }
  if (fd < 0) { if (e) *e = file_error(problem, NO, p); [self release]; return nil; }
  close(fd); return [self initWithBytesNoCopy:realloc(b, n + 1) length:n freeWhenDone:YES];
}
static NSString *path_of(NSURL *u) { return [(id)CFURLCopyScheme((CFURLRef)u) autorelease] && ![[(id)CFURLCopyScheme((CFURLRef)u) autorelease] isEqual:@"file"] ? nil : [(id)CFURLCopyFileSystemPath((CFURLRef)[(id)CFURLCopyAbsoluteURL((CFURLRef)u) autorelease], kCFURLPOSIXPathStyle) autorelease]; }
- (id)initWithContentsOfURL:(NSURL *)u options:(NSDataReadingOptions)o error:(NSError **)e { return [self initWithContentsOfFile:u ? path_of(u) : nil options:o error:e]; }
- (void)getBytes:(void *)to range:(NSRange)r { CHECK_RANGE(r, [self length]); memcpy(to, (const char *)[self bytes] + r.location, r.length); }
- (void)getBytes:(void *)to length:(NSUInteger)n { memcpy(to, [self bytes], MIN(n, [self length])); }
- (void)getBytes:(void *)to { memcpy(to, [self bytes], [self length]); }
- (BOOL)isEqualToData:(NSData *)d { NSUInteger n = [self length]; return d == self || (d && n == [d length] && !memcmp([self bytes], [d bytes], n)); }
- (NSData *)subdataWithRange:(NSRange)r { CHECK_RANGE(r, [self length]); return [NSData dataWithBytes:(const char *)[self bytes] + r.location length:r.length]; }
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a { return [self writeToFile:p options:a ? NSDataWritingAtomic : 0 error:NULL]; }
- (BOOL)writeToURL:(NSURL *)u atomically:(BOOL)a { return [self writeToURL:u options:a ? NSDataWritingAtomic : 0 error:NULL]; }
- (BOOL)writeToURL:(NSURL *)u options:(NSDataWritingOptions)o error:(NSError **)e { return [self writeToFile:u ? path_of(u) : nil options:o error:e]; }
- (BOOL)writeToFile:(NSString *)p options:(NSDataWritingOptions)o error:(NSError **)e {
  if (![p length]) { if (e) *e = file_error(ENOENT, YES, p); return NO; }
  const char *path = [p fileSystemRepresentation]; char *other = NULL; int fd; struct stat s; mode_t mode = 0666; BOOL known = stat(path, &s) == 0;
  if (o & NSDataWritingAtomic) {
    // Next to a link's target, so that the link stays.
    char *target = known ? realpath(path, NULL) : NULL; if (target) { path = [[NSData dataWithBytes:target length:strlen(target) + 1] bytes]; free(target); }
    asprintf(&other, "%s.sb-XXXXXXXX", path); fd = mkstemp(other); if (fd >= 0) { if (known) mode = s.st_mode & 07777; else { mode_t mask = umask(0); umask(mask); mode &= ~mask; } fchmod(fd, mode); }
  } else fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC | (o & NSDataWritingWithoutOverwriting ? O_EXCL : O_TRUNC), mode);
  int problem = fd < 0 ? errno : 0; const char *b = [self bytes]; NSUInteger n = [self length];
  while (!problem && n) { ssize_t k = write(fd, b, n); if (k < 0) { if (errno != EINTR) problem = errno; continue; } b += k; n -= (NSUInteger)k; }
  if (fd >= 0 && other && !problem && fsync(fd)) problem = errno;
  if (fd >= 0 && close(fd) && !problem) problem = errno;
  if (other && !problem) { if ((o & NSDataWritingWithoutOverwriting) && access(path, F_OK) == 0) problem = EEXIST; else if (rename(other, path)) problem = errno; }
  if (problem && other && fd >= 0) unlink(other);
  free(other); if (problem && e) *e = file_error(problem, YES, p); return !problem;
}
- (NSRange)rangeOfData:(NSData *)d options:(NSDataSearchOptions)o range:(NSRange)r {
  CHECK_RANGE(r, [self length]); NSUInteger n = [d length]; const char *b = [self bytes], *x = [d bytes]; if (!n || n > r.length) return NSMakeRange(NSNotFound, 0);
  NSUInteger last = r.length - n; for (NSUInteger k = 0; k <= last; k++) { NSUInteger i = r.location + (o & NSDataSearchBackwards ? last - k : k); if (!memcmp(b + i, x, n)) return NSMakeRange(i, n); if (o & NSDataSearchAnchored) break; }
  return NSMakeRange(NSNotFound, 0);
}
- (void)enumerateByteRangesUsingBlock:(void (^)(const void *, NSRange, BOOL *))b { BOOL stop = NO; b([self bytes], NSMakeRange(0, [self length]), &stop); }
- (id)initWithBase64EncodedString:(NSString *)s options:(NSDataBase64DecodingOptions)o { return [self initWithBase64EncodedData:[s dataUsingEncoding:NSUTF8StringEncoding] options:o]; }
- (id)initWithBase64EncodedData:(NSData *)d options:(NSDataBase64DecodingOptions)o {
  const unsigned char *s = [d bytes]; NSUInteger n = [d length], k = 0, digits = 0, pads = 0; uint8_t *out = malloc(n + 4); uint32_t v = 0; BOOL ok = d != nil;
  for (NSUInteger i = 0; ok && i < n; i++) {
    unsigned char c = s[i]; int x = c >= 'A' && c <= 'Z' ? c - 'A' : c >= 'a' && c <= 'z' ? c - 'a' + 26 : c >= '0' && c <= '9' ? c - '0' + 52 : c == '+' ? 62 : c == '/' ? 63 : -1;
    if (c == '=') { pads++; continue; }
    if (x < 0 || pads) { if (x < 0 && (o & NSDataBase64DecodingIgnoreUnknownCharacters)) continue; ok = NO; break; }
    v = v << 6 | (uint32_t)x; if (++digits % 4 == 0) { out[k++] = (uint8_t)(v >> 16); out[k++] = (uint8_t)(v >> 8); out[k++] = (uint8_t)v; v = 0; }
  }
  if ((digits + pads) % 4 || digits % 4 == 1 || pads > 2) ok = NO;
  if (digits % 4 == 2) out[k++] = (uint8_t)(v >> 4); else if (digits % 4 == 3) { out[k++] = (uint8_t)(v >> 10); out[k++] = (uint8_t)(v >> 2); }
  if (!ok) { free(out); [self release]; return nil; }
  return [self initWithBytesNoCopy:out length:k freeWhenDone:YES];
}
- (NSData *)base64EncodedDataWithOptions:(NSDataBase64EncodingOptions)o {
  static const char digits[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const uint8_t *b = [self bytes]; NSUInteger n = [self length], line = o & 1 ? 64 : o & 2 ? 76 : 0, k = 0, column = 0; BOOL cr = (o & 16) != 0, lf = (o & 32) != 0 || !cr; cr = cr || !(o & 48);
  char *out = malloc((n + 2) / 3 * 4 + (line ? n / 48 * 2 + 4 : 0) + 1);
  for (NSUInteger i = 0; i < n; i += 3) {
    if (line && column == line) { if (cr) out[k++] = '\r'; if (lf) out[k++] = '\n'; column = 0; }
    uint32_t v = (uint32_t)b[i] << 16 | (i + 1 < n ? (uint32_t)b[i + 1] << 8 : 0) | (i + 2 < n ? b[i + 2] : 0);
    out[k++] = digits[v >> 18]; out[k++] = digits[v >> 12 & 63]; out[k++] = i + 1 < n ? digits[v >> 6 & 63] : '='; out[k++] = i + 2 < n ? digits[v & 63] : '='; column += 4;
  }
  return [NSData dataWithBytesNoCopy:out length:k freeWhenDone:YES];
}
- (NSString *)base64EncodedStringWithOptions:(NSDataBase64EncodingOptions)o { return [[[NSString alloc] initWithData:[self base64EncodedDataWithOptions:o] encoding:NSASCIIStringEncoding] autorelease]; }
@end
@implementation NSMutableData
@dynamic length;
- (Class)classForCoder { return [NSMutableData class]; }
- (void *)mutableBytes { _MXEAbstract(self, _cmd); }
- (void)setLength:(NSUInteger)n { _MXEAbstract(self, _cmd); }
@end
@implementation NSMutableData (NSExtendedMutableData)
+ (id)dataWithCapacity:(NSUInteger)n { return [[[self alloc] initWithCapacity:n] autorelease]; }
+ (id)dataWithLength:(NSUInteger)n { return [[[self alloc] initWithLength:n] autorelease]; }
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (id)initWithLength:(NSUInteger)n { if ((self = [self init])) [self setLength:n]; return self; }
- (void)appendBytes:(const void *)b length:(NSUInteger)n { NSUInteger k = [self length]; [self setLength:k + n]; memcpy((char *)[self mutableBytes] + k, b, n); }
- (void)appendData:(NSData *)d { if (d) [self appendBytes:[d bytes] length:[d length]]; }
- (void)increaseLengthBy:(NSUInteger)n { [self setLength:[self length] + n]; }
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b { [self replaceBytesInRange:r withBytes:b length:r.length]; }
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b length:(NSUInteger)n {
  NSUInteger all = [self length]; if (r.location > all) CHECK_RANGE(r, all); if (NSMaxRange(r) > all) [self setLength:all = NSMaxRange(r)];
  NSUInteger tail = all - NSMaxRange(r); if (n > r.length) [self setLength:all + n - r.length];
  char *p = (char *)[self mutableBytes] + r.location; memmove(p + n, p + r.length, tail); if (b) memcpy(p, b, n); else memset(p, 0, n);
  if (n < r.length) [self setLength:all + n - r.length];
}
- (void)resetBytesInRange:(NSRange)r { if (NSMaxRange(r) > [self length]) [self setLength:NSMaxRange(r)]; memset((char *)[self mutableBytes] + r.location, 0, r.length); }
- (void)setData:(NSData *)d { if (d != self) [self replaceBytesInRange:NSMakeRange(0, [self length]) withBytes:[d bytes] length:[d length]]; }
@end

// ---- NSDate

@interface __NSCFDate : NSDate
@end
@interface MXEPlaceholderDate : NSDate
@end
// Most dates are in the pointer itself, see runtime.h of the Objective-C library.
// Programs rely on it: they keep dates without counting references to them.
// Such a date is at least two seconds from the reference date and less than 2^64:
// then the upper bits of the exponent are always the same and need no place.
@interface __NSTaggedDate : NSDate
@end
enum { DATE_SLOT = 0, HIGH_EXPONENT = 0x10 };
#define VALUE_BITS 58
#if __arm64__
#define SMALL(value) (1ull << 63 | (uint64_t)DATE_SLOT << 59 | (value))
#define VALUE(small) ((small) & (1ull << 59) - 1)
#else
#define SMALL(value) ((value) << 5 | DATE_SLOT << 1 | 1)
#define VALUE(small) ((small) >> 5)
#endif
static id small_date(NSTimeInterval t) {
  uint64_t b; memcpy(&b, &t, sizeof b);
  if ((b >> VALUE_BITS & 0x1f) != HIGH_EXPONENT) return nil;
  return (id)SMALL(b >> 63 << VALUE_BITS | (b & (1ull << VALUE_BITS) - 1));
}
@implementation __NSTaggedDate
+ (void)load { extern Class mxe_small_classes[16]; mxe_small_classes[DATE_SLOT] = self; }
- (NSTimeInterval)timeIntervalSinceReferenceDate {
  uint64_t v = VALUE((uint64_t)self), b = v >> VALUE_BITS << 63 | (uint64_t)HIGH_EXPONENT << VALUE_BITS | (v & (1ull << VALUE_BITS) - 1); double t; memcpy(&t, &b, sizeof t); return t;
}
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return NSUIntegerMax; }
- (BOOL)allowsWeakReference { return YES; }
- (BOOL)retainWeakReference { return YES; }
@end
@implementation NSDate
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSDate class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderDate class], 0); return p; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { return [self initWithTimeIntervalSinceReferenceDate:[c decodeDoubleForKey:@"NS.time"]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeDouble:[self timeIntervalSinceReferenceDate] forKey:@"NS.time"]; }
- (id)init { return [self initWithTimeIntervalSinceReferenceDate:CFAbsoluteTimeGetCurrent()]; }
- (id)initWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t { return [super init]; }
- (NSTimeInterval)timeIntervalSinceReferenceDate { _MXEAbstract(self, _cmd); }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFDateGetTypeID(); }
- (Class)classForCoder { return [NSDate class]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSDate class]] && [self isEqualToDate:o]); }
// The same number as CFDate.c computes, for dates of both kinds can be equal.
- (NSUInteger)hash { return (NSUInteger)(float)floor([self timeIntervalSinceReferenceDate]); }
- (NSString *)description { return [self descriptionWithLocale:nil]; }
@end
@implementation MXEPlaceholderDate
PLACEHOLDER_OBJECT
- (id)initWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t { id small = small_date(t); return small ? small : (id)CFDateCreate(DEFAULT, t); }
@end
@implementation __NSCFDate
CF_OBJECT
- (NSTimeInterval)timeIntervalSinceReferenceDate { return CFDateGetAbsoluteTime((CFDateRef)self); }
@end
@implementation NSDate (NSExtendedDate)
+ (NSTimeInterval)timeIntervalSinceReferenceDate { return CFAbsoluteTimeGetCurrent(); }
+ (id)date { return [[[self alloc] init] autorelease]; }
+ (NSDate *)now { return [self date]; }
+ (id)dateWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t { return [[[self alloc] initWithTimeIntervalSinceReferenceDate:t] autorelease]; }
+ (id)dateWithTimeIntervalSinceNow:(NSTimeInterval)t { return [self dateWithTimeIntervalSinceReferenceDate:CFAbsoluteTimeGetCurrent() + t]; }
+ (id)dateWithTimeIntervalSince1970:(NSTimeInterval)t { return [self dateWithTimeIntervalSinceReferenceDate:t - NSTimeIntervalSince1970]; }
+ (id)dateWithTimeInterval:(NSTimeInterval)t sinceDate:(NSDate *)d { return [self dateWithTimeIntervalSinceReferenceDate:[d timeIntervalSinceReferenceDate] + t]; }
+ (NSDate *)distantFuture { return [self dateWithTimeIntervalSinceReferenceDate:63113904000.0]; }
+ (NSDate *)distantPast { return [self dateWithTimeIntervalSinceReferenceDate:-63114076800.0]; }
- (id)initWithTimeIntervalSinceNow:(NSTimeInterval)t { return [self initWithTimeIntervalSinceReferenceDate:CFAbsoluteTimeGetCurrent() + t]; }
- (id)initWithTimeIntervalSince1970:(NSTimeInterval)t { return [self initWithTimeIntervalSinceReferenceDate:t - NSTimeIntervalSince1970]; }
- (id)initWithTimeInterval:(NSTimeInterval)t sinceDate:(NSDate *)d { return [self initWithTimeIntervalSinceReferenceDate:[d timeIntervalSinceReferenceDate] + t]; }
- (NSTimeInterval)timeIntervalSinceDate:(NSDate *)d { return [self timeIntervalSinceReferenceDate] - [d timeIntervalSinceReferenceDate]; }
- (NSTimeInterval)timeIntervalSinceNow { return [self timeIntervalSinceReferenceDate] - CFAbsoluteTimeGetCurrent(); }
- (NSTimeInterval)timeIntervalSince1970 { return [self timeIntervalSinceReferenceDate] + NSTimeIntervalSince1970; }
- (id)dateByAddingTimeInterval:(NSTimeInterval)t { return [NSDate dateWithTimeIntervalSinceReferenceDate:[self timeIntervalSinceReferenceDate] + t]; }
- (id)addTimeInterval:(NSTimeInterval)t { return [self dateByAddingTimeInterval:t]; }
- (NSDate *)earlierDate:(NSDate *)d { return [self timeIntervalSinceDate:d] <= 0 ? self : d; }
- (NSDate *)laterDate:(NSDate *)d { return [self timeIntervalSinceDate:d] >= 0 ? self : d; }
- (NSComparisonResult)compare:(NSDate *)d { double x = [self timeIntervalSinceDate:d]; return x < 0 ? NSOrderedAscending : x > 0 ? NSOrderedDescending : NSOrderedSame; }
- (BOOL)isEqualToDate:(NSDate *)d { return d && [self timeIntervalSinceReferenceDate] == [d timeIntervalSinceReferenceDate]; }
- (NSString *)descriptionWithLocale:(id)l { time_t t = (time_t)floor([self timeIntervalSince1970]); struct tm m; char b[64]; if (!gmtime_r(&t, &m)) return @"(date)"; strftime(b, sizeof b, "%Y-%m-%d %H:%M:%S +0000", &m); return [NSString stringWithUTF8String:b]; }
@end

// ---- NSError

@interface __NSCFError : NSError
@end
static NSMutableDictionary *providers;
NSString *const NSMultipleUnderlyingErrorsKey = @"NSMultipleUnderlyingErrorsKey", *const NSLocalizedRecoveryOptionsErrorKey = @"NSLocalizedRecoveryOptions", *const NSRecoveryAttempterErrorKey = @"NSRecoveryAttempter",
  *const NSHelpAnchorErrorKey = @"NSHelpAnchor", *const NSDebugDescriptionErrorKey = @"NSDebugDescription", *const NSStringEncodingErrorKey = @"NSStringEncodingErrorKey", *const NSURLErrorKey = @"NSURL", *const NSFilePathErrorKey = @"NSFilePath",
  *const NSCocoaErrorDomain = @"NSCocoaErrorDomain", *const NSPOSIXErrorDomain = @"NSPOSIXErrorDomain", *const NSOSStatusErrorDomain = @"NSOSStatusErrorDomain", *const NSMachErrorDomain = @"NSMachErrorDomain", *const NSURLErrorDomain = @"NSURLErrorDomain",
  *const NSUnderlyingErrorKey = @"NSUnderlyingError", *const NSLocalizedDescriptionKey = @"NSLocalizedDescription", *const NSLocalizedFailureReasonErrorKey = @"NSLocalizedFailureReason", *const NSLocalizedRecoverySuggestionErrorKey = @"NSLocalizedRecoverySuggestion", *const NSLocalizedFailureErrorKey = @"NSLocalizedFailure";
@implementation NSError
+ (BOOL)supportsSecureCoding { return YES; }
+ (id)errorWithDomain:(NSString *)d code:(NSInteger)c userInfo:(NSDictionary *)i { return [[[self alloc] initWithDomain:d code:c userInfo:i] autorelease]; }
- (id)initWithDomain:(NSString *)d code:(NSInteger)c userInfo:(NSDictionary *)i { if ((self = [super init])) { _domain = [d copy]; _code = c; _userInfo = [i copy]; } return self; }
- (id)initWithCoder:(NSCoder *)c { NSString *d = DECODE(c, NSString, @"NSDomain"); NSSet *known = [NSSet setWithObjects:[NSDictionary class], [NSArray class], [NSString class], [NSNumber class], [NSData class], [NSDate class], [NSURL class], [NSError class], nil]; return [self initWithDomain:d ? d : @"" code:[c decodeIntegerForKey:@"NSCode"] userInfo:[c decodeObjectOfClasses:known forKey:@"NSUserInfo"]]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self domain] forKey:@"NSDomain"]; [c encodeInteger:[self code] forKey:@"NSCode"]; NSMutableDictionary *i = [NSMutableDictionary dictionary]; for (id k in [self userInfo]) { id v = [[self userInfo] objectForKey:k]; if ([v conformsToProtocol:@protocol(NSCoding)]) [i setObject:v forKey:k]; } [c encodeObject:i forKey:@"NSUserInfo"]; }
- (void)dealloc { [_domain release]; [_userInfo release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (CFTypeID)_cfTypeID { return CFErrorGetTypeID(); }
- (NSString *)domain { return _domain; }
- (NSInteger)code { return _code; }
- (NSDictionary *)userInfo { return _userInfo ? _userInfo : [NSDictionary dictionary]; }
+ (void)setUserInfoValueProviderForDomain:(NSString *)d provider:(id (^)(NSError *, NSString *))p { @synchronized([NSError class]) { if (!providers) providers = [[NSMutableDictionary alloc] init]; if (p) [providers setObject:[[p copy] autorelease] forKey:d]; else [providers removeObjectForKey:d]; } }
+ (id (^)(NSError *, NSString *))userInfoValueProviderForDomain:(NSString *)d { @synchronized([NSError class]) { return [[[providers objectForKey:d] retain] autorelease]; } }
- (id)_value:(NSString *)k { id v = [[self userInfo] objectForKey:k]; if (v) return v; id (^p)(NSError *, NSString *) = [NSError userInfoValueProviderForDomain:[self domain]]; return p ? p(self, k) : nil; }
- (NSString *)localizedDescription {
  NSString *s = [self _value:NSLocalizedDescriptionKey]; if (s) return s;
  NSString *reason = [self localizedFailureReason], *failure = [self _value:NSLocalizedFailureErrorKey]; if (failure) return reason ? [NSString stringWithFormat:@"%@ %@", failure, reason] : failure;
  if (reason) return [NSString stringWithFormat:@"The operation couldn’t be completed. %@", reason];
  return [NSString stringWithFormat:@"The operation couldn’t be completed. (%@ error %ld.)", [self domain], (long)[self code]];
}
- (NSString *)localizedFailureReason { id s = [self _value:NSLocalizedFailureReasonErrorKey]; return s || ![[self domain] isEqual:NSPOSIXErrorDomain] ? s : [NSString stringWithUTF8String:strerror((int)[self code])]; }
- (NSString *)localizedRecoverySuggestion { return [self _value:NSLocalizedRecoverySuggestionErrorKey]; }
- (NSArray *)localizedRecoveryOptions { return [self _value:NSLocalizedRecoveryOptionsErrorKey]; }
- (id)recoveryAttempter { return [self _value:NSRecoveryAttempterErrorKey]; }
- (NSString *)helpAnchor { return [self _value:NSHelpAnchorErrorKey]; }
- (NSArray *)underlyingErrors { id a = [self _value:NSMultipleUnderlyingErrorsKey], o = [self _value:NSUnderlyingErrorKey]; NSMutableArray *m = [NSMutableArray array]; if (o) [m addObject:o]; if (a) [m addObjectsFromArray:a]; return m; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSError class]] && [self code] == [o code] && [[self domain] isEqual:[o domain]] && [[self userInfo] isEqual:[o userInfo]]); }
- (NSUInteger)hash { return (NSUInteger)[self code]; }
- (NSString *)description {
  NSMutableString *m = [NSMutableString stringWithFormat:@"Error Domain=%@ Code=%ld", [self domain], (long)[self code]]; id s = [self _value:NSDebugDescriptionErrorKey]; if (!s) s = [self _value:NSLocalizedDescriptionKey];
  [m appendFormat:@" \"%@\"", s ? s : @"(null)"]; if ([[self userInfo] count]) { [m appendString:@" UserInfo={"]; NSString *sep = @""; for (id k in [self userInfo]) { [m appendFormat:@"%@%@=%@", sep, k, [[self userInfo] objectForKey:k]]; sep = @", "; } [m appendString:@"}"]; } return m;
}
@end
@implementation __NSCFError
CF_OBJECT
- (NSString *)domain { return (NSString *)CFErrorGetDomain((CFErrorRef)self); }
- (NSInteger)code { return CFErrorGetCode((CFErrorRef)self); }
- (NSDictionary *)userInfo { return [(id)CFErrorCopyUserInfo((CFErrorRef)self) autorelease]; }
@end

// The version of macOS 14.
double kCFCoreFoundationVersionNumber = 2048;
