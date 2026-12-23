// NSString on top of CFString. A string of another class only has to offer its
// characters; for everything else it is copied into a CFString.
#include "private.h"
#include "coding.h"
#include <CFUniChar.h>
#include <unistd.h>
#include <pwd.h>

FOUNDATION_EXPORT Boolean _MXEStringIsMutable(CFStringRef);
@interface __NSCFString : NSMutableString
@end
@interface __NSCFConstantString : __NSCFString
@end
// Constant strings of all programs have this address as their class.
__asm__(".globl ___CFConstantStringClassReference\n.set ___CFConstantStringClassReference, _OBJC_CLASS_$___NSCFConstantString");

static CFStringRef real(NSString *s) {
  if ([s isKindOfClass:[__NSCFString class]]) return (CFStringRef)s;
  NSUInteger n = [s length]; unichar *c = malloc((n + 1) * sizeof(unichar));
  [s getCharacters:c range:NSMakeRange(0, n)];
  return (CFStringRef)[(id)CFStringCreateWithCharactersNoCopy(DEFAULT, c, (CFIndex)n, kCFAllocatorMalloc) autorelease];
}
#define SELF real(self)
#define WHOLE(s) CFRangeMake(0, CFStringGetLength(s))
static CFStringEncoding cf_encoding(NSStringEncoding e) { return CFStringConvertNSStringEncodingToEncoding(e); }
static CFLocaleRef locale_or_nil(id l) { return [l isKindOfClass:[NSDictionary class]] ? NULL : (CFLocaleRef)l; }
static NSString *changed(NSString *s, void (^f)(CFMutableStringRef)) { CFMutableStringRef m = CFStringCreateMutableCopy(DEFAULT, 0, real(s)); f(m); NSString *r = (NSString *)CFStringCreateCopy(DEFAULT, m); CFRelease(m); return [r autorelease]; }
static CFLocaleRef current(void) { return (CFLocaleRef)[(id)CFLocaleCopyCurrent() autorelease]; }
static NSError *fail(NSInteger code, NSString *path) { return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:path ? [NSDictionary dictionaryWithObject:path forKey:NSFilePathErrorKey] : nil]; }

// ---- creation

@interface MXEPlaceholderString : NSMutableString {
  long _mutable, _unused[2];
}
@end
@implementation NSString
PLACEHOLDER(NSString, NSMutableString, MXEPlaceholderString)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { return [super init]; }
- (id)initWithCoder:(NSCoder *)c { NSString *s = DECODE(c, NSString, @"NS.string"); if (!s) { NSUInteger n = 0; const uint8_t *b = [c decodeBytesForKey:@"NS.bytes" returnedLength:&n]; return b ? [self initWithBytes:b length:n encoding:NSUTF8StringEncoding] : [self initWithString:@""]; } return [self initWithString:s]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[NSString stringWithString:self] forKey:@"NS.string"]; }
- (NSUInteger)length { _MXEAbstract(self, _cmd); }
- (unichar)characterAtIndex:(NSUInteger)i { _MXEAbstract(self, _cmd); }
- (id)copyWithZone:(NSZone *)z { return (id)CFStringCreateCopy(DEFAULT, SELF); }
- (id)mutableCopyWithZone:(NSZone *)z { return (id)CFStringCreateMutableCopy(DEFAULT, 0, SELF); }
- (CFTypeID)_cfTypeID { return CFStringGetTypeID(); }
- (Class)classForCoder { return [NSString class]; }
- (BOOL)isEqual:(id)o { return o == self || (o && [o isKindOfClass:[NSString class]] && [self isEqualToString:o]); }
- (NSUInteger)hash { return CFStringHashNSString(SELF); }
- (NSString *)description { return self; }
@end

