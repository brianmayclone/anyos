// NSUserDefaults on CFPreferences, and NSCache.
#import "private.h"
#import <Foundation/NSKeys.h>
#include <crt_externs.h>
#include <pthread.h>
#define AUTO(o) [(id)(o) autorelease]

NSString *const NSGlobalDomain = @"NSGlobalDomain", *const NSArgumentDomain = @"NSArgumentDomain", *const NSRegistrationDomain = @"NSRegistrationDomain";
NSNotificationName const NSUserDefaultsDidChangeNotification = @"NSUserDefaultsDidChangeNotification";

// `-key value` on the command line.
static NSDictionary *command_line(void) {
  static NSDictionary *all; static dispatch_once_t once;
  dispatch_once(&once, ^{
    // Programs take arguments out of the list, which then ends early.
    NSMutableDictionary *d = [[NSMutableDictionary alloc] init]; char **v = *_NSGetArgv(); int n = *_NSGetArgc();
    for (int i = 1; i + 1 < n && v[i] && v[i + 1]; i++) if (v[i][0] == '-' && v[i][1] && v[i][1] != '-' && v[i + 1][0] != '-') {
      NSString *k = [NSString stringWithUTF8String:v[i] + 1], *s = [NSString stringWithUTF8String:v[i + 1]]; if (k && s) [d setObject:s forKey:k]; i++;
    }
    all = d;
  });
  return all;
}
// Domains that only last as long as the program. Chromium takes the arguments away.
static NSMutableDictionary *domains(void) {
  static NSMutableDictionary *all; static dispatch_once_t once;
  dispatch_once(&once, ^{ all = [[NSMutableDictionary alloc] initWithObjectsAndKeys:command_line(), NSArgumentDomain, nil]; });
  return all;
}
static NSDictionary *volatile_domain(NSString *n) { NSMutableDictionary *all = domains(); @synchronized(all) { return [[[all objectForKey:n] retain] autorelease]; } }
static NSDictionary *arguments(void) { return volatile_domain(NSArgumentDomain); }
@implementation NSUserDefaults
#define APP ((CFStringRef)(_suite ? _suite : (NSString *)kCFPreferencesCurrentApplication))
static NSUserDefaults *standard; static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
+ (NSUserDefaults *)standardUserDefaults { pthread_mutex_lock(&lock); if (!standard) standard = [[self alloc] init]; id d = [[standard retain] autorelease]; pthread_mutex_unlock(&lock); return d; }
+ (void)resetStandardUserDefaults { pthread_mutex_lock(&lock); id old = standard; standard = nil; pthread_mutex_unlock(&lock); [old synchronize]; [old release]; }
- (id)init { return [self initWithSuiteName:nil]; }
- (id)initWithUser:(NSString *)u { return [self initWithSuiteName:nil]; }
- (id)initWithSuiteName:(NSString *)s { if ([s isEqualToString:NSGlobalDomain]) { [self release]; return nil; } if ((self = [super init])) { _suite = [s copy]; _registered = [[NSMutableDictionary alloc] init]; } return self; }
- (void)dealloc { [_suite release]; [_registered release]; [super dealloc]; }
- (id)objectForKey:(NSString *)k {
  if (!k) return nil;
  id v = [arguments() objectForKey:k]; if (v) return v;
  if ((v = (id)CFPreferencesCopyAppValue((CFStringRef)k, APP))) return [v autorelease];
  @synchronized(_registered) { return [[[_registered objectForKey:k] retain] autorelease]; }
}
// Changes are written soon after, and at the end of the program.
static BOOL pending;
static void save(void) { CFPreferencesAppSynchronize(kCFPreferencesCurrentApplication); }
- (void)_changed {
  static dispatch_once_t once; dispatch_once(&once, ^{ atexit(save); });
  if (!__atomic_exchange_n(&pending, YES, __ATOMIC_ACQ_REL)) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2), dispatch_get_global_queue(0, 0), ^{ __atomic_store_n(&pending, NO, __ATOMIC_RELEASE); [self synchronize]; });
  [[NSNotificationCenter defaultCenter] postNotificationName:NSUserDefaultsDidChangeNotification object:self];
}
- (void)setObject:(id)o forKey:(NSString *)k {
  CHECK_NIL(k);
  if (o && !CFPropertyListIsValid((CFTypeRef)o, kCFPropertyListBinaryFormat_v1_0)) _MXERaise(NSInvalidArgumentException, @"Attempt to insert non-property list object %@ for key %@", o, k);
  // The stored value must not change with an object of the program.
  id v = o ? (id)CFPropertyListCreateDeepCopy(DEFAULT, (CFTypeRef)o, kCFPropertyListImmutable) : nil;
  // Observers are a part of Foundation, which a program may not have.
  BOOL tell = [self respondsToSelector:@selector(willChangeValueForKey:)]; if (tell) [self willChangeValueForKey:k];
  CFPreferencesSetAppValue((CFStringRef)k, (CFTypeRef)v, APP); [v release]; if (tell) [self didChangeValueForKey:k];
  [self _changed];
}
- (void)removeObjectForKey:(NSString *)k { [self setObject:nil forKey:k]; }
static id of(id v, Class c) { return [v isKindOfClass:c] ? v : nil; }
- (NSString *)stringForKey:(NSString *)k { id v = [self objectForKey:k]; return [v isKindOfClass:[NSNumber class]] ? [v stringValue] : of(v, [NSString class]); }
- (NSArray *)arrayForKey:(NSString *)k { return of([self objectForKey:k], [NSArray class]); }
- (NSDictionary *)dictionaryForKey:(NSString *)k { return of([self objectForKey:k], [NSDictionary class]); }
- (NSData *)dataForKey:(NSString *)k { return of([self objectForKey:k], [NSData class]); }
- (NSArray *)stringArrayForKey:(NSString *)k { NSArray *a = [self arrayForKey:k]; for (id o in a) if (![o isKindOfClass:[NSString class]]) return nil; return a; }
#define NUMBER(name) id v = [self objectForKey:k]; return [v isKindOfClass:[NSNumber class]] || [v isKindOfClass:[NSString class]] ? [v name] : 0
- (NSInteger)integerForKey:(NSString *)k { NUMBER(integerValue); }
- (float)floatForKey:(NSString *)k { NUMBER(floatValue); }
- (double)doubleForKey:(NSString *)k { NUMBER(doubleValue); }
- (BOOL)boolForKey:(NSString *)k { NUMBER(boolValue); }
- (NSURL *)URLForKey:(NSString *)k { NSString *s = of([self objectForKey:k], [NSString class]); return !s ? nil : [s rangeOfString:@"://"].length ? [NSURL URLWithString:s] : [NSURL fileURLWithPath:[s stringByExpandingTildeInPath]]; }
- (void)setInteger:(NSInteger)v forKey:(NSString *)k { [self setObject:[NSNumber numberWithInteger:v] forKey:k]; }
- (void)setFloat:(float)v forKey:(NSString *)k { [self setObject:[NSNumber numberWithFloat:v] forKey:k]; }
- (void)setDouble:(double)v forKey:(NSString *)k { [self setObject:[NSNumber numberWithDouble:v] forKey:k]; }
- (void)setBool:(BOOL)v forKey:(NSString *)k { [self setObject:[NSNumber numberWithBool:v] forKey:k]; }
- (void)setURL:(NSURL *)u forKey:(NSString *)k { [self setObject:[u isFileURL] ? [[u path] stringByAbbreviatingWithTildeInPath] : [u absoluteString] forKey:k]; }
- (void)registerDefaults:(NSDictionary *)d { @synchronized(_registered) { [_registered addEntriesFromDictionary:d]; } }
- (void)addSuiteNamed:(NSString *)s { CFPreferencesAddSuitePreferencesToApp(APP, (CFStringRef)s); }
- (void)removeSuiteNamed:(NSString *)s { CFPreferencesRemoveSuitePreferencesFromApp(APP, (CFStringRef)s); }
static NSDictionary *stored(CFStringRef app) { NSDictionary *d = AUTO(CFPreferencesCopyMultiple(NULL, app, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)); return d ? d : [NSDictionary dictionary]; }
- (NSDictionary *)dictionaryRepresentation {
  NSMutableDictionary *d = [NSMutableDictionary dictionary]; @synchronized(_registered) { [d addEntriesFromDictionary:_registered]; }
  [d addEntriesFromDictionary:stored(kCFPreferencesAnyApplication)]; [d addEntriesFromDictionary:stored(APP)]; [d addEntriesFromDictionary:arguments()]; return d;
}
- (NSArray *)volatileDomainNames { NSMutableDictionary *all = domains(); @synchronized(all) { return [[all allKeys] arrayByAddingObject:NSRegistrationDomain]; } }
- (NSDictionary *)volatileDomainForName:(NSString *)n { if (![n isEqualToString:NSRegistrationDomain]) return n ? volatile_domain(n) : nil; @synchronized(_registered) { return [[_registered copy] autorelease]; } }
- (void)setVolatileDomain:(NSDictionary *)d forName:(NSString *)n {
  CHECK_NIL(n); NSMutableDictionary *all = domains();
  if ([n isEqualToString:NSRegistrationDomain]) @synchronized(_registered) { [_registered setDictionary:d ? d : [NSDictionary dictionary]]; }
  else @synchronized(all) { if (d) [all setObject:[[d copy] autorelease] forKey:n]; else [all removeObjectForKey:n]; }
}
- (void)removeVolatileDomainForName:(NSString *)n { [self setVolatileDomain:nil forName:n]; }
static CFStringRef domain(NSString *n) { return [n isEqualToString:NSGlobalDomain] ? kCFPreferencesAnyApplication : (CFStringRef)n; }
- (NSDictionary *)persistentDomainForName:(NSString *)n { NSDictionary *d = stored(domain(n)); return [d count] ? d : nil; }
- (void)setPersistentDomain:(NSDictionary *)d forName:(NSString *)n {
  NSMutableArray *old = [NSMutableArray arrayWithArray:[stored(domain(n)) allKeys]]; [old removeObjectsInArray:[d allKeys]];
  CFPreferencesSetMultiple((CFDictionaryRef)d, (CFArrayRef)old, domain(n), kCFPreferencesCurrentUser, kCFPreferencesAnyHost); CFPreferencesSynchronize(domain(n), kCFPreferencesCurrentUser, kCFPreferencesAnyHost); [self _changed];
}
- (void)removePersistentDomainForName:(NSString *)n { [self setPersistentDomain:[NSDictionary dictionary] forName:n]; }
- (BOOL)synchronize { return CFPreferencesAppSynchronize(APP); }
- (BOOL)objectIsForcedForKey:(NSString *)k { return NO; }
- (BOOL)objectIsForcedForKey:(NSString *)k inDomain:(NSString *)d { return NO; }
@end

