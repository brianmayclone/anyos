/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#define NS_RETURNS_INNER_POINTER __attribute__((objc_returns_inner_pointer))
#include <objc/NSObject.h>
#include <objc/message.h>
#include <objc/runtime.h>
#include <stdarg.h>
#include <stdio.h>

#define NS_ENUM(type, name) enum name : type name; enum name : type
// In C++ the values stay numbers, or they could not be combined.
#ifdef __cplusplus
#define NS_OPTIONS(type, name) type name; enum : type
#else
#define NS_OPTIONS(type, name) enum name : type name; enum name : type
#endif
#ifdef __cplusplus
#define FOUNDATION_EXPORT extern "C" __attribute__((visibility("default")))
#else
#define FOUNDATION_EXPORT extern __attribute__((visibility("default")))
#endif
#define FOUNDATION_EXTERN FOUNDATION_EXPORT
#define NS_FORMAT_FUNCTION(f, a) __attribute__((format(__NSString__, f, a)))
#define NS_REQUIRES_NIL_TERMINATION __attribute__((sentinel(0, 1)))
#define NS_RETURNS_RETAINED __attribute__((ns_returns_retained))
#define NS_DESIGNATED_INITIALIZER
#define NS_NOESCAPE __attribute__((noescape))
#define NS_INLINE static __inline__ __attribute__((always_inline))
#define NS_ASSUME_NONNULL_BEGIN
#define NS_ASSUME_NONNULL_END
#define NSIntegerMax __LONG_MAX__
#define NSIntegerMin (-__LONG_MAX__ - 1L)
#undef MIN
#undef MAX
#define MIN(a, b) ({ __typeof__(a) a_ = (a); __typeof__(b) b_ = (b); a_ < b_ ? a_ : b_; })
#define MAX(a, b) ({ __typeof__(a) a_ = (a); __typeof__(b) b_ = (b); a_ < b_ ? b_ : a_; })
#undef ABS
#define ABS(a) ({ __typeof__(a) a_ = (a); a_ < 0 ? -a_ : a_; })

typedef unsigned short unichar;
typedef double NSTimeInterval;
typedef struct _NSRange { NSUInteger location, length; } NSRange;
typedef NSRange *NSRangePointer;
typedef NS_ENUM(NSInteger, NSComparisonResult) { NSOrderedAscending = -1, NSOrderedSame, NSOrderedDescending };
typedef NSComparisonResult (^NSComparator)(id a, id b);
typedef NS_OPTIONS(NSUInteger, NSEnumerationOptions) { NSEnumerationConcurrent = 1, NSEnumerationReverse = 2 };
typedef NS_OPTIONS(NSUInteger, NSSortOptions) { NSSortConcurrent = 1, NSSortStable = 16 };
static const NSInteger NSNotFound = NSIntegerMax;
NS_INLINE NSRange NSMakeRange(NSUInteger at, NSUInteger n) { NSRange r = {at, n}; return r; }
NS_INLINE NSUInteger NSMaxRange(NSRange r) { return r.location + r.length; }
NS_INLINE BOOL NSLocationInRange(NSUInteger i, NSRange r) { return i - r.location < r.length; }
NS_INLINE BOOL NSEqualRanges(NSRange a, NSRange b) { return a.location == b.location && a.length == b.length; }
FOUNDATION_EXPORT NSRange NSUnionRange(NSRange a, NSRange b);
FOUNDATION_EXPORT NSRange NSIntersectionRange(NSRange a, NSRange b);

@class NSArray<__covariant Item>, NSSet<__covariant Item>; @class NSCharacterSet, NSCoder, NSData, NSDate, NSDictionary, NSEnumerator, NSError, NSIndexSet, NSInvocation, NSLocale, NSMethodSignature, NSMutableArray, NSMutableDictionary,
    NSMutableSet, NSMutableString, NSNumber, NSPredicate, NSSet, NSString, NSURL, NSValue;

@protocol NSCopying
- (id)copyWithZone:(NSZone *)zone;
@end
@protocol NSMutableCopying
- (id)mutableCopyWithZone:(NSZone *)zone;
@end
@protocol NSCoding
- (void)encodeWithCoder:(NSCoder *)coder;
- (instancetype)initWithCoder:(NSCoder *)coder;
@end
@protocol NSSecureCoding <NSCoding>
@property (class, readonly) BOOL supportsSecureCoding;
@end
@protocol NSDiscardableContent
- (BOOL)beginContentAccess;
- (void)endContentAccess;
- (void)discardContentIfPossible;
- (BOOL)isContentDiscarded;
@end

