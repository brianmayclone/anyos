/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSBase.h>
@interface NSValue : NSObject <NSCopying, NSSecureCoding>
- (void)getValue:(void *)to size:(NSUInteger)size;
@property (readonly) const char *objCType;
- (instancetype)initWithBytes:(const void *)value objCType:(const char *)type;
@end
@interface NSValue (NSValueCreation)
+ (NSValue *)valueWithBytes:(const void *)value objCType:(const char *)type;
+ (NSValue *)value:(const void *)value withObjCType:(const char *)type;
+ (NSValue *)valueWithNonretainedObject:(id)o;
@property (readonly) id nonretainedObjectValue;
+ (NSValue *)valueWithPointer:(const void *)p;
@property (readonly) void *pointerValue;
- (BOOL)isEqualToValue:(NSValue *)v;
- (void)getValue:(void *)to;
+ (NSValue *)valueWithRange:(NSRange)r;
@property (readonly) NSRange rangeValue;
@end
@interface NSNumber : NSValue
- (instancetype)initWithChar:(char)v;
- (instancetype)initWithUnsignedChar:(unsigned char)v;
- (instancetype)initWithShort:(short)v;
- (instancetype)initWithUnsignedShort:(unsigned short)v;
- (instancetype)initWithInt:(int)v;
- (instancetype)initWithUnsignedInt:(unsigned)v;
- (instancetype)initWithLong:(long)v;
- (instancetype)initWithUnsignedLong:(unsigned long)v;
- (instancetype)initWithLongLong:(long long)v;
- (instancetype)initWithUnsignedLongLong:(unsigned long long)v;
- (instancetype)initWithFloat:(float)v;
- (instancetype)initWithDouble:(double)v;
- (instancetype)initWithBool:(BOOL)v;
- (instancetype)initWithInteger:(NSInteger)v;
- (instancetype)initWithUnsignedInteger:(NSUInteger)v;
+ (NSNumber *)numberWithChar:(char)v;
+ (NSNumber *)numberWithUnsignedChar:(unsigned char)v;
+ (NSNumber *)numberWithShort:(short)v;
+ (NSNumber *)numberWithUnsignedShort:(unsigned short)v;
+ (NSNumber *)numberWithInt:(int)v;
+ (NSNumber *)numberWithUnsignedInt:(unsigned)v;
+ (NSNumber *)numberWithLong:(long)v;
+ (NSNumber *)numberWithUnsignedLong:(unsigned long)v;
+ (NSNumber *)numberWithLongLong:(long long)v;
+ (NSNumber *)numberWithUnsignedLongLong:(unsigned long long)v;
+ (NSNumber *)numberWithFloat:(float)v;
+ (NSNumber *)numberWithDouble:(double)v;
+ (NSNumber *)numberWithBool:(BOOL)v;
+ (NSNumber *)numberWithInteger:(NSInteger)v;
+ (NSNumber *)numberWithUnsignedInteger:(NSUInteger)v;
@property (readonly) char charValue;
@property (readonly) unsigned char unsignedCharValue;
@property (readonly) short shortValue;
@property (readonly) unsigned short unsignedShortValue;
@property (readonly) int intValue;
@property (readonly) unsigned unsignedIntValue;
@property (readonly) long longValue;
@property (readonly) unsigned long unsignedLongValue;
@property (readonly) long long longLongValue;
@property (readonly) unsigned long long unsignedLongLongValue;
@property (readonly) float floatValue;
@property (readonly) double doubleValue;
@property (readonly) BOOL boolValue;
@property (readonly) NSInteger integerValue;
@property (readonly) NSUInteger unsignedIntegerValue;
@property (readonly, copy) NSString *stringValue;
- (NSComparisonResult)compare:(NSNumber *)n;
- (BOOL)isEqualToNumber:(NSNumber *)n;
- (NSString *)descriptionWithLocale:(id)locale;
@end

