/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSPlaces.h>
#include <CoreFoundation/CFNotificationCenter.h>
@class NSOperationQueue;
typedef NSString *NSNotificationName;
@interface NSNotification : NSObject <NSCopying> { NSString *_name; id _object; NSDictionary *_info; }
@property (readonly, copy) NSNotificationName name;
@property (readonly, retain) id object;
@property (readonly, copy) NSDictionary *userInfo;
- (instancetype)initWithName:(NSNotificationName)n object:(id)o userInfo:(NSDictionary *)i;
+ (instancetype)notificationWithName:(NSNotificationName)n object:(id)o;
+ (instancetype)notificationWithName:(NSNotificationName)n object:(id)o userInfo:(NSDictionary *)i;
@end
@interface NSNotificationCenter : NSObject { NSMutableDictionary *_entries; void *_lock; unsigned long _next; }
@property (class, readonly, retain) NSNotificationCenter *defaultCenter;
- (void)addObserver:(id)o selector:(SEL)s name:(NSNotificationName)n object:(id)from;
- (void)postNotification:(NSNotification *)n;
- (void)postNotificationName:(NSNotificationName)n object:(id)o;
- (void)postNotificationName:(NSNotificationName)n object:(id)o userInfo:(NSDictionary *)i;
- (void)removeObserver:(id)o;
- (void)removeObserver:(id)o name:(NSNotificationName)n object:(id)from;
- (id<NSObject>)addObserverForName:(NSNotificationName)n object:(id)from queue:(NSOperationQueue *)q usingBlock:(void (^)(NSNotification *n))b;
@end

@interface NSCache<Key, Item> : NSObject { CFMutableDictionaryRef _items; NSMutableArray *_order; void *_lock; NSUInteger _cost, _count_limit, _cost_limit; id _delegate; NSString *_name; }
@property (copy) NSString *name;
@property (assign) id delegate;
@property NSUInteger totalCostLimit, countLimit;
@property BOOL evictsObjectsWithDiscardedContent;
- (Item)objectForKey:(Key)k;
- (void)setObject:(Item)o forKey:(Key)k;
- (void)setObject:(Item)o forKey:(Key)k cost:(NSUInteger)c;
- (void)removeObjectForKey:(Key)k;
- (void)removeAllObjects;
@end
@protocol NSCacheDelegate <NSObject>
@optional
- (void)cache:(NSCache *)c willEvictObject:(id)o;
@end

FOUNDATION_EXPORT NSString *const NSGlobalDomain, *const NSArgumentDomain, *const NSRegistrationDomain;
FOUNDATION_EXPORT NSNotificationName const NSUserDefaultsDidChangeNotification;
@interface NSUserDefaults : NSObject { NSString *_suite; NSMutableDictionary *_registered; }
@property (class, readonly, retain) NSUserDefaults *standardUserDefaults;
+ (void)resetStandardUserDefaults;
- (instancetype)initWithSuiteName:(NSString *)s;
- (id)objectForKey:(NSString *)k;
- (void)setObject:(id)o forKey:(NSString *)k;
- (void)removeObjectForKey:(NSString *)k;
- (NSString *)stringForKey:(NSString *)k;
- (NSArray *)arrayForKey:(NSString *)k;
- (NSDictionary *)dictionaryForKey:(NSString *)k;
- (NSData *)dataForKey:(NSString *)k;
- (NSArray *)stringArrayForKey:(NSString *)k;
- (NSInteger)integerForKey:(NSString *)k;
- (float)floatForKey:(NSString *)k;
- (double)doubleForKey:(NSString *)k;
- (BOOL)boolForKey:(NSString *)k;
- (NSURL *)URLForKey:(NSString *)k;
- (void)setInteger:(NSInteger)v forKey:(NSString *)k;
- (void)setFloat:(float)v forKey:(NSString *)k;
- (void)setDouble:(double)v forKey:(NSString *)k;
- (void)setBool:(BOOL)v forKey:(NSString *)k;
- (void)setURL:(NSURL *)u forKey:(NSString *)k;
- (void)registerDefaults:(NSDictionary *)d;
- (void)addSuiteNamed:(NSString *)s;
- (void)removeSuiteNamed:(NSString *)s;
- (NSDictionary *)dictionaryRepresentation;
@property (readonly, copy) NSArray *volatileDomainNames;
- (NSDictionary *)volatileDomainForName:(NSString *)n;
- (void)setVolatileDomain:(NSDictionary *)d forName:(NSString *)n;
- (void)removeVolatileDomainForName:(NSString *)n;
- (NSDictionary *)persistentDomainForName:(NSString *)n;
- (void)setPersistentDomain:(NSDictionary *)d forName:(NSString *)n;
- (void)removePersistentDomainForName:(NSString *)n;
- (BOOL)synchronize;
- (BOOL)objectIsForcedForKey:(NSString *)k;
@end
