/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CFCGTypes.h>
#include <Foundation/NSNotes.h>
#include <Foundation/NSCollections.h>
#include <Foundation/NSValues.h>
typedef CGPoint NSPoint; typedef CGSize NSSize; typedef CGRect NSRect; typedef NSRect *NSRectPointer; typedef NSPoint *NSPointPointer; typedef NSSize *NSSizePointer;
typedef NS_ENUM(NSUInteger, NSRectEdge) { NSRectEdgeMinX, NSRectEdgeMinY, NSRectEdgeMaxX, NSRectEdgeMaxY, NSMinXEdge = 0, NSMinYEdge, NSMaxXEdge, NSMaxYEdge };
typedef struct NSEdgeInsets { CGFloat top, left, bottom, right; } NSEdgeInsets;
FOUNDATION_EXPORT const NSPoint NSZeroPoint; FOUNDATION_EXPORT const NSSize NSZeroSize; FOUNDATION_EXPORT const NSRect NSZeroRect; FOUNDATION_EXPORT const NSEdgeInsets NSEdgeInsetsZero;
NS_INLINE NSEdgeInsets NSEdgeInsetsMake(CGFloat t, CGFloat l, CGFloat b, CGFloat r) { NSEdgeInsets i = {t, l, b, r}; return i; }
NS_INLINE NSPoint NSMakePoint(CGFloat x, CGFloat y) { NSPoint p = {x, y}; return p; }
NS_INLINE NSSize NSMakeSize(CGFloat w, CGFloat h) { NSSize s = {w, h}; return s; }
NS_INLINE NSRect NSMakeRect(CGFloat x, CGFloat y, CGFloat w, CGFloat h) { NSRect r = {{x, y}, {w, h}}; return r; }
NS_INLINE CGFloat NSMinX(NSRect r) { return r.origin.x; }
NS_INLINE CGFloat NSMinY(NSRect r) { return r.origin.y; }
NS_INLINE CGFloat NSMaxX(NSRect r) { return r.origin.x + r.size.width; }
NS_INLINE CGFloat NSMaxY(NSRect r) { return r.origin.y + r.size.height; }
NS_INLINE CGFloat NSMidX(NSRect r) { return r.origin.x + r.size.width * 0.5; }
NS_INLINE CGFloat NSMidY(NSRect r) { return r.origin.y + r.size.height * 0.5; }
NS_INLINE CGFloat NSWidth(NSRect r) { return r.size.width; }
NS_INLINE CGFloat NSHeight(NSRect r) { return r.size.height; }
FOUNDATION_EXPORT BOOL NSEqualPoints(NSPoint a, NSPoint b), NSEqualSizes(NSSize a, NSSize b), NSEqualRects(NSRect a, NSRect b), NSIsEmptyRect(NSRect r), NSPointInRect(NSPoint p, NSRect r), NSMouseInRect(NSPoint p, NSRect r, BOOL flipped),
    NSContainsRect(NSRect a, NSRect b), NSIntersectsRect(NSRect a, NSRect b), NSEdgeInsetsEqual(NSEdgeInsets a, NSEdgeInsets b);
typedef NS_OPTIONS(unsigned long long, NSAlignmentOptions) {
  NSAlignMinXInward = 1 << 0, NSAlignMinYInward = 1 << 1, NSAlignMaxXInward = 1 << 2, NSAlignMaxYInward = 1 << 3,
  NSAlignWidthInward = 1 << 4, NSAlignHeightInward = 1 << 5,
  NSAlignMinXOutward = 1 << 8, NSAlignMinYOutward = 1 << 9, NSAlignMaxXOutward = 1 << 10, NSAlignMaxYOutward = 1 << 11,
  NSAlignWidthOutward = 1 << 12, NSAlignHeightOutward = 1 << 13,
  NSAlignMinXNearest = 1 << 16, NSAlignMinYNearest = 1 << 17, NSAlignMaxXNearest = 1 << 18, NSAlignMaxYNearest = 1 << 19,
  NSAlignWidthNearest = 1 << 20, NSAlignHeightNearest = 1 << 21, NSAlignRectFlipped = 1ull << 63,
  NSAlignAllEdgesInward = 0xf, NSAlignAllEdgesOutward = 0xf00, NSAlignAllEdgesNearest = 0xf0000
};
FOUNDATION_EXPORT NSRect NSIntegralRectWithOptions(NSRect r, NSAlignmentOptions how);
FOUNDATION_EXPORT NSRect NSInsetRect(NSRect r, CGFloat x, CGFloat y), NSIntegralRect(NSRect r), NSUnionRect(NSRect a, NSRect b), NSIntersectionRect(NSRect a, NSRect b), NSOffsetRect(NSRect r, CGFloat x, CGFloat y), NSRectFromString(NSString *s);
FOUNDATION_EXPORT void NSDivideRect(NSRect r, NSRect *slice, NSRect *rest, CGFloat amount, NSRectEdge edge);
FOUNDATION_EXPORT NSString *NSStringFromPoint(NSPoint p), *NSStringFromSize(NSSize s), *NSStringFromRect(NSRect r);
FOUNDATION_EXPORT NSPoint NSPointFromString(NSString *s); FOUNDATION_EXPORT NSSize NSSizeFromString(NSString *s);
@interface NSValue (NSValueGeometryExtensions)
+ (NSValue *)valueWithPoint:(NSPoint)p;
+ (NSValue *)valueWithSize:(NSSize)s;
+ (NSValue *)valueWithRect:(NSRect)r;
+ (NSValue *)valueWithEdgeInsets:(NSEdgeInsets)i;
@property (readonly) NSPoint pointValue;
@property (readonly) NSSize sizeValue;
@property (readonly) NSRect rectValue;
@property (readonly) NSEdgeInsets edgeInsetsValue;
@end