@implementation MXEPlaceholderString
PLACEHOLDER_OBJECT
- (id)_make:(CFStringRef)s { if (!s || !_mutable) return (id)s; id m = (id)CFStringCreateMutableCopy(DEFAULT, 0, s); CFRelease(s); return m; }
- (id)init { return _mutable ? (id)CFStringCreateMutable(DEFAULT, 0) : (id)CFRetain(CFSTR("")); }
- (id)initWithCapacity:(NSUInteger)n { return (id)CFStringCreateMutable(DEFAULT, 0); }
- (id)initWithCharactersNoCopy:(unichar *)c length:(NSUInteger)n freeWhenDone:(BOOL)f { return [self _make:CFStringCreateWithCharactersNoCopy(DEFAULT, c, (CFIndex)n, f ? kCFAllocatorMalloc : kCFAllocatorNull)]; }
- (id)initWithCharacters:(const unichar *)c length:(NSUInteger)n { return [self _make:CFStringCreateWithCharacters(DEFAULT, c, (CFIndex)n)]; }
- (id)initWithUTF8String:(const char *)s { if (!s) _MXERaise(NSInvalidArgumentException, @"*** -[NSString initWithUTF8String:]: NULL cString"); return [self _make:CFStringCreateWithCString(DEFAULT, s, kCFStringEncodingUTF8)]; }
- (id)initWithString:(NSString *)s { CHECK_NIL(s); return _mutable ? (id)CFStringCreateMutableCopy(DEFAULT, 0, real(s)) : [s copy]; }
- (id)initWithFormat:(NSString *)f locale:(id)l arguments:(va_list)a { CHECK_NIL(f); return [self _make:CFStringCreateWithFormatAndArguments(DEFAULT, (CFDictionaryRef)l, (CFStringRef)f, a)]; }
- (id)initWithBytes:(const void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e { return [self _make:CFStringCreateWithBytes(DEFAULT, b, (CFIndex)n, cf_encoding(e), e == NSUnicodeStringEncoding || e == NSUTF32StringEncoding || e == NSUTF8StringEncoding)]; }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e freeWhenDone:(BOOL)f { id s = [self initWithBytes:b length:n encoding:e]; if (f && s) free(b); return s; }
- (id)initWithCString:(const char *)s encoding:(NSStringEncoding)e { return [self _make:CFStringCreateWithCString(DEFAULT, s, cf_encoding(e))]; }
- (id)initWithData:(NSData *)d encoding:(NSStringEncoding)e { return d ? [self initWithBytes:[d bytes] length:[d length] encoding:e] : nil; }
@end

@implementation __NSCFString
CF_OBJECT
- (Class)classForCoder { return _MXEStringIsMutable((CFStringRef)self) ? [NSMutableString class] : [NSString class]; }
- (NSUInteger)hash { return _CFNonObjCHash((CFTypeRef)self); }
- (BOOL)isEqual:(id)o { return o == self || (o && _CFNonObjCEqual((CFTypeRef)self, (CFTypeRef)o)); }
- (id)copyWithZone:(NSZone *)z { return (id)CFStringCreateCopy(DEFAULT, (CFStringRef)self); }
- (NSUInteger)length { return (NSUInteger)_CFStringGetLength2((CFStringRef)self); }
- (unichar)characterAtIndex:(NSUInteger)i { unichar c; if (_CFStringCheckAndGetCharacterAtIndex((CFStringRef)self, (CFIndex)i, &c) != _CFStringErrNone) _MXERaise(NSRangeException, @"-[%@ characterAtIndex:]: Range or index out of bounds", [self class]); return c; }
- (void)getCharacters:(unichar *)to range:(NSRange)r { if (_CFStringCheckAndGetCharacters((CFStringRef)self, cf_range(r), to) != _CFStringErrNone) CHECK_RANGE(r, [self length]); }
#define MUTABLE if (!_MXEStringIsMutable((CFStringRef)self)) _MXERaise(NSInvalidArgumentException, @"Attempt to mutate immutable object with %s", sel_getName(_cmd))
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { MUTABLE; CHECK_NIL(s); CHECK_RANGE(r, [self length]); CFStringReplace((CFMutableStringRef)self, cf_range(r), real(s)); }
- (void)appendString:(NSString *)s { MUTABLE; CHECK_NIL(s); CFStringAppend((CFMutableStringRef)self, real(s)); }
- (void)appendCharacters:(const unichar *)c length:(NSUInteger)n { MUTABLE; CFStringAppendCharacters((CFMutableStringRef)self, c, (CFIndex)n); }
- (const char *)_fastCStringContents:(BOOL)t { return _CFNonObjCStringGetCStringPtr((CFStringRef)self, __CFStringGetEightBitStringEncoding(), t); }
@end
@implementation __NSCFConstantString
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (id)copyWithZone:(NSZone *)z { return self; }
@end

// ---- everything else follows from the characters

@implementation NSString (NSStringExtensionMethods)
+ (id)string { return [[[self alloc] init] autorelease]; }
+ (id)stringWithString:(NSString *)s { return [[[self alloc] initWithString:s] autorelease]; }
+ (id)stringWithCharacters:(const unichar *)c length:(NSUInteger)n { return [[[self alloc] initWithCharacters:c length:n] autorelease]; }
+ (id)stringWithUTF8String:(const char *)s { return [[[self alloc] initWithUTF8String:s] autorelease]; }
+ (id)stringWithFormat:(NSString *)f, ... { va_list a; va_start(a, f); id s = [[self alloc] initWithFormat:f locale:nil arguments:a]; va_end(a); return [s autorelease]; }
+ (id)localizedStringWithFormat:(NSString *)f, ... { va_list a; va_start(a, f); id s = [[self alloc] initWithFormat:f locale:(id)current() arguments:a]; va_end(a); return [s autorelease]; }
+ (id)stringWithCString:(const char *)s encoding:(NSStringEncoding)e { return [[[self alloc] initWithCString:s encoding:e] autorelease]; }
+ (id)stringWithContentsOfURL:(NSURL *)u encoding:(NSStringEncoding)e error:(NSError **)x { return [[[self alloc] initWithContentsOfURL:u encoding:e error:x] autorelease]; }
+ (id)stringWithContentsOfFile:(NSString *)p encoding:(NSStringEncoding)e error:(NSError **)x { return [[[self alloc] initWithContentsOfFile:p encoding:e error:x] autorelease]; }
+ (id)stringWithContentsOfURL:(NSURL *)u usedEncoding:(NSStringEncoding *)e error:(NSError **)x { return [[[self alloc] initWithContentsOfURL:u usedEncoding:e error:x] autorelease]; }
+ (id)stringWithContentsOfFile:(NSString *)p usedEncoding:(NSStringEncoding *)e error:(NSError **)x { return [[[self alloc] initWithContentsOfFile:p usedEncoding:e error:x] autorelease]; }
+ (id)stringWithContentsOfFile:(NSString *)p { return [self stringWithContentsOfFile:p usedEncoding:NULL error:NULL]; }
+ (id)stringWithCString:(const char *)s { return [self stringWithCString:s encoding:NSUTF8StringEncoding]; }
+ (id)stringWithCString:(const char *)s length:(NSUInteger)n { return [[[self alloc] initWithBytes:s length:n encoding:NSUTF8StringEncoding] autorelease]; }
// Subclasses that do not have a way of their own to begin
- (id)initWithCharactersNoCopy:(unichar *)c length:(NSUInteger)n freeWhenDone:(BOOL)f { _MXEAbstract(self, _cmd); }
- (id)initWithCharacters:(const unichar *)c length:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (id)initWithBytes:(const void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e { _MXEAbstract(self, _cmd); }
- (id)initWithBytesNoCopy:(void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e freeWhenDone:(BOOL)f { _MXEAbstract(self, _cmd); }
- (id)initWithUTF8String:(const char *)s { return [self initWithBytes:s length:strlen(s) encoding:NSUTF8StringEncoding]; }
- (id)initWithString:(NSString *)s { return [self initWithBytes:[s UTF8String] length:strlen([s UTF8String]) encoding:NSUTF8StringEncoding]; }
- (id)initWithFormat:(NSString *)f locale:(id)l arguments:(va_list)a { NSString *s = [[NSString alloc] initWithFormat:f locale:l arguments:a]; self = [self initWithString:s]; [s release]; return self; }
- (id)initWithFormat:(NSString *)f arguments:(va_list)a { return [self initWithFormat:f locale:nil arguments:a]; }
- (id)initWithFormat:(NSString *)f, ... { va_list a; va_start(a, f); self = [self initWithFormat:f locale:nil arguments:a]; va_end(a); return self; }
- (id)initWithFormat:(NSString *)f locale:(id)l, ... { va_list a; va_start(a, l); self = [self initWithFormat:f locale:l arguments:a]; va_end(a); return self; }
- (id)initWithData:(NSData *)d encoding:(NSStringEncoding)e { return [self initWithBytes:[d bytes] length:[d length] encoding:e]; }
- (id)initWithCString:(const char *)s encoding:(NSStringEncoding)e { return [self initWithBytes:s length:strlen(s) encoding:e]; }
- (id)initWithContentsOfFile:(NSString *)p encoding:(NSStringEncoding)e error:(NSError **)x {
  NSData *d = [NSData dataWithContentsOfFile:p options:0 error:x]; if (!d) { [self release]; return nil; }
  self = [self initWithData:d encoding:e]; if (!self && x) *x = fail(261, p); return self;
}
- (id)initWithContentsOfURL:(NSURL *)u encoding:(NSStringEncoding)e error:(NSError **)x {
  NSData *d = [NSData dataWithContentsOfURL:u options:0 error:x]; if (!d) { [self release]; return nil; }
  self = [self initWithData:d encoding:e]; if (!self && x) *x = fail(261, nil); return self;
}
- (id)_initWithData:(NSData *)d used:(NSStringEncoding *)e error:(NSError **)x {
  if (!d) { [self release]; return nil; }
  const uint8_t *b = [d bytes]; NSUInteger n = [d length]; NSStringEncoding found = NSUTF8StringEncoding;
  if (n >= 4 && ((b[0] == 0xff && b[1] == 0xfe && !b[2] && !b[3]) || (!b[0] && !b[1] && b[2] == 0xfe && b[3] == 0xff))) found = NSUTF32StringEncoding;
  else if (n >= 2 && ((b[0] == 0xff && b[1] == 0xfe) || (b[0] == 0xfe && b[1] == 0xff))) found = NSUnicodeStringEncoding;
  NSString *s = [[NSString alloc] initWithData:d encoding:found];
  if (!s) { found = NSMacOSRomanStringEncoding; s = [[NSString alloc] initWithData:d encoding:found]; }
  if (e) *e = found; self = [self initWithString:s]; [s release]; return self;
}
- (id)initWithContentsOfURL:(NSURL *)u usedEncoding:(NSStringEncoding *)e error:(NSError **)x { return [self _initWithData:[NSData dataWithContentsOfURL:u options:0 error:x] used:e error:x]; }
- (id)initWithContentsOfFile:(NSString *)p usedEncoding:(NSStringEncoding *)e error:(NSError **)x { return [self _initWithData:[NSData dataWithContentsOfFile:p options:0 error:x] used:e error:x]; }
- (id)initWithContentsOfFile:(NSString *)p { return [self initWithContentsOfFile:p usedEncoding:NULL error:NULL]; }

- (void)getCharacters:(unichar *)to range:(NSRange)r { CHECK_RANGE(r, [self length]); for (NSUInteger i = 0; i < r.length; i++) to[i] = [self characterAtIndex:r.location + i]; }
- (void)getCharacters:(unichar *)to { [self getCharacters:to range:NSMakeRange(0, [self length])]; }
- (NSString *)substringWithRange:(NSRange)r { CHECK_RANGE(r, [self length]); return [(id)CFStringCreateWithSubstring(DEFAULT, SELF, cf_range(r)) autorelease]; }
- (NSString *)substringFromIndex:(NSUInteger)i { NSUInteger n = [self length]; if (i > n) OUT_OF_RANGE(i, n + 1); return [self substringWithRange:NSMakeRange(i, n - i)]; }
- (NSString *)substringToIndex:(NSUInteger)i { return [self substringWithRange:NSMakeRange(0, i)]; }
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r locale:(id)l {
  CHECK_RANGE(r, [self length]); if (!s) return NSOrderedDescending;
  CFLocaleRef c = locale_or_nil(l); return (NSComparisonResult)CFStringCompareWithOptionsAndLocale(SELF, real(s), cf_range(r), (o & ~(NSUInteger)NSLiteralSearch) | (o & NSLiteralSearch ? 0 : kCFCompareNonliteral) | (c ? kCFCompareLocalized : 0), c);
}
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r { return [self compare:s options:o range:r locale:nil]; }
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o { return [self compare:s options:o range:NSMakeRange(0, [self length]) locale:nil]; }
- (NSComparisonResult)compare:(NSString *)s { return [self compare:s options:0]; }
- (NSComparisonResult)caseInsensitiveCompare:(NSString *)s { return [self compare:s options:NSCaseInsensitiveSearch]; }
- (NSComparisonResult)localizedCompare:(NSString *)s { return [self compare:s options:0 range:NSMakeRange(0, [self length]) locale:(id)current()]; }
- (NSComparisonResult)localizedCaseInsensitiveCompare:(NSString *)s { return [self compare:s options:NSCaseInsensitiveSearch range:NSMakeRange(0, [self length]) locale:(id)current()]; }
- (NSComparisonResult)localizedStandardCompare:(NSString *)s { return [self compare:s options:NSCaseInsensitiveSearch | NSNumericSearch | NSWidthInsensitiveSearch | NSForcedOrderingSearch range:NSMakeRange(0, [self length]) locale:(id)current()]; }
- (BOOL)isEqualToString:(NSString *)s { return s == self || (s && [self length] == [s length] && CFStringCompare(SELF, real(s), 0) == kCFCompareEqualTo); }
- (BOOL)hasPrefix:(NSString *)s { CHECK_NIL(s); return [s length] && CFStringHasPrefix(SELF, real(s)); }
- (BOOL)hasSuffix:(NSString *)s { CHECK_NIL(s); return [s length] && CFStringHasSuffix(SELF, real(s)); }
- (NSString *)commonPrefixWithString:(NSString *)s options:(NSStringCompareOptions)o {
  NSUInteger n = MIN([self length], [s length]), i = 0;
  while (i < n) { NSRange r = [self rangeOfComposedCharacterSequenceAtIndex:i]; if (NSMaxRange(r) > n || [[self substringWithRange:r] compare:[s substringWithRange:r] options:o]) break; i = NSMaxRange(r); }
  return [self substringToIndex:i];
}
- (BOOL)containsString:(NSString *)s { return [self rangeOfString:s].length != 0; }
- (BOOL)localizedCaseInsensitiveContainsString:(NSString *)s { return [self rangeOfString:s options:NSCaseInsensitiveSearch range:NSMakeRange(0, [self length]) locale:(NSLocale *)current()].length != 0; }
- (NSRange)localizedStandardRangeOfString:(NSString *)s { return [self rangeOfString:s options:NSCaseInsensitiveSearch | NSDiacriticInsensitiveSearch range:NSMakeRange(0, [self length]) locale:(NSLocale *)current()]; }
- (BOOL)localizedStandardContainsString:(NSString *)s { return [self localizedStandardRangeOfString:s].length != 0; }
- (NSRange)rangeOfString:(NSString *)s { return [self rangeOfString:s options:0]; }
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o { return [self rangeOfString:s options:o range:NSMakeRange(0, [self length])]; }
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r { return [self rangeOfString:s options:o range:r locale:nil]; }
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r locale:(NSLocale *)l {
  CHECK_NIL(s); CHECK_RANGE(r, [self length]);
  if (o & NSRegularExpressionSearch) { NSRange (*f)(id, SEL, id, NSUInteger, NSRange) = (void *)[self methodForSelector:@selector(_rangeOfExpression:options:range:)]; return [self respondsToSelector:@selector(_rangeOfExpression:options:range:)] ? f(self, @selector(_rangeOfExpression:options:range:), s, o, r) : NSMakeRange(NSNotFound, 0); }
  CFRange found;
  return CFStringFindWithOptionsAndLocale(SELF, real(s), cf_range(r), (o & ~(NSUInteger)NSLiteralSearch) | (o & NSLiteralSearch ? 0 : kCFCompareNonliteral) | (l ? kCFCompareLocalized : 0), (CFLocaleRef)l, &found) ? ns_range(found) : NSMakeRange(NSNotFound, 0);
}
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)c { return [self rangeOfCharacterFromSet:c options:0]; }
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)c options:(NSStringCompareOptions)o { return [self rangeOfCharacterFromSet:c options:o range:NSMakeRange(0, [self length])]; }
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)set options:(NSStringCompareOptions)o range:(NSRange)r {
  CHECK_NIL(set); CHECK_RANGE(r, [self length]);
  CFStringRef s = SELF; CFStringInlineBuffer b; CFStringInitInlineBuffer(s, &b, cf_range(r));
  BOOL back = (o & NSBackwardsSearch) != 0;
  for (CFIndex k = 0, n = (CFIndex)r.length; k < n; k++) {
    CFIndex i = back ? n - 1 - k : k, size = 1; UTF32Char c = CFStringGetCharacterFromInlineBuffer(&b, i);
    if (back ? CFUniCharIsSurrogateLowCharacter((UniChar)c) && i > 0 : CFUniCharIsSurrogateHighCharacter((UniChar)c) && i + 1 < n) {
      UniChar x = CFStringGetCharacterFromInlineBuffer(&b, back ? i - 1 : i + 1);
      if (back && CFUniCharIsSurrogateHighCharacter(x)) { c = CFUniCharGetLongCharacterForSurrogatePair(x, (UniChar)c); i--; k++; size = 2; }
      else if (!back && CFUniCharIsSurrogateLowCharacter(x)) { c = CFUniCharGetLongCharacterForSurrogatePair((UniChar)c, x); k++; size = 2; }
    }
    if ([set longCharacterIsMember:c]) return NSMakeRange(r.location + (NSUInteger)i, (NSUInteger)size);
    if (o & NSAnchoredSearch) break;
  }
  return NSMakeRange(NSNotFound, 0);
}
- (NSRange)rangeOfComposedCharacterSequenceAtIndex:(NSUInteger)i { NSUInteger n = [self length]; if (i >= n) OUT_OF_RANGE(i, n); return ns_range(CFStringGetRangeOfComposedCharactersAtIndex(SELF, (CFIndex)i)); }
- (NSRange)rangeOfComposedCharacterSequencesForRange:(NSRange)r {
  CHECK_RANGE(r, [self length]);
  if (!r.length) return r.location < [self length] ? NSMakeRange([self rangeOfComposedCharacterSequenceAtIndex:r.location].location, 0) : r;
  return NSUnionRange([self rangeOfComposedCharacterSequenceAtIndex:r.location], [self rangeOfComposedCharacterSequenceAtIndex:NSMaxRange(r) - 1]);
}
- (NSString *)stringByAppendingString:(NSString *)s { CHECK_NIL(s); return changed(self, ^(CFMutableStringRef m) { CFStringAppend(m, real(s)); }); }
- (NSString *)stringByAppendingFormat:(NSString *)f, ... { COLLECT_FORMAT(f, text); return [self stringByAppendingString:text]; }
- (double)doubleValue { return CFStringGetDoubleValue(SELF); }
- (float)floatValue { return (float)[self doubleValue]; }
- (long long)longLongValue {
  CFStringRef s = SELF; CFStringInlineBuffer b; CFIndex n = CFStringGetLength(s), i = 0; CFStringInitInlineBuffer(s, &b, CFRangeMake(0, n));
  while (i < n && CFUniCharIsMemberOf(CFStringGetCharacterFromInlineBuffer(&b, i), kCFUniCharWhitespaceAndNewlineCharacterSet)) i++;
  UniChar c = CFStringGetCharacterFromInlineBuffer(&b, i); BOOL minus = c == '-'; if (c == '-' || c == '+') i++;
  long long v = 0;
  for (; i < n && (c = CFStringGetCharacterFromInlineBuffer(&b, i)) >= '0' && c <= '9'; i++)
    if (__builtin_mul_overflow(v, 10, &v) || (minus ? __builtin_sub_overflow(v, c - '0', &v) : __builtin_add_overflow(v, c - '0', &v))) return minus ? LLONG_MIN : LLONG_MAX;
  return v;
}
- (NSInteger)integerValue { return [self longLongValue]; }
- (int)intValue { long long v = [self longLongValue]; return v > INT_MAX ? INT_MAX : v < INT_MIN ? INT_MIN : (int)v; }
- (BOOL)boolValue {
  NSUInteger n = [self length], i = 0;
  while (i < n && CFUniCharIsMemberOf([self characterAtIndex:i], kCFUniCharWhitespaceAndNewlineCharacterSet)) i++;
  if (i < n && ([self characterAtIndex:i] == '-' || [self characterAtIndex:i] == '+')) i++;
  while (i < n && [self characterAtIndex:i] == '0') i++;
  if (i >= n) return NO;
  unichar c = [self characterAtIndex:i]; return (c >= '1' && c <= '9') || c == 'Y' || c == 'y' || c == 'T' || c == 't';
}
#define CASE(name, function) \
  - (NSString *)name##String { return changed(self, ^(CFMutableStringRef m) { function(m, NULL); }); } \
  - (NSString *)name##StringWithLocale:(NSLocale *)l { return changed(self, ^(CFMutableStringRef m) { function(m, (CFLocaleRef)l); }); }