typedef NS_OPTIONS(NSUInteger, NSDataReadingOptions) { NSDataReadingMappedIfSafe = 1, NSDataReadingUncached = 2, NSDataReadingMappedAlways = 8 };
typedef NS_OPTIONS(NSUInteger, NSDataWritingOptions) { NSDataWritingAtomic = 1, NSDataWritingWithoutOverwriting = 2 };
typedef NS_OPTIONS(NSUInteger, NSDataSearchOptions) { NSDataSearchBackwards = 1, NSDataSearchAnchored = 2 };
typedef NS_OPTIONS(NSUInteger, NSDataBase64EncodingOptions) { NSDataBase64Encoding64CharacterLineLength = 1, NSDataBase64Encoding76CharacterLineLength = 2, NSDataBase64EncodingEndLineWithCarriageReturn = 16, NSDataBase64EncodingEndLineWithLineFeed = 32 };
typedef NS_OPTIONS(NSUInteger, NSDataBase64DecodingOptions) { NSDataBase64DecodingIgnoreUnknownCharacters = 1 };
@interface NSData : NSObject <NSCopying, NSMutableCopying, NSSecureCoding>
@property (readonly) NSUInteger length;
@property (readonly) const void *bytes;
@end
@interface NSData (NSExtendedData)
- (void)getBytes:(void *)to length:(NSUInteger)n;
- (void)getBytes:(void *)to range:(NSRange)r;
- (void)getBytes:(void *)to;
- (BOOL)isEqualToData:(NSData *)d;
- (NSData *)subdataWithRange:(NSRange)r;
- (BOOL)writeToFile:(NSString *)path atomically:(BOOL)atomic;
- (BOOL)writeToURL:(NSURL *)url atomically:(BOOL)atomic;
- (BOOL)writeToFile:(NSString *)path options:(NSDataWritingOptions)o error:(NSError **)error;
- (BOOL)writeToURL:(NSURL *)url options:(NSDataWritingOptions)o error:(NSError **)error;
- (NSRange)rangeOfData:(NSData *)d options:(NSDataSearchOptions)o range:(NSRange)r;
- (void)enumerateByteRangesUsingBlock:(NS_NOESCAPE void (^)(const void *bytes, NSRange range, BOOL *stop))b;
+ (instancetype)data;
+ (instancetype)dataWithBytes:(const void *)b length:(NSUInteger)n;
+ (instancetype)dataWithBytesNoCopy:(void *)b length:(NSUInteger)n;
+ (instancetype)dataWithBytesNoCopy:(void *)b length:(NSUInteger)n freeWhenDone:(BOOL)free;
+ (instancetype)dataWithContentsOfFile:(NSString *)path options:(NSDataReadingOptions)o error:(NSError **)error;
+ (instancetype)dataWithContentsOfURL:(NSURL *)url options:(NSDataReadingOptions)o error:(NSError **)error;
+ (instancetype)dataWithContentsOfFile:(NSString *)path;
+ (instancetype)dataWithContentsOfURL:(NSURL *)url;
+ (instancetype)dataWithData:(NSData *)d;
- (instancetype)initWithBytes:(const void *)b length:(NSUInteger)n;
- (instancetype)initWithBytesNoCopy:(void *)b length:(NSUInteger)n;
- (instancetype)initWithBytesNoCopy:(void *)b length:(NSUInteger)n freeWhenDone:(BOOL)free;
- (instancetype)initWithBytesNoCopy:(void *)b length:(NSUInteger)n deallocator:(void (^)(void *bytes, NSUInteger length))d;
- (instancetype)initWithContentsOfFile:(NSString *)path options:(NSDataReadingOptions)o error:(NSError **)error;
- (instancetype)initWithContentsOfURL:(NSURL *)url options:(NSDataReadingOptions)o error:(NSError **)error;
- (instancetype)initWithContentsOfFile:(NSString *)path;
- (instancetype)initWithContentsOfURL:(NSURL *)url;
- (instancetype)initWithData:(NSData *)d;
- (instancetype)initWithBase64EncodedString:(NSString *)s options:(NSDataBase64DecodingOptions)o;
- (instancetype)initWithBase64EncodedData:(NSData *)d options:(NSDataBase64DecodingOptions)o;
- (NSString *)base64EncodedStringWithOptions:(NSDataBase64EncodingOptions)o;
- (NSData *)base64EncodedDataWithOptions:(NSDataBase64EncodingOptions)o;
@end
@interface NSMutableData : NSData
@property (readonly) void *mutableBytes;
@property NSUInteger length;
@end
@interface NSMutableData (NSExtendedMutableData)
- (void)appendBytes:(const void *)b length:(NSUInteger)n;
- (void)appendData:(NSData *)d;
- (void)increaseLengthBy:(NSUInteger)n;
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b;
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b length:(NSUInteger)n;
- (void)resetBytesInRange:(NSRange)r;
- (void)setData:(NSData *)d;
+ (instancetype)dataWithCapacity:(NSUInteger)n;
+ (instancetype)dataWithLength:(NSUInteger)n;
- (instancetype)initWithCapacity:(NSUInteger)n;
- (instancetype)initWithLength:(NSUInteger)n;
@end

