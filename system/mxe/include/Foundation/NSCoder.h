/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSProcess.h>
#include <Foundation/NSValues.h>
typedef NS_ENUM(NSInteger, NSDecodingFailurePolicy) { NSDecodingFailurePolicyRaiseException, NSDecodingFailurePolicySetErrorAndReturn };
enum { NSCoderReadCorruptError = 4864, NSCoderValueNotFoundError = 4865, NSCoderInvalidValueError = 4866 };
FOUNDATION_EXPORT NSString *const NSInvalidArchiveOperationException, *const NSInvalidUnarchiveOperationException, *const NSKeyedArchiveRootObjectKey;
@interface NSCoder : NSObject
- (void)encodeValueOfObjCType:(const char *)t at:(const void *)p;
- (void)decodeValueOfObjCType:(const char *)t at:(void *)p size:(NSUInteger)n;
- (void)decodeValueOfObjCType:(const char *)t at:(void *)p;
- (void)encodeDataObject:(NSData *)d;
- (NSData *)decodeDataObject;
- (NSInteger)versionForClassName:(NSString *)n;
- (void)encodeObject:(id)o;
- (void)encodeRootObject:(id)o;
- (void)encodeConditionalObject:(id)o;
- (id)decodeObject;
- (void)encodeObject:(id)o forKey:(NSString *)k;
- (void)encodeConditionalObject:(id)o forKey:(NSString *)k;
- (void)encodeBool:(BOOL)v forKey:(NSString *)k;
- (void)encodeInt:(int)v forKey:(NSString *)k;
- (void)encodeInt32:(int32_t)v forKey:(NSString *)k;
- (void)encodeInt64:(int64_t)v forKey:(NSString *)k;
- (void)encodeInteger:(NSInteger)v forKey:(NSString *)k;
- (void)encodeFloat:(float)v forKey:(NSString *)k;
- (void)encodeDouble:(double)v forKey:(NSString *)k;
- (void)encodeBytes:(const uint8_t *)b length:(NSUInteger)n forKey:(NSString *)k;
- (void)encodePoint:(NSPoint)p forKey:(NSString *)k;
- (void)encodeSize:(NSSize)s forKey:(NSString *)k;
- (void)encodeRect:(NSRect)r forKey:(NSString *)k;
- (BOOL)containsValueForKey:(NSString *)k;
- (id)decodeObjectForKey:(NSString *)k;
- (id)decodeTopLevelObjectForKey:(NSString *)k error:(NSError **)e;
- (id)decodeObjectOfClass:(Class)c forKey:(NSString *)k;
- (id)decodeObjectOfClasses:(NSSet *)c forKey:(NSString *)k;
- (NSArray *)decodeArrayOfObjectsOfClass:(Class)c forKey:(NSString *)k;
- (NSDictionary *)decodeDictionaryWithKeysOfClass:(Class)a objectsOfClass:(Class)b forKey:(NSString *)k;
- (id)decodePropertyListForKey:(NSString *)k;
- (BOOL)decodeBoolForKey:(NSString *)k;
- (int)decodeIntForKey:(NSString *)k;
- (int32_t)decodeInt32ForKey:(NSString *)k;
- (int64_t)decodeInt64ForKey:(NSString *)k;
- (NSInteger)decodeIntegerForKey:(NSString *)k;
- (float)decodeFloatForKey:(NSString *)k;
- (double)decodeDoubleForKey:(NSString *)k;
- (const uint8_t *)decodeBytesForKey:(NSString *)k returnedLength:(NSUInteger *)n;
- (NSPoint)decodePointForKey:(NSString *)k;
- (NSSize)decodeSizeForKey:(NSString *)k;
- (NSRect)decodeRectForKey:(NSString *)k;
- (void)failWithError:(NSError *)e;
@property (readonly) BOOL allowsKeyedCoding, requiresSecureCoding;
@property (readonly, copy) NSSet *allowedClasses;
@property (readonly) NSDecodingFailurePolicy decodingFailurePolicy;
@property (readonly, copy) NSError *error;
@property (readonly) unsigned systemVersion;
@end

typedef NS_ENUM(NSUInteger, NSPropertyListFormat) { NSPropertyListOpenStepFormat = 1, NSPropertyListXMLFormat_v1_0 = 100, NSPropertyListBinaryFormat_v1_0 = 200 };
typedef NS_OPTIONS(NSUInteger, NSPropertyListMutabilityOptions) { NSPropertyListImmutable, NSPropertyListMutableContainers, NSPropertyListMutableContainersAndLeaves };
typedef NSUInteger NSPropertyListWriteOptions; typedef NSPropertyListMutabilityOptions NSPropertyListReadOptions;
@interface NSPropertyListSerialization : NSObject
+ (BOOL)propertyList:(id)o isValidForFormat:(NSPropertyListFormat)f;
+ (NSData *)dataWithPropertyList:(id)o format:(NSPropertyListFormat)f options:(NSPropertyListWriteOptions)w error:(NSError **)e;
+ (id)propertyListWithData:(NSData *)d options:(NSPropertyListReadOptions)r format:(NSPropertyListFormat *)f error:(NSError **)e;
+ (NSData *)dataFromPropertyList:(id)o format:(NSPropertyListFormat)f errorDescription:(NSString **)e;
+ (id)propertyListFromData:(NSData *)d mutabilityOption:(NSPropertyListMutabilityOptions)r format:(NSPropertyListFormat *)f errorDescription:(NSString **)e;
@end