CASE(uppercase, CFStringUppercase) CASE(lowercase, CFStringLowercase) CASE(capitalized, CFStringCapitalize)
- (NSString *)localizedUppercaseString { return [self uppercaseStringWithLocale:(NSLocale *)current()]; }
- (NSString *)localizedLowercaseString { return [self lowercaseStringWithLocale:(NSLocale *)current()]; }
- (NSString *)localizedCapitalizedString { return [self capitalizedStringWithLocale:(NSLocale *)current()]; }
- (void)getLineStart:(NSUInteger *)a end:(NSUInteger *)b contentsEnd:(NSUInteger *)c forRange:(NSRange)r { CHECK_RANGE(r, [self length]); CFStringGetLineBounds(SELF, cf_range(r), (CFIndex *)a, (CFIndex *)b, (CFIndex *)c); }
- (void)getParagraphStart:(NSUInteger *)a end:(NSUInteger *)b contentsEnd:(NSUInteger *)c forRange:(NSRange)r { CHECK_RANGE(r, [self length]); CFStringGetParagraphBounds(SELF, cf_range(r), (CFIndex *)a, (CFIndex *)b, (CFIndex *)c); }
- (NSRange)lineRangeForRange:(NSRange)r { NSUInteger a, b; [self getLineStart:&a end:&b contentsEnd:NULL forRange:r]; return NSMakeRange(a, b - a); }
- (NSRange)paragraphRangeForRange:(NSRange)r { NSUInteger a, b; [self getParagraphStart:&a end:&b contentsEnd:NULL forRange:r]; return NSMakeRange(a, b - a); }
- (void)enumerateSubstringsInRange:(NSRange)r options:(NSStringEnumerationOptions)o usingBlock:(void (^)(NSString *, NSRange, NSRange, BOOL *))f {
  CHECK_RANGE(r, [self length]);
  NSUInteger kind = o & 0xff, i = r.location, end = NSMaxRange(r), n = 0, room = 0; NSRange (*parts)[2] = NULL;
  while (i < end) {
    NSRange part, whole;
    if (kind <= 1) { NSUInteger a, b, c; NSRange at = NSMakeRange(i, 0); if (kind) [self getParagraphStart:&a end:&b contentsEnd:&c forRange:at]; else [self getLineStart:&a end:&b contentsEnd:&c forRange:at]; b = MIN(b, end); part = NSMakeRange(i, MIN(c, end) - i); whole = NSMakeRange(i, b - i); }
    else if (kind == 2) part = whole = NSMakeRange(i, MIN(NSMaxRange([self rangeOfComposedCharacterSequenceAtIndex:i]), end) - i);
    else {
      // Words: letters and digits, with a single mark between them.
      NSUInteger s = i, e;
#define WORD(k) ((k) < end && CFUniCharIsMemberOf([self characterAtIndex:k], kCFUniCharAlphaNumericCharacterSet))
      if (kind == 3) { while (s < end && !WORD(s)) s++; for (e = s; WORD(e) || (e > s && WORD(e + 1) && e < end && ([self characterAtIndex:e] == '\'' || [self characterAtIndex:e] == 0x2019 || [self characterAtIndex:e] == '.')); e++) {} if (s == e) break; }
      else { for (e = s; e < end;) { unichar c = [self characterAtIndex:e++]; if ((c == '.' || c == '!' || c == '?' || c == 0x3002) && (e >= end || CFUniCharIsMemberOf([self characterAtIndex:e], kCFUniCharWhitespaceAndNewlineCharacterSet))) break; } while (e < end && CFUniCharIsMemberOf([self characterAtIndex:e], kCFUniCharWhitespaceAndNewlineCharacterSet)) e++; }
      part = NSMakeRange(s, e - s); whole = NSMakeRange(i, e - i);
    }
    if (n == room) parts = realloc(parts, (room = room * 2 + 16) * sizeof *parts);
    parts[n][0] = part; parts[n++][1] = whole; i = MAX(NSMaxRange(whole), i + 1);
  }
  BOOL stop = NO;
  for (NSUInteger k = 0; k < n && !stop; k++) { NSRange *p = parts[o & NSStringEnumerationReverse ? n - 1 - k : k]; f(o & NSStringEnumerationSubstringNotRequired ? nil : [self substringWithRange:p[0]], p[0], p[1], &stop); }
  free(parts);
}
- (void)enumerateLinesUsingBlock:(void (^)(NSString *, BOOL *))f { [self enumerateSubstringsInRange:NSMakeRange(0, [self length]) options:NSStringEnumerationByLines usingBlock:^(NSString *s, NSRange a, NSRange b, BOOL *stop) { f(s, stop); }]; }