// ---- NSCache

@interface MXECached : NSObject { @public id key, object; NSUInteger cost; }
@end
@implementation MXECached
- (void)dealloc { [key release]; [object release]; [super dealloc]; }
@end
@implementation NSCache
#define LOCK pthread_mutex_lock(_lock)
#define UNLOCK pthread_mutex_unlock(_lock)
- (id)init { if ((self = [super init])) { _items = CFDictionaryCreateMutable(DEFAULT, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); _order = [[NSMutableArray alloc] init]; _lock = malloc(sizeof(pthread_mutex_t)); pthread_mutex_init(_lock, NULL); } return self; }
- (void)dealloc { CFRelease(_items); [_order release]; [_name release]; pthread_mutex_destroy(_lock); free(_lock); [super dealloc]; }
- (NSString *)name { return _name ? _name : @""; }
- (void)setName:(NSString *)n { n = [n copy]; [_name release]; _name = n; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (BOOL)evictsObjectsWithDiscardedContent { return YES; }
- (void)setEvictsObjectsWithDiscardedContent:(BOOL)e {}
- (NSUInteger)countLimit { return _count_limit; }
- (NSUInteger)totalCostLimit { return _cost_limit; }
// Removes the objects that were added first. The caller tells the delegate.
- (NSArray *)_shrink {
  NSMutableArray *gone = nil;
  while ([_order count] && ((_count_limit && [_order count] > _count_limit) || (_cost_limit && _cost > _cost_limit))) {
    MXECached *c = [_order objectAtIndex:0]; if (!gone) gone = [NSMutableArray array];
    [gone addObject:c]; _cost -= c->cost; CFDictionaryRemoveValue(_items, c->key); [_order removeObjectAtIndex:0];
  }
  return gone;
}
- (void)_tell:(NSArray *)gone { if ([_delegate respondsToSelector:@selector(cache:willEvictObject:)]) for (MXECached *c in gone) [_delegate cache:self willEvictObject:c->object]; }
- (void)setCountLimit:(NSUInteger)n { LOCK; _count_limit = n; NSArray *gone = [self _shrink]; UNLOCK; [self _tell:gone]; }
- (void)setTotalCostLimit:(NSUInteger)n { LOCK; _cost_limit = n; NSArray *gone = [self _shrink]; UNLOCK; [self _tell:gone]; }
- (id)objectForKey:(id)k { if (!k) return nil; LOCK; MXECached *c = (MXECached *)CFDictionaryGetValue(_items, k); id o = c ? [c->object retain] : nil; UNLOCK; return [o autorelease]; }
- (void)setObject:(id)o forKey:(id)k { [self setObject:o forKey:k cost:0]; }
- (void)removeObjectForKey:(id)k { if (!k) return; LOCK; MXECached *c = [(MXECached *)CFDictionaryGetValue(_items, k) retain]; if (c) { _cost -= c->cost; [_order removeObjectIdenticalTo:c]; CFDictionaryRemoveValue(_items, k); } UNLOCK; [c release]; }
- (void)setObject:(id)o forKey:(id)k cost:(NSUInteger)n {
  CHECK_NIL(o); CHECK_NIL(k); [self removeObjectForKey:k];
  MXECached *c = [[MXECached alloc] init]; c->key = [k retain]; c->object = [o retain]; c->cost = n;
  LOCK; CFDictionarySetValue(_items, k, c); [_order addObject:c]; _cost += n; NSArray *gone = [self _shrink]; UNLOCK; [c release]; [self _tell:gone];
}
- (void)removeAllObjects { LOCK; NSArray *old = _order; _order = [[NSMutableArray alloc] init]; CFDictionaryRemoveAllValues(_items); _cost = 0; UNLOCK; [old release]; }
@end

// Nobody prescribes settings here.
Boolean CFPreferencesAppValueIsForced(CFStringRef key, CFStringRef app) { return false; }