#define NSTimeIntervalSince1970 978307200.0
@interface NSDate : NSObject <NSCopying, NSSecureCoding>
@property (readonly) NSTimeInterval timeIntervalSinceReferenceDate;
- (instancetype)init;
- (instancetype)initWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t;
@end
@interface NSDate (NSExtendedDate)
- (NSTimeInterval)timeIntervalSinceDate:(NSDate *)d;
@property (readonly) NSTimeInterval timeIntervalSinceNow;
@property (readonly) NSTimeInterval timeIntervalSince1970;
- (id)addTimeInterval:(NSTimeInterval)t;
- (instancetype)dateByAddingTimeInterval:(NSTimeInterval)t;
- (NSDate *)earlierDate:(NSDate *)d;
- (NSDate *)laterDate:(NSDate *)d;
- (NSComparisonResult)compare:(NSDate *)d;
- (BOOL)isEqualToDate:(NSDate *)d;
- (NSString *)descriptionWithLocale:(id)locale;
@property (class, readonly) NSTimeInterval timeIntervalSinceReferenceDate;
+ (instancetype)date;
+ (instancetype)dateWithTimeIntervalSinceNow:(NSTimeInterval)t;
+ (instancetype)dateWithTimeIntervalSinceReferenceDate:(NSTimeInterval)t;
+ (instancetype)dateWithTimeIntervalSince1970:(NSTimeInterval)t;
+ (instancetype)dateWithTimeInterval:(NSTimeInterval)t sinceDate:(NSDate *)d;
@property (class, readonly, copy) NSDate *distantFuture;
@property (class, readonly, copy) NSDate *distantPast;
@property (class, readonly, copy) NSDate *now;
- (instancetype)initWithTimeIntervalSinceNow:(NSTimeInterval)t;
- (instancetype)initWithTimeIntervalSince1970:(NSTimeInterval)t;
- (instancetype)initWithTimeInterval:(NSTimeInterval)t sinceDate:(NSDate *)d;
@end

typedef NSString *NSErrorDomain;
typedef NSString *NSErrorUserInfoKey;
@interface NSError : NSObject <NSCopying, NSSecureCoding> {
@private
  void *_reserved; NSInteger _code; NSString *_domain; NSDictionary *_userInfo;
}
- (instancetype)initWithDomain:(NSErrorDomain)domain code:(NSInteger)code userInfo:(NSDictionary<NSErrorUserInfoKey, id> *)info;
+ (instancetype)errorWithDomain:(NSErrorDomain)domain code:(NSInteger)code userInfo:(NSDictionary<NSErrorUserInfoKey, id> *)info;
@property (readonly, copy) NSErrorDomain domain;
@property (readonly) NSInteger code;
@property (readonly, copy) NSDictionary<NSErrorUserInfoKey, id> *userInfo;
@property (readonly, copy) NSString *localizedDescription;
@property (readonly, copy) NSString *localizedFailureReason;
@property (readonly, copy) NSString *localizedRecoverySuggestion;
@property (readonly, copy) NSArray<NSString *> *localizedRecoveryOptions;
@property (readonly, strong) id recoveryAttempter;
@property (readonly, copy) NSString *helpAnchor;
@property (readonly, copy) NSArray<NSError *> *underlyingErrors;
+ (void)setUserInfoValueProviderForDomain:(NSErrorDomain)domain provider:(id (^)(NSError *e, NSErrorUserInfoKey key))p;
+ (id (^)(NSError *e, NSErrorUserInfoKey key))userInfoValueProviderForDomain:(NSErrorDomain)domain;
@end
FOUNDATION_EXPORT NSErrorDomain const NSCocoaErrorDomain, NSPOSIXErrorDomain, NSOSStatusErrorDomain, NSMachErrorDomain, NSURLErrorDomain;
FOUNDATION_EXPORT NSErrorUserInfoKey const NSUnderlyingErrorKey, NSMultipleUnderlyingErrorsKey, NSLocalizedDescriptionKey, NSLocalizedFailureReasonErrorKey, NSLocalizedRecoverySuggestionErrorKey, NSLocalizedRecoveryOptionsErrorKey,
    NSRecoveryAttempterErrorKey, NSHelpAnchorErrorKey, NSDebugDescriptionErrorKey, NSLocalizedFailureErrorKey, NSStringEncodingErrorKey, NSURLErrorKey, NSFilePathErrorKey;