typedef struct { unsigned long state; id __unsafe_unretained *itemsPtr; unsigned long *mutationsPtr; unsigned long extra[5]; } NSFastEnumerationState;
@protocol NSFastEnumeration
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)state objects:(id __unsafe_unretained [])buffer count:(NSUInteger)n;
@end

#if !__has_feature(objc_arc)
FOUNDATION_EXPORT id NSAllocateObject(Class c, NSUInteger extra, NSZone *zone);
FOUNDATION_EXPORT void NSDeallocateObject(id object);
#endif
FOUNDATION_EXPORT NSZone *NSDefaultMallocZone(void);
FOUNDATION_EXPORT void *NSZoneMalloc(NSZone *z, NSUInteger n), *NSZoneCalloc(NSZone *z, NSUInteger n, NSUInteger each), *NSZoneRealloc(NSZone *z, void *p, NSUInteger n);
FOUNDATION_EXPORT void NSZoneFree(NSZone *z, void *p);
FOUNDATION_EXPORT NSZone *NSZoneFromPointer(void *p);
FOUNDATION_EXPORT NSString *NSStringFromClass(Class c);
FOUNDATION_EXPORT Class NSClassFromString(NSString *name);
FOUNDATION_EXPORT NSString *NSStringFromSelector(SEL s);
FOUNDATION_EXPORT SEL NSSelectorFromString(NSString *name);
FOUNDATION_EXPORT NSString *NSStringFromProtocol(Protocol *p);
FOUNDATION_EXPORT Protocol *NSProtocolFromString(NSString *name);
FOUNDATION_EXPORT const char *NSGetSizeAndAlignment(const char *type, NSUInteger *size, NSUInteger *alignment);
FOUNDATION_EXPORT NSString *NSStringFromRange(NSRange r);
FOUNDATION_EXPORT NSRange NSRangeFromString(NSString *s);
FOUNDATION_EXPORT void NSLog(NSString *format, ...) NS_FORMAT_FUNCTION(1, 2);
FOUNDATION_EXPORT void NSLogv(NSString *format, va_list arguments);
FOUNDATION_EXPORT id CFBridgingReleaseObject(CFTypeRef object);
#if __has_feature(objc_arc)
NS_INLINE CF_RETURNS_RETAINED CFTypeRef CFBridgingRetain(id x) { return (__bridge_retained CFTypeRef)x; }
NS_INLINE id CFBridgingRelease(CFTypeRef CF_CONSUMED x) { return (__bridge_transfer id)x; }
#else
NS_INLINE CFTypeRef CFBridgingRetain(id x) { return x ? CFRetain((CFTypeRef)x) : 0; }
NS_INLINE id CFBridgingRelease(CFTypeRef x) { return [(id)x autorelease]; }
#endif

@interface NSObject (NSFoundation)
+ (NSString *)className;
@property (readonly, copy) NSString *className;
- (id)replacementObjectForCoder:(NSCoder *)coder;
- (id)awakeAfterUsingCoder:(NSCoder *)coder;
@property (readonly) Class classForCoder;
@property (readonly) Class classForKeyedArchiver;
@end

@interface NSNull : NSObject <NSCopying, NSSecureCoding>
+ (NSNull *)null;
@end
#define NSNULL [NSNull null]

@interface NSEnumerator<Item> : NSObject <NSFastEnumeration>
- (Item)nextObject;
@property (readonly, copy) NSArray<Item> *allObjects;
@end

