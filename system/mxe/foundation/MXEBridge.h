// Connects CoreFoundation with Objective-C. Included by CFInternal.h.
//
// Every CF object starts with a class pointer. A function of CF that gets an
// object of a class from outside sends it the message that does the same.
#pragma once
#include <objc/NSObject.h>
#include <objc/message.h>
#include <objc/runtime.h>

typedef unsigned short unichar;
typedef struct _NSRange { NSUInteger location, length; } NSRange;
static inline NSRange NSMakeRange(NSUInteger at, NSUInteger n) { return (NSRange){at, n}; }
typedef NSUInteger NSStringCompareOptions, NSCalendarUnit; typedef NSInteger NSTimeZoneNameStyle;
@class NSArray, NSCalendar, NSData, NSDate, NSDictionary, NSError, NSException, NSInputStream, NSLocale, NSMutableArray, NSMutableData, NSMutableDictionary,
    NSMutableSet, NSMutableString, NSNumber, NSOutputStream, NSSet, NSString, NSTimeZone, NSTimer, NSURL;

@interface NSString : NSObject
- (NSUInteger)length;
- (unichar)characterAtIndex:(NSUInteger)i;
- (void)getCharacters:(unichar *)b range:(NSRange)r;
- (BOOL)_encodingCantBeStoredInEightBitCFString;
- (BOOL)_getCString:(char *)b maxLength:(NSUInteger)n encoding:(UInt32)e;
- (UInt32)_fastestEncodingInCFStringEncoding;
- (UInt32)_smallestEncodingInCFStringEncoding;
- (NSString *)_createSubstringWithRange:(NSRange)r;
- (const unichar *)_fastCharacterContents;
- (const char *)_fastCStringContents:(BOOL)terminated;
- (void)getLineStart:(NSUInteger *)a end:(NSUInteger *)b contentsEnd:(NSUInteger *)c forRange:(NSRange)r;
- (void)getParagraphStart:(NSUInteger *)a end:(NSUInteger *)b contentsEnd:(NSUInteger *)c forRange:(NSRange)r;
@end
@interface NSMutableString : NSString
- (NSUInteger)replaceOccurrencesOfString:(NSString *)a withString:(NSString *)b options:(NSStringCompareOptions)o range:(NSRange)r;
- (void)_cfAppendCString:(const unsigned char *)c length:(NSInteger)n;
- (void)appendCharacters:(const unichar *)c length:(NSUInteger)n;
- (void)appendString:(NSString *)s;
- (void)deleteCharactersInRange:(NSRange)r;
- (void)insertString:(NSString *)s atIndex:(NSUInteger)i;
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
- (void)setString:(NSString *)s;
- (void)_cfCapitalize:(const void *)locale;
- (void)_cfLowercase:(const void *)locale;
- (void)_cfUppercase:(const void *)locale;
- (void)_cfNormalize:(CFIndex)form;
- (void)_cfPad:(CFStringRef)s length:(uint32_t)n padIndex:(uint32_t)i;
- (void)_cfTrim:(CFStringRef)s;
- (void)_cfTrimWS;
@end
@interface NSArray : NSObject
- (id)objectAtIndex:(NSUInteger)i;
- (NSUInteger)count;
- (void)getObjects:(id *)o range:(NSRange)r;
@end
@interface NSMutableArray : NSArray
- (void)addObject:(id)o;
- (void)exchangeObjectAtIndex:(NSUInteger)a withObjectAtIndex:(NSUInteger)b;
- (void)insertObject:(id)o atIndex:(NSUInteger)i;
- (void)removeAllObjects;
- (void)removeObjectAtIndex:(NSUInteger)i;
- (void)replaceObjectsInRange:(NSRange)r withObjects:(id *)o count:(NSUInteger)n;
- (void)setObject:(id)o atIndex:(NSUInteger)i;
@end
@interface NSDictionary : NSObject
- (NSUInteger)count;
- (id)objectForKey:(id)k;
- (BOOL)__getValue:(id *)v forKey:(id)k;
- (NSUInteger)countForKey:(id)k;
- (NSUInteger)countForObject:(id)o;
- (BOOL)containsKey:(id)k;
- (BOOL)containsObject:(id)o;
- (void)__apply:(void (*)(const void *, const void *, void *))f context:(void *)c;
- (void)enumerateKeysAndObjectsWithOptions:(NSUInteger)o usingBlock:(void (^)(id, id, BOOL *))b;
- (void)getObjects:(id *)o andKeys:(id *)k;
@end
@interface NSMutableDictionary : NSDictionary
- (void)__addObject:(id)o forKey:(id)k;
- (void)__setObject:(id)o forKey:(id)k;
- (void)removeAllObjects;
- (void)removeObjectForKey:(id)k;
- (void)replaceObject:(id)o forKey:(id)k;
@end
@interface NSSet : NSObject
- (NSUInteger)count;
- (NSUInteger)countForObject:(id)o;
- (BOOL)containsObject:(id)o;
- (id)member:(id)o;
- (BOOL)__getValue:(id *)v forObj:(id)o;
- (void)__applyValues:(void (*)(const void *, void *))f context:(void *)c;
- (void)getObjects:(id *)o;
@end
@interface NSMutableSet : NSSet
- (void)addObject:(id)o;
- (void)removeAllObjects;
- (void)removeObject:(id)o;
- (void)replaceObject:(id)o;
- (void)setObject:(id)o;
@end
@interface NSData : NSObject
- (NSUInteger)length;
- (const void *)bytes;
- (void)getBytes:(void *)b range:(NSRange)r;
@end
@interface NSMutableData : NSData
- (void *)mutableBytes;
- (void)appendBytes:(const void *)b length:(NSUInteger)n;
- (void)increaseLengthBy:(NSUInteger)n;
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b length:(NSUInteger)n;
- (void)setLength:(NSUInteger)n;
@end
@interface NSDate : NSObject
- (NSInteger)compare:(NSDate *)d;
- (double)timeIntervalSinceDate:(NSDate *)d;
- (double)timeIntervalSinceReferenceDate;
@end
@interface NSNumber : NSObject
- (BOOL)boolValue;
- (NSInteger)compare:(NSNumber *)n;
- (NSInteger)_reverseCompare:(NSNumber *)n;
- (CFIndex)_cfNumberType;
- (BOOL)_getValue:(void *)v forType:(CFIndex)t;
@end
@interface NSError : NSObject
- (NSInteger)code;
- (NSString *)domain;
- (NSDictionary *)userInfo;
- (NSString *)localizedDescription;
- (NSString *)localizedFailureReason;
- (NSString *)localizedRecoverySuggestion;
@end
@interface NSException : NSObject
@property (readonly) NSString *name, *reason;
@property (readonly) NSDictionary *userInfo;
@end
@interface NSURL : NSObject
- (NSURL *)absoluteURL;
- (NSURL *)baseURL;
- (CFURLRef)_cfurl;
- (BOOL)isFileReferenceURL;
- (NSNumber *)port;
- (NSString *)relativeString;
- (NSString *)fragment;
- (NSString *)host;
- (NSString *)password;
- (NSString *)query;
- (NSString *)scheme;
- (NSString *)user;
@end
@interface NSLocale : NSObject
- (BOOL)_doesNotRequireSpecialCaseHandling;
- (void)_setDoesNotRequireSpecialCaseHandling;
- (NSDictionary *)_prefs;
- (NSString *)_copyDisplayNameForKey:(id)k value:(id)v;
- (NSString *)localeIdentifier;
- (id)objectForKey:(id)k;
@end
@interface NSTimeZone : NSObject
- (NSData *)data;
- (NSString *)name;
- (NSString *)localizedName:(NSTimeZoneNameStyle)s locale:(NSLocale *)l;
- (double)_daylightSavingTimeOffsetForAbsoluteTime:(double)t;
- (double)_nextDaylightSavingTimeTransitionAfterAbsoluteTime:(double)t;
@end
@interface NSTimer : NSObject
- (BOOL)isValid;
- (double)_cffireTime;
- (double)timeInterval;
- (double)tolerance;
- (void)setTolerance:(double)t;
- (void)invalidate;
@end
@interface NSCalendar : NSObject
- (BOOL)_addComponents:(double *)t :(CFOptionFlags)o :(const unsigned char *)d :(va_list)a;
- (BOOL)_composeAbsoluteTime:(double *)t :(const unsigned char *)d :(va_list)a;
- (BOOL)_decomposeAbsoluteTime:(double)t :(const unsigned char *)d :(va_list)a;
- (BOOL)_diffComponents:(double)a :(double)b :(CFOptionFlags)o :(const unsigned char *)d :(va_list)v;
- (BOOL)_rangeOfUnit:(NSCalendarUnit)u startTime:(double *)s interval:(double *)i forAT:(double)t;
- (CFIndex)_ordinalityOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forAT:(double)t;
- (CFRange)_maximumRangeOfUnit:(NSCalendarUnit)u;
- (CFRange)_minimumRangeOfUnit:(NSCalendarUnit)u;
- (CFRange)_rangeOfUnit:(NSCalendarUnit)a inUnit:(NSCalendarUnit)b forAT:(double)t;
- (NSDate *)_copyGregorianStartDate;
- (void)_setGregorianStartDate:(NSDate *)d;
- (NSLocale *)_copyLocale;
- (NSTimeZone *)_copyTimeZone;
- (NSString *)calendarIdentifier;
- (NSUInteger)firstWeekday;
- (NSUInteger)minimumDaysInFirstWeek;
- (void)setFirstWeekday:(NSUInteger)d;
- (void)setLocale:(NSLocale *)l;
- (void)setMinimumDaysInFirstWeek:(NSUInteger)d;
- (void)setTimeZone:(NSTimeZone *)z;
@end
@interface NSStream : NSObject
- (void)open;
- (void)close;
- (NSUInteger)streamStatus;
- (NSError *)streamError;
- (id)propertyForKey:(NSString *)k;
- (BOOL)setProperty:(id)p forKey:(NSString *)k;
- (CFStreamError)_cfStreamError;
@end
@interface NSInputStream : NSStream
- (BOOL)hasBytesAvailable;
- (NSInteger)read:(uint8_t *)b maxLength:(NSUInteger)n;
- (BOOL)getBuffer:(uint8_t **)b length:(NSUInteger *)n;
@end
@interface NSOutputStream : NSStream
- (BOOL)hasSpaceAvailable;
- (NSInteger)write:(const uint8_t *)b maxLength:(NSUInteger)n;
@end
@interface NSObject (MXEBridge)
- (id)_cfMutableCopy;
@end