// ---- encodings

- (const char *)cStringUsingEncoding:(NSStringEncoding)e {
  CFStringRef s = SELF; CFStringEncoding c = cf_encoding(e);
  const char *p = [self isKindOfClass:[__NSCFConstantString class]] ? CFStringGetCStringPtr(s, c) : NULL; if (p) return p;
  CFIndex n = 0; if (CFStringGetBytes(s, WHOLE(s), c, 0, false, NULL, 0, &n) != CFStringGetLength(s)) return NULL;
  NSMutableData *d = [NSMutableData dataWithLength:(NSUInteger)n + 4]; CFStringGetBytes(s, WHOLE(s), c, 0, false, [d mutableBytes], n, NULL); return [d mutableBytes];
}
- (const char *)UTF8String {
  const char *p = [self cStringUsingEncoding:NSUTF8StringEncoding]; if (p) return p;
  // Half a surrogate pair has no place in UTF-8.
  CFStringRef s = SELF; CFIndex n = 0; CFStringGetBytes(s, WHOLE(s), kCFStringEncodingUTF8, '?', false, NULL, 0, &n);
  NSMutableData *d = [NSMutableData dataWithLength:(NSUInteger)n + 1]; CFStringGetBytes(s, WHOLE(s), kCFStringEncodingUTF8, '?', false, [d mutableBytes], n, NULL); return [d mutableBytes];
}
- (const char *)cString { return [self cStringUsingEncoding:NSUTF8StringEncoding]; }
- (const char *)lossyCString { return [self UTF8String]; }
- (NSUInteger)cStringLength { return strlen([self UTF8String]); }
- (void)getCString:(char *)to { strcpy(to, [self UTF8String]); }
- (void)getCString:(char *)to maxLength:(NSUInteger)n { [self getCString:to maxLength:n + 1 encoding:NSUTF8StringEncoding]; }
- (NSStringEncoding)fastestEncoding { return CFStringConvertEncodingToNSStringEncoding(CFStringGetFastestEncoding(SELF)); }
- (NSStringEncoding)smallestEncoding { return CFStringConvertEncodingToNSStringEncoding(CFStringGetSmallestEncoding(SELF)); }
- (NSData *)dataUsingEncoding:(NSStringEncoding)e allowLossyConversion:(BOOL)lossy { return [(id)CFStringCreateExternalRepresentation(DEFAULT, SELF, cf_encoding(e), lossy ? (e == NSASCIIStringEncoding || e == NSUTF8StringEncoding || e == NSISOLatin1StringEncoding ? '?' : 0xff) : 0) autorelease]; }
- (NSData *)dataUsingEncoding:(NSStringEncoding)e { return [self dataUsingEncoding:e allowLossyConversion:NO]; }
- (BOOL)canBeConvertedToEncoding:(NSStringEncoding)e { CFStringRef s = SELF; CFIndex n; return CFStringGetBytes(s, WHOLE(s), cf_encoding(e), 0, false, NULL, 0, &n) == CFStringGetLength(s); }
- (BOOL)getCString:(char *)to maxLength:(NSUInteger)n encoding:(NSStringEncoding)e { return CFStringGetCString(SELF, to, (CFIndex)n, cf_encoding(e)); }
- (BOOL)getBytes:(void *)to maxLength:(NSUInteger)n usedLength:(NSUInteger *)used encoding:(NSStringEncoding)e options:(NSStringEncodingConversionOptions)o range:(NSRange)r remainingRange:(NSRange *)left {
  CHECK_RANGE(r, [self length]); CFIndex u = 0, k = CFStringGetBytes(SELF, cf_range(r), cf_encoding(e), o & NSStringEncodingConversionAllowLossy ? '?' : 0, (o & NSStringEncodingConversionExternalRepresentation) != 0, to, to ? (CFIndex)n : 0, &u);
  if (used) *used = (NSUInteger)u; if (left) *left = NSMakeRange(r.location + (NSUInteger)k, r.length - (NSUInteger)k); return k > 0 || !r.length;
}
- (NSUInteger)maximumLengthOfBytesUsingEncoding:(NSStringEncoding)e { return (NSUInteger)CFStringGetMaximumSizeForEncoding((CFIndex)[self length], cf_encoding(e)); }
- (NSUInteger)lengthOfBytesUsingEncoding:(NSStringEncoding)e { CFStringRef s = SELF; CFIndex n = 0; return CFStringGetBytes(s, WHOLE(s), cf_encoding(e), 0, false, NULL, 0, &n) == CFStringGetLength(s) ? (NSUInteger)n : 0; }
+ (NSStringEncoding)defaultCStringEncoding { return CFStringConvertEncodingToNSStringEncoding(CFStringGetSystemEncoding()); }
+ (const NSStringEncoding *)availableStringEncodings {
  static NSStringEncoding *all; static dispatch_once_t once;
  dispatch_once(&once, ^{ const CFStringEncoding *l = CFStringGetListOfAvailableEncodings(); NSUInteger n = 0; while (l[n] != kCFStringEncodingInvalidId) n++; all = calloc(n + 1, sizeof *all); for (NSUInteger i = 0; i < n; i++) all[i] = CFStringConvertEncodingToNSStringEncoding(l[i]); });
  return all;
}
+ (NSString *)localizedNameOfStringEncoding:(NSStringEncoding)e { CFStringRef n = CFStringGetNameOfEncoding(cf_encoding(e)); return n ? (NSString *)n : @""; }