/* Exceptions */
typedef NSString *NSExceptionName;
__attribute__((__objc_exception__)) @interface NSException : NSObject <NSCopying, NSSecureCoding> {
@private
  NSString *_name, *_reason; NSDictionary *_userInfo; id _stack;
}
+ (NSException *)exceptionWithName:(NSExceptionName)name reason:(NSString *)reason userInfo:(NSDictionary *)info;
- (instancetype)initWithName:(NSExceptionName)name reason:(NSString *)reason userInfo:(NSDictionary *)info;
@property (readonly, copy) NSExceptionName name;
@property (readonly, copy) NSString *reason;
@property (readonly, copy) NSDictionary *userInfo;
@property (readonly, copy) NSArray<NSNumber *> *callStackReturnAddresses;
@property (readonly, copy) NSArray<NSString *> *callStackSymbols;
- (void)raise;
+ (void)raise:(NSExceptionName)name format:(NSString *)format, ... NS_FORMAT_FUNCTION(2, 3);
+ (void)raise:(NSExceptionName)name format:(NSString *)format arguments:(va_list)arguments;
@end
FOUNDATION_EXPORT NSExceptionName const NSGenericException, NSRangeException, NSInvalidArgumentException, NSInternalInconsistencyException, NSMallocException, NSObjectInaccessibleException,
    NSObjectNotAvailableException, NSDestinationInvalidException, NSPortTimeoutException, NSInvalidSendPortException, NSInvalidReceivePortException, NSPortSendException, NSPortReceiveException,
    NSOldStyleException, NSParseErrorException, NSCharacterConversionException, NSUndefinedKeyException, NSFileHandleOperationException, NSInconsistentArchiveException;
typedef void NSUncaughtExceptionHandler(NSException *e);
FOUNDATION_EXPORT NSUncaughtExceptionHandler *NSGetUncaughtExceptionHandler(void);
FOUNDATION_EXPORT void NSSetUncaughtExceptionHandler(NSUncaughtExceptionHandler *handler);

@interface NSAssertionHandler : NSObject
@property (class, readonly, strong) NSAssertionHandler *currentHandler;
- (void)handleFailureInMethod:(SEL)s object:(id)o file:(NSString *)file lineNumber:(NSInteger)line description:(NSString *)format, ... NS_FORMAT_FUNCTION(5, 6);
- (void)handleFailureInFunction:(NSString *)f file:(NSString *)file lineNumber:(NSInteger)line description:(NSString *)format, ... NS_FORMAT_FUNCTION(4, 5);
@end
#define NSAssert(c, d, ...) do { if (!(c)) [[NSAssertionHandler currentHandler] handleFailureInMethod:_cmd object:self file:@__FILE__ lineNumber:__LINE__ description:(d), ##__VA_ARGS__]; } while (0)
#define NSCAssert(c, d, ...) do { if (!(c)) [[NSAssertionHandler currentHandler] handleFailureInFunction:@(__func__) file:@__FILE__ lineNumber:__LINE__ description:(d), ##__VA_ARGS__]; } while (0)
#define NSParameterAssert(c) NSAssert((c), @"Invalid parameter not satisfying: %@", @#c)

/* Messages as objects */
@interface NSMethodSignature : NSObject {
@private
  char *_types; void *_layout;
}
+ (NSMethodSignature *)signatureWithObjCTypes:(const char *)types;
@property (readonly) NSUInteger numberOfArguments;
- (const char *)getArgumentTypeAtIndex:(NSUInteger)i NS_RETURNS_INNER_POINTER;
@property (readonly) NSUInteger frameLength;
- (BOOL)isOneway;
@property (readonly) const char *methodReturnType NS_RETURNS_INNER_POINTER;
@property (readonly) NSUInteger methodReturnLength;
@end
@interface NSInvocation : NSObject {
@private
  NSMethodSignature *_signature; void *_frame; NSMutableArray *_kept; id _answer; BOOL _retained;
}
+ (NSInvocation *)invocationWithMethodSignature:(NSMethodSignature *)s;
@property (readonly, retain) NSMethodSignature *methodSignature;
- (void)retainArguments;
@property (readonly) BOOL argumentsRetained;
@property (assign) id target;
@property SEL selector;
- (void)getReturnValue:(void *)to;
- (void)setReturnValue:(void *)from;
- (void)getArgument:(void *)to atIndex:(NSInteger)i;
- (void)setArgument:(void *)from atIndex:(NSInteger)i;
- (void)invoke;
- (void)invokeWithTarget:(id)target;
@end
__attribute__((objc_root_class)) @interface NSProxy <NSObject> {
  Class isa;
}
+ (id)alloc;
+ (id)allocWithZone:(NSZone *)zone;
+ (Class)class;
- (void)forwardInvocation:(NSInvocation *)i;
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s;
- (void)dealloc;
@property (readonly, copy) NSString *description;
@property (readonly, copy) NSString *debugDescription;
+ (BOOL)respondsToSelector:(SEL)s;
@end