// The class in the first word; the runtime keeps flags in the bits above it.
#if defined(__aarch64__)
#define MXE_CLASS_MASK ((1ul << 48) - 1)
#else
#define MXE_CLASS_MASK ((1ul << 47) - 1)
#endif
// Values that live in the pointer itself have no first word, see runtime.h of the
// Objective-C library.
#if __arm64__
#define MXE_IS_SMALL(object) ((intptr_t)(object) < 0)
#else
#define MXE_IS_SMALL(object) ((uintptr_t)(object) & 1)
#endif
extern char __CFConstantStringClassReference[];
static inline Boolean _MXEIsForeign(CFTypeID type, const void *object) {
    if (__builtin_expect(MXE_IS_SMALL(object), 0)) return true;
    uintptr_t cls = *(const uintptr_t *)object & MXE_CLASS_MASK;
    if (cls == 0 || cls == __CFISAForTypeID(type)) return false;
    return !(type == _kCFRuntimeIDCFString && cls == (uintptr_t)__CFConstantStringClassReference);
}
#define CF_IS_OBJC(typeID, obj) _MXEIsForeign(typeID, (const void *)(obj))
#define CF_OBJC_FUNCDISPATCHV(typeID, ret, obj, ...) \
    do { if (CF_IS_OBJC(typeID, obj)) return (ret)[obj __VA_ARGS__]; } while (0)
#define CF_OBJC_RETAINED_FUNCDISPATCHV(typeID, ret, obj, ...) \
    do { if (CF_IS_OBJC(typeID, obj)) return (ret)[(id)[obj __VA_ARGS__] retain]; } while (0)
#define CF_OBJC_CALLV(obj, ...) ([obj __VA_ARGS__])
extern uintptr_t _CFAutoreleasePoolPush(void);
extern void _CFAutoreleasePoolPop(uintptr_t);