// ---- pieces

- (NSArray *)componentsSeparatedByString:(NSString *)s { CHECK_NIL(s); return [s length] ? [(id)CFStringCreateArrayBySeparatingStrings(DEFAULT, SELF, real(s)) autorelease] : [NSArray arrayWithObject:[[self copy] autorelease]]; }
- (NSArray *)componentsSeparatedByCharactersInSet:(NSCharacterSet *)set {
  NSMutableArray *out = [NSMutableArray array]; NSUInteger n = [self length], at = 0;
  for (;;) { NSRange r = [self rangeOfCharacterFromSet:set options:0 range:NSMakeRange(at, n - at)]; if (!r.length) break; [out addObject:[self substringWithRange:NSMakeRange(at, r.location - at)]]; at = NSMaxRange(r); }
  [out addObject:[self substringFromIndex:at]]; return out;
}
- (NSString *)stringByTrimmingCharactersInSet:(NSCharacterSet *)set {
  NSCharacterSet *other = [set invertedSet]; NSRange a = [self rangeOfCharacterFromSet:other]; if (!a.length) return @"";
  return [self substringWithRange:NSUnionRange(a, [self rangeOfCharacterFromSet:other options:NSBackwardsSearch])];
}
- (NSString *)stringByPaddingToLength:(NSUInteger)n withString:(NSString *)p startingAtIndex:(NSUInteger)i { return changed(self, ^(CFMutableStringRef m) { CFStringPad(m, (CFStringRef)p, (CFIndex)n, (CFIndex)i); }); }
- (NSString *)stringByFoldingWithOptions:(NSStringCompareOptions)o locale:(NSLocale *)l { return changed(self, ^(CFMutableStringRef m) { CFStringFold(m, o, (CFLocaleRef)l); }); }
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a withString:(NSString *)b options:(NSStringCompareOptions)o range:(NSRange)r { NSMutableString *m = [[self mutableCopy] autorelease]; return [m replaceOccurrencesOfString:a withString:b options:o range:r] ? [[m copy] autorelease] : [[self copy] autorelease]; }
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a withString:(NSString *)b { return [self stringByReplacingOccurrencesOfString:a withString:b options:0 range:NSMakeRange(0, [self length])]; }
- (NSString *)stringByReplacingCharactersInRange:(NSRange)r withString:(NSString *)s { CHECK_RANGE(r, [self length]); CHECK_NIL(s); return changed(self, ^(CFMutableStringRef m) { CFStringReplace(m, cf_range(r), real(s)); }); }
- (NSString *)stringByApplyingTransform:(NSString *)t reverse:(BOOL)rev { __block BOOL ok; NSString *s = changed(self, ^(CFMutableStringRef m) { ok = CFStringTransform(m, NULL, (CFStringRef)t, rev); }); return ok ? s : nil; }
#define NORMAL(name, form) - (NSString *)name { return changed(self, ^(CFMutableStringRef m) { CFStringNormalize(m, form); }); }
NORMAL(decomposedStringWithCanonicalMapping, kCFStringNormalizationFormD) NORMAL(precomposedStringWithCanonicalMapping, kCFStringNormalizationFormC)
NORMAL(decomposedStringWithCompatibilityMapping, kCFStringNormalizationFormKD) NORMAL(precomposedStringWithCompatibilityMapping, kCFStringNormalizationFormKC)
- (NSString *)stringByAddingPercentEncodingWithAllowedCharacters:(NSCharacterSet *)set {
  const char *p = [self UTF8String]; NSUInteger n = strlen(p), k = 0; char *out = malloc(n * 3 + 1);
  for (NSUInteger i = 0; i < n; i++) { unsigned char c = (unsigned char)p[i]; if (c < 128 && [set characterIsMember:c]) out[k++] = (char)c; else k += (NSUInteger)sprintf(out + k, "%%%02X", c); }
  NSString *s = [[[NSString alloc] initWithBytes:out length:k encoding:NSASCIIStringEncoding] autorelease]; free(out); return s;
}
- (NSString *)stringByReplacingPercentEscapesUsingEncoding:(NSStringEncoding)e {
  const char *p = [self UTF8String]; NSUInteger n = strlen(p), k = 0; char *out = malloc(n + 1);
  for (NSUInteger i = 0; i < n; i++) {
    if (p[i] != '%') { out[k++] = p[i]; continue; }
    int v = 0, j; for (j = 1; j < 3; j++) { char c = p[i + (NSUInteger)j]; int d = c >= '0' && c <= '9' ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : -1; if (d < 0) break; v = v * 16 + d; }
    if (j < 3) { free(out); return nil; }
    out[k++] = (char)v; i += 2;
  }
  NSString *s = [[[NSString alloc] initWithBytes:out length:k encoding:e] autorelease]; free(out); return s;
}
- (NSString *)stringByRemovingPercentEncoding { return [self stringByReplacingPercentEscapesUsingEncoding:NSUTF8StringEncoding]; }
- (NSString *)stringByAddingPercentEscapesUsingEncoding:(NSStringEncoding)e { return [(id)CFURLCreateStringByAddingPercentEscapes(DEFAULT, SELF, NULL, NULL, cf_encoding(e)) autorelease]; }
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a encoding:(NSStringEncoding)e error:(NSError **)x { NSData *d = [self dataUsingEncoding:e]; if (!d) { if (x) *x = fail(517, p); return NO; } return [d writeToFile:p options:a ? NSDataWritingAtomic : 0 error:x]; }
- (BOOL)writeToURL:(NSURL *)u atomically:(BOOL)a encoding:(NSStringEncoding)e error:(NSError **)x { NSData *d = [self dataUsingEncoding:e]; if (!d) { if (x) *x = fail(517, nil); return NO; } return [d writeToURL:u options:a ? NSDataWritingAtomic : 0 error:x]; }
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a { return [self writeToFile:p atomically:a encoding:NSUTF8StringEncoding error:NULL]; }
- (id)propertyList { return [(id)CFPropertyListCreateWithData(DEFAULT, (CFDataRef)[self dataUsingEncoding:NSUTF8StringEncoding], 0, NULL, NULL) autorelease]; }
- (NSDictionary *)propertyListFromStringsFileFormat { id p = [self propertyList]; return [p isKindOfClass:[NSDictionary class]] ? p : nil; }