@protocol NSLocking
- (void)lock;
- (void)unlock;
@end
@interface NSLock : NSObject <NSLocking> { void *_lock; NSString *_name; }
- (BOOL)tryLock;
- (BOOL)lockBeforeDate:(NSDate *)d;
@property (copy) NSString *name;
@end
@interface NSRecursiveLock : NSObject <NSLocking> { void *_lock; NSString *_name; }
- (BOOL)tryLock;
- (BOOL)lockBeforeDate:(NSDate *)d;
@property (copy) NSString *name;
@end
@interface NSCondition : NSObject <NSLocking> { void *_lock, *_changed; NSString *_name; }
- (void)wait;
- (BOOL)waitUntilDate:(NSDate *)d;
- (void)signal;
- (void)broadcast;
@property (copy) NSString *name;
@end
@interface NSConditionLock : NSObject <NSLocking> { NSCondition *_state; NSInteger _value; BOOL _held; NSString *_name; }
- (instancetype)initWithCondition:(NSInteger)c;
@property (readonly) NSInteger condition;
- (void)lockWhenCondition:(NSInteger)c;
- (BOOL)tryLock;
- (BOOL)tryLockWhenCondition:(NSInteger)c;
- (void)unlockWithCondition:(NSInteger)c;
- (BOOL)lockBeforeDate:(NSDate *)d;
- (BOOL)lockWhenCondition:(NSInteger)c beforeDate:(NSDate *)d;
@property (copy) NSString *name;
@end

typedef NS_ENUM(NSInteger, NSQualityOfService) { NSQualityOfServiceUserInteractive = 0x21, NSQualityOfServiceUserInitiated = 0x19, NSQualityOfServiceUtility = 0x11, NSQualityOfServiceBackground = 0x09, NSQualityOfServiceDefault = -1 };
FOUNDATION_EXPORT NSNotificationName const NSWillBecomeMultiThreadedNotification, NSDidBecomeSingleThreadedNotification, NSThreadWillExitNotification;
@interface NSThread : NSObject { id _target, _argument; SEL _selector; void (^_block)(void); NSMutableDictionary *_values; NSString *_name; CFRunLoopRef _loop; NSUInteger _stack; double _priority; NSInteger _quality; int _state; BOOL _cancelled, _main; NSMutableArray *_errands; NSMutableDictionary *_sources; }
@property (class, readonly, retain) NSThread *currentThread, *mainThread;
@property (class, readonly) BOOL isMainThread;
+ (void)detachNewThreadWithBlock:(void (^)(void))b;
+ (void)detachNewThreadSelector:(SEL)s toTarget:(id)o withObject:(id)a;
+ (BOOL)isMultiThreaded;
+ (void)sleepUntilDate:(NSDate *)d;
+ (void)sleepForTimeInterval:(NSTimeInterval)t;
+ (void)exit;
+ (double)threadPriority;
+ (BOOL)setThreadPriority:(double)p;
+ (NSArray *)callStackReturnAddresses;
+ (NSArray *)callStackSymbols;
@property (readonly, retain) NSMutableDictionary *threadDictionary;
@property double threadPriority;
@property NSQualityOfService qualityOfService;
@property (copy) NSString *name;
@property NSUInteger stackSize;
- (BOOL)isMainThread;
- (instancetype)initWithTarget:(id)o selector:(SEL)s object:(id)a;
- (instancetype)initWithBlock:(void (^)(void))b;
@property (readonly, getter=isExecuting) BOOL executing;
@property (readonly, getter=isFinished) BOOL finished;
@property (readonly, getter=isCancelled) BOOL cancelled;
- (void)cancel;
- (void)start;
- (void)main;
@end
@interface NSObject (NSThreadPerformAdditions)
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)a waitUntilDone:(BOOL)w modes:(NSArray *)modes;
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)a waitUntilDone:(BOOL)w;
- (void)performSelector:(SEL)s onThread:(NSThread *)t withObject:(id)a waitUntilDone:(BOOL)w modes:(NSArray *)modes;
- (void)performSelector:(SEL)s onThread:(NSThread *)t withObject:(id)a waitUntilDone:(BOOL)w;
- (void)performSelectorInBackground:(SEL)s withObject:(id)a;
@end