@class NSKeyedArchiver, NSKeyedUnarchiver;
@protocol NSKeyedArchiverDelegate <NSObject>
@optional
- (id)archiver:(NSKeyedArchiver *)a willEncodeObject:(id)o;
- (void)archiver:(NSKeyedArchiver *)a didEncodeObject:(id)o;
- (void)archiverWillFinish:(NSKeyedArchiver *)a;
- (void)archiverDidFinish:(NSKeyedArchiver *)a;
@end
@protocol NSKeyedUnarchiverDelegate <NSObject>
@optional
- (Class)unarchiver:(NSKeyedUnarchiver *)u cannotDecodeObjectOfClassName:(NSString *)n originalClasses:(NSArray *)c;
- (id)unarchiver:(NSKeyedUnarchiver *)u didDecodeObject:(id)o __attribute__((ns_returns_retained));
- (void)unarchiverWillFinish:(NSKeyedUnarchiver *)u;
- (void)unarchiverDidFinish:(NSKeyedUnarchiver *)u;
@end
@interface NSKeyedArchiver : NSCoder { NSMutableArray *_objects, *_stack, *_kept; NSMutableDictionary *_top, *_classes, *_names, *_strings; CFMutableDictionaryRef _known, _later; NSMutableData *_target; NSData *_done; id _delegate; NSUInteger _format; BOOL _secure; }
- (instancetype)initRequiringSecureCoding:(BOOL)s;
- (instancetype)initForWritingWithMutableData:(NSMutableData *)d;
+ (NSData *)archivedDataWithRootObject:(id)o requiringSecureCoding:(BOOL)s error:(NSError **)e;
+ (NSData *)archivedDataWithRootObject:(id)o;
+ (BOOL)archiveRootObject:(id)o toFile:(NSString *)p;
@property (assign) id<NSKeyedArchiverDelegate> delegate;
@property NSPropertyListFormat outputFormat;
@property (readonly, retain) NSData *encodedData;
@property BOOL requiresSecureCoding;
- (void)finishEncoding;
+ (void)setClassName:(NSString *)n forClass:(Class)c;
- (void)setClassName:(NSString *)n forClass:(Class)c;
+ (NSString *)classNameForClass:(Class)c;
- (NSString *)classNameForClass:(Class)c;
@end
@interface NSKeyedUnarchiver : NSCoder { NSArray *_objects; NSMutableArray *_stack; NSMutableDictionary *_read, *_names; NSSet *_allowed; NSError *_error; id _delegate; NSInteger _policy; int _depth; BOOL _secure, _over; }
- (instancetype)initForReadingFromData:(NSData *)d error:(NSError **)e;
- (instancetype)initForReadingWithData:(NSData *)d;
+ (id)unarchivedObjectOfClass:(Class)c fromData:(NSData *)d error:(NSError **)e;
+ (id)unarchivedObjectOfClasses:(NSSet *)c fromData:(NSData *)d error:(NSError **)e;
+ (NSArray *)unarchivedArrayOfObjectsOfClass:(Class)c fromData:(NSData *)d error:(NSError **)e;
+ (id)unarchiveObjectWithData:(NSData *)d;
+ (id)unarchiveObjectWithFile:(NSString *)p;
+ (id)unarchiveTopLevelObjectWithData:(NSData *)d error:(NSError **)e;
@property (assign) id<NSKeyedUnarchiverDelegate> delegate;
@property BOOL requiresSecureCoding;
@property NSDecodingFailurePolicy decodingFailurePolicy;
- (void)finishDecoding;
+ (void)setClass:(Class)c forClassName:(NSString *)n;
- (void)setClass:(Class)c forClassName:(NSString *)n;
+ (Class)classForClassName:(NSString *)n;
- (Class)classForClassName:(NSString *)n;
@end
// The classes before the keyed ones. Read what NSArchiver of MXE has written.
@interface NSArchiver : NSCoder { NSMutableData *_to; NSKeyedArchiver *_archive; }
+ (NSData *)archivedDataWithRootObject:(id)o;
+ (BOOL)archiveRootObject:(id)o toFile:(NSString *)p;
- (instancetype)initForWritingWithMutableData:(NSMutableData *)d;
@property (readonly) NSMutableData *archiverData;
- (void)encodeRootObject:(id)o;
@end
@interface NSUnarchiver : NSCoder { NSKeyedUnarchiver *_archive; }
+ (id)unarchiveObjectWithData:(NSData *)d;
+ (id)unarchiveObjectWithFile:(NSString *)p;
- (instancetype)initForReadingWithData:(NSData *)d;
- (id)decodeObject;
@end
@interface NSObject (NSKeyedCoding)
- (id)replacementObjectForKeyedArchiver:(NSKeyedArchiver *)a;
+ (NSArray *)classFallbacksForKeyedArchiver;
+ (Class)classForKeyedUnarchiver;
@end