// What CoreFoundation asks of strings that are not its own
- (BOOL)_encodingCantBeStoredInEightBitCFString { return YES; }
- (BOOL)_getCString:(char *)b maxLength:(NSUInteger)n encoding:(UInt32)e { return CFStringGetCString(SELF, b, (CFIndex)n + 1, e); }
- (UInt32)_fastestEncodingInCFStringEncoding { return kCFStringEncodingUnicode; }
- (UInt32)_smallestEncodingInCFStringEncoding { return CFStringGetSmallestEncoding(SELF); }
- (NSString *)_createSubstringWithRange:(NSRange)r { return [[self substringWithRange:r] retain]; }
- (const unichar *)_fastCharacterContents { return NULL; }
- (const char *)_fastCStringContents:(BOOL)t { return NULL; }
@end

@implementation NSMutableString
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { _MXEAbstract(self, _cmd); }
- (Class)classForCoder { return [NSMutableString class]; }
@end
@implementation NSMutableString (NSMutableStringExtensionMethods)
+ (id)stringWithCapacity:(NSUInteger)n { return [[[self alloc] initWithCapacity:n] autorelease]; }
- (id)initWithCapacity:(NSUInteger)n { return [self init]; }
- (void)insertString:(NSString *)s atIndex:(NSUInteger)i { [self replaceCharactersInRange:NSMakeRange(i, 0) withString:s]; }
- (void)deleteCharactersInRange:(NSRange)r { [self replaceCharactersInRange:r withString:@""]; }
- (void)appendString:(NSString *)s { [self replaceCharactersInRange:NSMakeRange([self length], 0) withString:s]; }
- (void)appendFormat:(NSString *)f, ... { COLLECT_FORMAT(f, text); [self appendString:text]; }
- (void)setString:(NSString *)s { CHECK_NIL(s); s = [[s copy] autorelease]; [self replaceCharactersInRange:NSMakeRange(0, [self length]) withString:s]; }
- (NSUInteger)replaceOccurrencesOfString:(NSString *)a withString:(NSString *)b options:(NSStringCompareOptions)o range:(NSRange)r {
  CHECK_NIL(a); CHECK_NIL(b); CHECK_RANGE(r, [self length]);
  if (o & NSRegularExpressionSearch) return [self respondsToSelector:@selector(_replaceExpression:with:options:range:)] ? ((NSUInteger (*)(id, SEL, id, id, NSUInteger, NSRange))objc_msgSend)(self, @selector(_replaceExpression:with:options:range:), a, b, o, r) : 0;
  if (![a length]) return 0;
  CFMutableStringRef m = CFStringCreateMutableCopy(DEFAULT, 0, SELF); CFIndex n = CFStringFindAndReplace(m, real(a), real(b), cf_range(r), (o & ~(NSUInteger)NSLiteralSearch) | (o & NSLiteralSearch ? 0 : kCFCompareNonliteral));
  if (n > 0) [self setString:(NSString *)m];
  CFRelease(m); return (NSUInteger)n;
}
- (BOOL)applyTransform:(NSString *)t reverse:(BOOL)rev range:(NSRange)r updatedRange:(NSRange *)u {
  CHECK_RANGE(r, [self length]); CFMutableStringRef m = CFStringCreateMutableCopy(DEFAULT, 0, SELF); CFRange c = cf_range(r); BOOL ok = CFStringTransform(m, &c, (CFStringRef)t, rev);
  if (ok) { [self setString:(NSString *)m]; if (u) *u = ns_range(c); }
  CFRelease(m); return ok;
}
- (void)_change:(void (^)(CFMutableStringRef))f { [self setString:changed(self, f)]; }
- (void)_cfAppendCString:(const unsigned char *)c length:(NSInteger)n { NSString *s = [[NSString alloc] initWithBytes:c length:(NSUInteger)n encoding:NSUTF8StringEncoding]; if (s) [self appendString:s]; [s release]; }
- (void)appendCharacters:(const unichar *)c length:(NSUInteger)n { NSString *s = [[NSString alloc] initWithCharacters:c length:n]; [self appendString:s]; [s release]; }
- (void)_cfCapitalize:(const void *)l { [self _change:^(CFMutableStringRef m) { CFStringCapitalize(m, l); }]; }
- (void)_cfLowercase:(const void *)l { [self _change:^(CFMutableStringRef m) { CFStringLowercase(m, l); }]; }
- (void)_cfUppercase:(const void *)l { [self _change:^(CFMutableStringRef m) { CFStringUppercase(m, l); }]; }
- (void)_cfNormalize:(CFIndex)f { [self _change:^(CFMutableStringRef m) { CFStringNormalize(m, f); }]; }
- (void)_cfPad:(CFStringRef)s length:(uint32_t)n padIndex:(uint32_t)i { [self _change:^(CFMutableStringRef m) { CFStringPad(m, s, n, i); }]; }
- (void)_cfTrim:(CFStringRef)s { [self _change:^(CFMutableStringRef m) { CFStringTrim(m, s); }]; }
- (void)_cfTrimWS { [self _change:^(CFMutableStringRef m) { CFStringTrimWhitespace(m); }]; }
@end

// ---- paths