typedef struct { NSInteger majorVersion, minorVersion, patchVersion; } NSOperatingSystemVersion;
typedef NS_OPTIONS(uint64_t, NSActivityOptions) { NSActivityIdleDisplaySleepDisabled = 1ull << 40, NSActivityIdleSystemSleepDisabled = 1ull << 20, NSActivitySuddenTerminationDisabled = 1ull << 14, NSActivityAutomaticTerminationDisabled = 1ull << 15,
  NSActivityUserInitiated = 0x00FFFFFF, NSActivityBackground = 0xFF, NSActivityLatencyCritical = 0xFF00000000ull };
typedef NS_ENUM(NSInteger, NSProcessInfoThermalState) { NSProcessInfoThermalStateNominal, NSProcessInfoThermalStateFair, NSProcessInfoThermalStateSerious, NSProcessInfoThermalStateCritical };
FOUNDATION_EXPORT NSNotificationName const NSProcessInfoThermalStateDidChangeNotification, NSProcessInfoPowerStateDidChangeNotification;
FOUNDATION_EXPORT NSString *NSUserName(void), *NSFullUserName(void), *NSHomeDirectory(void), *NSHomeDirectoryForUser(NSString *u), *NSTemporaryDirectory(void);
@interface NSProcessInfo : NSObject { NSString *_name; }
@property (class, readonly, retain) NSProcessInfo *processInfo;
@property (readonly, copy) NSDictionary *environment;
@property (readonly, copy) NSArray *arguments;
@property (readonly, copy) NSString *hostName, *globallyUniqueString, *operatingSystemVersionString, *userName, *fullUserName;
@property (copy) NSString *processName;
@property (readonly) int processIdentifier;
@property (readonly) NSOperatingSystemVersion operatingSystemVersion;
@property (readonly) NSUInteger processorCount, activeProcessorCount;
@property (readonly) unsigned long long physicalMemory;
@property (readonly) NSTimeInterval systemUptime;
@property BOOL automaticTerminationSupportEnabled;
@property (readonly) NSProcessInfoThermalState thermalState;
@property (readonly, getter=isLowPowerModeEnabled) BOOL lowPowerModeEnabled;
- (NSUInteger)operatingSystem;
- (NSString *)operatingSystemName;
- (BOOL)isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion)v;
- (void)disableSuddenTermination;
- (void)enableSuddenTermination;
- (void)disableAutomaticTermination:(NSString *)why;
- (void)enableAutomaticTermination:(NSString *)why;
- (id<NSObject>)beginActivityWithOptions:(NSActivityOptions)o reason:(NSString *)why;
- (void)endActivity:(id<NSObject>)a;
- (void)performActivityWithOptions:(NSActivityOptions)o reason:(NSString *)why usingBlock:(void (^)(void))b;
@end
@interface NSUUID : NSObject <NSCopying, NSSecureCoding>
+ (instancetype)UUID;
- (instancetype)initWithUUIDString:(NSString *)s;
- (instancetype)initWithUUIDBytes:(const unsigned char *)b;
- (void)getUUIDBytes:(unsigned char *)b;
@property (readonly, copy) NSString *UUIDString;
@end
#if !__has_feature(objc_arc)
@interface NSAutoreleasePool : NSObject { void *_pool; }
+ (void)addObject:(id)o;
- (void)addObject:(id)o;
- (void)drain;
@end
#endif