@implementation NSString (NSStringPathExtensions)
static NSString *without_slashes(NSString *s) { NSUInteger n = [s length]; while (n > 1 && [s characterAtIndex:n - 1] == '/') n--; return n == [s length] ? s : [s substringToIndex:n]; }
+ (NSString *)pathWithComponents:(NSArray *)a { NSString *p = @""; for (NSString *s in a) p = [p stringByAppendingPathComponent:s]; return p; }
- (NSArray *)pathComponents {
  NSMutableArray *out = [NSMutableArray array]; NSUInteger n = [self length]; if (!n) return out;
  if ([self characterAtIndex:0] == '/') [out addObject:@"/"];
  for (NSString *s in [self componentsSeparatedByString:@"/"]) if ([s length]) [out addObject:s];
  if (n > 1 && [self characterAtIndex:n - 1] == '/' && [out count] > 1) [out addObject:@"/"];
  return out;
}
- (BOOL)isAbsolutePath { return [self length] && ([self characterAtIndex:0] == '/' || [self characterAtIndex:0] == '~'); }
- (NSString *)lastPathComponent { NSString *s = without_slashes(self); NSRange r = [s rangeOfString:@"/" options:NSBackwardsSearch | NSLiteralSearch]; return !r.length || [s length] == 1 ? [[s copy] autorelease] : [s substringFromIndex:r.location + 1]; }
- (NSString *)stringByDeletingLastPathComponent { NSString *s = without_slashes(self); NSRange r = [s rangeOfString:@"/" options:NSBackwardsSearch | NSLiteralSearch]; return !r.length ? @"" : r.location == 0 ? @"/" : without_slashes([s substringToIndex:r.location]); }
- (NSString *)stringByAppendingPathComponent:(NSString *)s {
  CHECK_NIL(s); NSString *a = without_slashes(self), *b = s; NSUInteger i = 0, n = [s length];
  if ([a length]) { while (i < n && [s characterAtIndex:i] == '/') i++; b = [s substringFromIndex:i]; }
  b = without_slashes(b); if (![a length]) return b; if (![b length]) return a;
  return [a isEqualToString:@"/"] ? [a stringByAppendingString:b] : [NSString stringWithFormat:@"%@/%@", a, b];
}
- (NSString *)pathExtension {
  NSString *l = [self lastPathComponent]; NSRange r = [l rangeOfString:@"." options:NSBackwardsSearch | NSLiteralSearch];
  if (!r.length || r.location == 0 || NSMaxRange(r) == [l length]) return @"";
  NSString *e = [l substringFromIndex:NSMaxRange(r)]; return [e rangeOfString:@" " options:NSLiteralSearch].length ? @"" : e;
}
- (NSString *)stringByDeletingPathExtension { NSString *s = without_slashes(self); NSUInteger n = [[s pathExtension] length]; return n ? [s substringToIndex:[s length] - n - 1] : [[s copy] autorelease]; }
- (NSString *)stringByAppendingPathExtension:(NSString *)e { CHECK_NIL(e); return [NSString stringWithFormat:@"%@.%@", without_slashes(self), e]; }
static NSString *home_of(NSString *user) {
  if (!user) { NSURL *u = [(id)CFCopyHomeDirectoryURL() autorelease]; NSString *p = [(id)CFURLCopyFileSystemPath((CFURLRef)u, kCFURLPOSIXPathStyle) autorelease]; return p; }
  struct passwd *p = getpwnam([user UTF8String]); return p && p->pw_dir ? [NSString stringWithUTF8String:p->pw_dir] : nil;
}
- (NSString *)stringByExpandingTildeInPath {
  if (![self length] || [self characterAtIndex:0] != '~') return without_slashes(self);
  NSRange r = [self rangeOfString:@"/" options:NSLiteralSearch]; NSUInteger e = r.length ? r.location : [self length];
  NSString *h = home_of(e > 1 ? [self substringWithRange:NSMakeRange(1, e - 1)] : nil); return h ? [h stringByAppendingPathComponent:[self substringFromIndex:e]] : self;
}
- (NSString *)stringByAbbreviatingWithTildeInPath { NSString *h = home_of(nil), *s = without_slashes(self); return !h ? s : [s isEqualToString:h] ? @"~" : [s hasPrefix:[h stringByAppendingString:@"/"]] ? [@"~" stringByAppendingString:[s substringFromIndex:[h length]]] : s; }
- (NSString *)stringByStandardizingPath {
  NSString *s = [self stringByExpandingTildeInPath]; BOOL absolute = [s isAbsolutePath]; NSMutableArray *out = [NSMutableArray array];
  for (NSString *p in [s pathComponents]) {
    if ([p isEqualToString:@"."] || ([p isEqualToString:@"/"] && [out count])) continue;
    if (absolute && [p isEqualToString:@".."]) { if ([out count] > 1) [out removeLastObject]; continue; }
    [out addObject:p];
  }
  s = [NSString pathWithComponents:out];
  if ([s hasPrefix:@"/private/"]) { NSString *t = [s substringFromIndex:8]; if (access([t fileSystemRepresentation], F_OK) == 0) return t; }
  return s;
}
- (NSString *)stringByResolvingSymlinksInPath { NSString *s = [self stringByExpandingTildeInPath]; if (![s isAbsolutePath]) return [s stringByStandardizingPath]; char *p = realpath([s fileSystemRepresentation], NULL); NSString *r = p ? [NSString stringWithUTF8String:p] : s; free(p); return [r stringByStandardizingPath]; }
- (NSArray *)stringsByAppendingPaths:(NSArray *)a { NSMutableArray *out = [NSMutableArray array]; for (NSString *s in a) [out addObject:[self stringByAppendingPathComponent:s]]; return out; }
- (BOOL)getFileSystemRepresentation:(char *)to maxLength:(NSUInteger)n { return CFStringGetFileSystemRepresentation(SELF, to, (CFIndex)n); }
- (const char *)fileSystemRepresentation {
  NSUInteger n = (NSUInteger)CFStringGetMaximumSizeOfFileSystemRepresentation(SELF); NSMutableData *d = [NSMutableData dataWithLength:n + 1];
  if (![self getFileSystemRepresentation:[d mutableBytes] maxLength:n]) _MXERaise(NSCharacterConversionException, @"unable to allocate memory for length (%lu)", (unsigned long)n);
  return [d mutableBytes];
}
@end

// ---- sets of characters: one of Unicode's, or a bitmap for each plane

@interface MXECharacterSet : NSMutableCharacterSet {
@public
  uint32_t _known; BOOL _inverted, _mutable; uint8_t *_planes[17];
}
@end
@implementation MXECharacterSet
- (void)dealloc { for (int i = 0; i < 17; i++) free(_planes[i]); [super dealloc]; }
- (id)init { return [super init]; }
- (BOOL)longCharacterIsMember:(UTF32Char)c {
  if (c > 0x10ffff) return NO;
  BOOL in; if (_known) in = CFUniCharIsMemberOf(c, _known); else { uint8_t *p = _planes[c >> 16]; in = p && p[(c & 0xffff) >> 3] >> (c & 7) & 1; }
  return in != _inverted;
}
- (uint8_t *)_plane:(int)i { if (!_planes[i]) _planes[i] = calloc(1, 8192); return _planes[i]; }
// Before the first change the set becomes a list of its characters.
- (void)_own {
  if (!_mutable) _MXERaise(NSInvalidArgumentException, @"Attempt to mutate immutable object with %@", @"a character set method");
  if (!_known && !_inverted) return;
  uint8_t *n[17]; for (UTF32Char p = 0; p < 17; p++) { n[p] = calloc(1, 8192); for (UTF32Char c = 0; c < 65536; c++) if ([self longCharacterIsMember:p << 16 | c]) n[p][c >> 3] |= 1 << (c & 7); }
  for (int i = 0; i < 17; i++) { free(_planes[i]); _planes[i] = n[i]; }
  _known = 0; _inverted = NO;
}
- (void)_set:(UTF32Char)c to:(BOOL)on { uint8_t *p = [self _plane:(int)(c >> 16)] + ((c & 0xffff) >> 3); if (on) *p |= 1 << (c & 7); else *p &= ~(1 << (c & 7)); }
- (void)_range:(NSRange)r to:(BOOL)on { if (NSMaxRange(r) > 0x110000) _MXERaise(NSInvalidArgumentException, @"the range is not one of characters"); [self _own]; for (NSUInteger c = r.location; c < NSMaxRange(r); c++) [self _set:(UTF32Char)c to:on]; }
- (void)_string:(NSString *)s to:(BOOL)on {
  [self _own]; NSUInteger n = [s length];
  for (NSUInteger i = 0; i < n; i++) { UTF32Char c = [s characterAtIndex:i]; if (CFUniCharIsSurrogateHighCharacter((UniChar)c) && i + 1 < n && CFUniCharIsSurrogateLowCharacter([s characterAtIndex:i + 1])) c = CFUniCharGetLongCharacterForSurrogatePair((UniChar)c, [s characterAtIndex:++i]); [self _set:c to:on]; }
}
- (void)addCharactersInRange:(NSRange)r { [self _range:r to:YES]; }
- (void)removeCharactersInRange:(NSRange)r { [self _range:r to:NO]; }
- (void)addCharactersInString:(NSString *)s { [self _string:s to:YES]; }
- (void)removeCharactersInString:(NSString *)s { [self _string:s to:NO]; }
- (void)_with:(NSCharacterSet *)o union:(BOOL)u {
  [self _own];
  for (UTF32Char p = 0; p < 17; p++) {
    if (!_planes[p] && (!u || ![o hasMemberInPlane:(uint8_t)p])) continue;
    uint8_t *b = [self _plane:(int)p]; for (UTF32Char c = 0; c < 65536; c++) { BOOL in = [o longCharacterIsMember:p << 16 | c]; if (u && in) b[c >> 3] |= 1 << (c & 7); else if (!u && !in) b[c >> 3] &= ~(1 << (c & 7)); }
  }
}
- (void)formUnionWithCharacterSet:(NSCharacterSet *)o { [self _with:o union:YES]; }
- (void)formIntersectionWithCharacterSet:(NSCharacterSet *)o { [self _with:o union:NO]; }
- (void)invert { if (!_mutable) [self _own]; _inverted = !_inverted; }
- (id)_copy:(BOOL)m { MXECharacterSet *c = [[MXECharacterSet alloc] init]; c->_known = _known; c->_inverted = _inverted; c->_mutable = m; for (int i = 0; i < 17; i++) if (_planes[i]) { c->_planes[i] = malloc(8192); memcpy(c->_planes[i], _planes[i], 8192); } return c; }
- (id)copyWithZone:(NSZone *)z { return _mutable ? [self _copy:NO] : [self retain]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [self _copy:YES]; }
- (NSCharacterSet *)invertedSet { MXECharacterSet *c = [self _copy:NO]; c->_inverted = !_inverted; return [c autorelease]; }
@end
@implementation NSCharacterSet
+ (id)_make { MXECharacterSet *s = [[[MXECharacterSet alloc] init] autorelease]; s->_mutable = YES; return s; }
+ (id)_finish:(MXECharacterSet *)s { s->_mutable = [self isSubclassOfClass:[NSMutableCharacterSet class]]; return s; }
+ (id)allocWithZone:(NSZone *)z { if (self != [NSCharacterSet class] && self != [NSMutableCharacterSet class]) return [super allocWithZone:z]; MXECharacterSet *s = [MXECharacterSet allocWithZone:z]; s->_mutable = self == [NSMutableCharacterSet class]; return s; }
+ (id)_known:(uint32_t)k { MXECharacterSet *s = [self _make]; s->_known = k; return [self _finish:s]; }
#define KNOWN(name, k) + (NSCharacterSet *)name { return [self _known:k]; }
KNOWN(controlCharacterSet, kCFUniCharControlAndFormatterCharacterSet) KNOWN(whitespaceCharacterSet, kCFUniCharWhitespaceCharacterSet) KNOWN(whitespaceAndNewlineCharacterSet, kCFUniCharWhitespaceAndNewlineCharacterSet)
KNOWN(decimalDigitCharacterSet, kCFUniCharDecimalDigitCharacterSet) KNOWN(letterCharacterSet, kCFUniCharLetterCharacterSet) KNOWN(lowercaseLetterCharacterSet, kCFUniCharLowercaseLetterCharacterSet)
KNOWN(uppercaseLetterCharacterSet, kCFUniCharUppercaseLetterCharacterSet) KNOWN(nonBaseCharacterSet, kCFUniCharNonBaseCharacterSet) KNOWN(alphanumericCharacterSet, kCFUniCharAlphaNumericCharacterSet)
KNOWN(decomposableCharacterSet, kCFUniCharDecomposableCharacterSet) KNOWN(illegalCharacterSet, kCFUniCharIllegalCharacterSet) KNOWN(punctuationCharacterSet, kCFUniCharPunctuationCharacterSet)
KNOWN(capitalizedLetterCharacterSet, kCFUniCharTitlecaseLetterCharacterSet) KNOWN(symbolCharacterSet, kCFUniCharSymbolAndOperatorCharacterSet) KNOWN(newlineCharacterSet, kCFUniCharNewlineCharacterSet)
#define PLAIN "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~!$&'()*+,;="
#define URLSET(name, more) + (NSCharacterSet *)name { static NSCharacterSet *s; static dispatch_once_t once; dispatch_once(&once, ^{ s = [[NSCharacterSet characterSetWithCharactersInString:@PLAIN more] retain]; }); return s; }
URLSET(URLUserAllowedCharacterSet, "") URLSET(URLPasswordAllowedCharacterSet, "") URLSET(URLHostAllowedCharacterSet, "[]:") URLSET(URLPathAllowedCharacterSet, "/:@") URLSET(URLQueryAllowedCharacterSet, "/:@?") URLSET(URLFragmentAllowedCharacterSet, "/:@?")
+ (id)characterSetWithRange:(NSRange)r { id s = [self _make]; [s addCharactersInRange:r]; return [self _finish:s]; }
+ (id)characterSetWithCharactersInString:(NSString *)t { id s = [self _make]; [s addCharactersInString:t]; return [self _finish:s]; }
+ (id)characterSetWithBitmapRepresentation:(NSData *)d {
  MXECharacterSet *s = [self _make]; const uint8_t *b = [d bytes]; NSUInteger n = [d length];
  memcpy([s _plane:0], b, MIN(n, 8192ul));
  for (NSUInteger at = 8192; at + 8193 <= n; at += 8193) if (b[at] < 17) memcpy([s _plane:b[at]], b + at + 1, 8192);
  return [self _finish:s];
}
+ (BOOL)supportsSecureCoding { return YES; }
- (id)initWithCoder:(NSCoder *)c { NSData *d = DECODE(c, NSData, @"NSBitmap"); CFCharacterSetRef s = CFCharacterSetCreateWithBitmapRepresentation(DEFAULT, (CFDataRef)(d ? d : [NSData data])); BOOL m = [self isKindOfClass:[NSMutableCharacterSet class]]; [self release]; if (!m) return (id)s; id r = (id)CFCharacterSetCreateMutableCopy(DEFAULT, s); CFRelease(s); return r; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:[self bitmapRepresentation] forKey:@"NSBitmap"]; }
- (BOOL)characterIsMember:(unichar)c { return [self longCharacterIsMember:c]; }
- (BOOL)longCharacterIsMember:(UTF32Char)c { return c < 65536 && [self methodForSelector:@selector(characterIsMember:)] != [NSCharacterSet instanceMethodForSelector:@selector(characterIsMember:)] && [self characterIsMember:(unichar)c]; }
- (BOOL)hasMemberInPlane:(uint8_t)p { for (UTF32Char c = 0; c < 65536; c++) if ([self longCharacterIsMember:(UTF32Char)p << 16 | c]) return YES; return NO; }
- (BOOL)isSupersetOfSet:(NSCharacterSet *)o { for (UTF32Char c = 0; c < 0x110000; c++) if ([o longCharacterIsMember:c] && ![self longCharacterIsMember:c]) return NO; return YES; }
- (NSData *)bitmapRepresentation {
  NSMutableData *d = [NSMutableData dataWithLength:8192];
  for (UTF32Char p = 0; p < 17; p++) {
    if (p && ![self hasMemberInPlane:(uint8_t)p]) continue;
    if (p) { uint8_t b = (uint8_t)p; [d appendBytes:&b length:1]; [d increaseLengthBy:8192]; }
    uint8_t *b = (uint8_t *)[d mutableBytes] + [d length] - 8192; for (UTF32Char c = 0; c < 65536; c++) if ([self longCharacterIsMember:p << 16 | c]) b[c >> 3] |= 1 << (c & 7);
  }
  return d;
}
- (NSCharacterSet *)invertedSet { NSMutableCharacterSet *s = [[self mutableCopy] autorelease]; [s invert]; return s; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (id)mutableCopyWithZone:(NSZone *)z { id s = [NSCharacterSet _make]; [s formUnionWithCharacterSet:self]; return [s retain]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSCharacterSet class]] && [[self bitmapRepresentation] isEqual:[o bitmapRepresentation]]); }
- (NSUInteger)hash { return 1; }
@end
@implementation NSMutableCharacterSet
- (void)addCharactersInRange:(NSRange)r { _MXEAbstract(self, _cmd); }
- (void)removeCharactersInRange:(NSRange)r { _MXEAbstract(self, _cmd); }
- (void)addCharactersInString:(NSString *)s { _MXEAbstract(self, _cmd); }
- (void)removeCharactersInString:(NSString *)s { _MXEAbstract(self, _cmd); }
- (void)formUnionWithCharacterSet:(NSCharacterSet *)o { _MXEAbstract(self, _cmd); }
- (void)formIntersectionWithCharacterSet:(NSCharacterSet *)o { _MXEAbstract(self, _cmd); }
- (void)invert { _MXEAbstract(self, _cmd); }
@end
