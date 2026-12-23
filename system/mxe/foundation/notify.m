// NSNotification, NSNotificationCenter and CFNotificationCenter, which is the
// same object.
#import "private.h"
#import <Foundation/NSNotes.h>
#include <pthread.h>

@implementation NSNotification
- (id)initWithName:(NSString *)n object:(id)o userInfo:(NSDictionary *)i { CHECK_NIL(n); if ((self = [super init])) { _name = [n copy]; _object = [o retain]; _info = [i retain]; } return self; }
- (id)init { [self release]; _MXERaise(NSInvalidArgumentException, @"*** -[NSNotification init]: a notification needs a name"); }
+ (id)notificationWithName:(NSString *)n object:(id)o { return [self notificationWithName:n object:o userInfo:nil]; }
+ (id)notificationWithName:(NSString *)n object:(id)o userInfo:(NSDictionary *)i { return [[[self alloc] initWithName:n object:o userInfo:i] autorelease]; }
- (void)dealloc { [_name release]; [_object release]; [_info release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSString *)name { return _name; }
- (id)object { return _object; }
- (NSDictionary *)userInfo { return _info; }
- (NSString *)description { return [NSString stringWithFormat:@"%@ {name = %@; object = %@; userInfo = %@}", [super description], [self name], [self object], [self userInfo]]; }
@end

@interface MXEObserver : NSObject { @public id weak; const void *address; id source; SEL selector; void (^block)(NSNotification *); id queue; CFNotificationCallback callback; unsigned long number; BOOL gone; }
@end
@implementation MXEObserver
- (void)dealloc { objc_destroyWeak(&weak); [block release]; [queue release]; [super dealloc]; }
@end

@interface NSObject (MXEQueue)
+ (id)currentQueue;
- (void)addOperationWithBlock:(void (^)(void))b;
@end

@implementation NSNotificationCenter
#define LOCK pthread_mutex_lock(_lock)
#define UNLOCK pthread_mutex_unlock(_lock)
+ (NSNotificationCenter *)defaultCenter { static id center; static dispatch_once_t once; dispatch_once(&once, ^{ center = [[NSNotificationCenter alloc] init]; }); return center; }
- (id)init { if ((self = [super init])) { _entries = [[NSMutableDictionary alloc] init]; _lock = malloc(sizeof(pthread_mutex_t)); pthread_mutex_init(_lock, NULL); } return self; }
- (void)dealloc { [_entries release]; pthread_mutex_destroy(_lock); free(_lock); [super dealloc]; }
static id key(NSString *n) { return n ? (id)n : [NSNull null]; }
- (void)_add:(MXEObserver *)o name:(NSString *)n {
  LOCK; o->number = _next++; NSMutableArray *a = [_entries objectForKey:key(n)];
  if (!a) { a = [[NSMutableArray alloc] init]; [_entries setObject:a forKey:key(n)]; [a release]; }
  // Entries of objects that no longer exist go away when others come.
  NSMutableArray *dead = nil;
  for (MXEObserver *x in a) if (x->selector) { id live = objc_loadWeakRetained(&x->weak); if (!live) { if (!dead) dead = [[NSMutableArray alloc] init]; [dead addObject:x]; } else [live autorelease]; }
  if (dead) { [a removeObjectsInArray:dead]; }
  [a addObject:o]; UNLOCK; [dead release];
}
- (void)addObserver:(id)o selector:(SEL)s name:(NSString *)n object:(id)from {
  if (!o || !s) return;
  MXEObserver *x = [[MXEObserver alloc] init]; objc_initWeak(&x->weak, o); x->address = o; x->selector = s; x->source = from; [self _add:x name:n]; [x release];
}
- (id)addObserverForName:(NSString *)n object:(id)from queue:(NSOperationQueue *)q usingBlock:(void (^)(NSNotification *))b {
  CHECK_NIL(b); MXEObserver *x = [[[MXEObserver alloc] init] autorelease]; x->address = x; x->block = [b copy]; x->queue = [(id)q retain]; x->source = from; [self _add:x name:n]; return x;
}
- (void)_remove:(const void *)o name:(NSString *)n object:(const void *)from everywhere:(BOOL)all {
  NSMutableArray *gone = [[NSMutableArray alloc] init]; LOCK;
  for (id k in n ? [NSArray arrayWithObject:n] : [_entries allKeys]) {
    NSMutableArray *a = [_entries objectForKey:k];
    for (NSUInteger i = [a count]; i--;) { MXEObserver *x = [a objectAtIndex:i]; if ((!o || x->address == o) && (all || !from || x->source == from)) { x->gone = YES; [gone addObject:x]; [a removeObjectAtIndex:i]; } }
    if (a && ![a count]) [_entries removeObjectForKey:k];
  }
  UNLOCK; [gone release];
}
- (void)removeObserver:(id)o { if (o) [self _remove:o name:nil object:nil everywhere:YES]; }
- (void)removeObserver:(id)o name:(NSString *)n object:(id)from { if (o) [self _remove:o name:n object:from everywhere:NO]; }
- (void)postNotificationName:(NSString *)n object:(id)o { [self postNotificationName:n object:o userInfo:nil]; }
- (void)postNotificationName:(NSString *)n object:(id)o userInfo:(NSDictionary *)i { NSNotification *x = [[NSNotification alloc] initWithName:n object:o userInfo:i]; @try { [self postNotification:x]; } @finally { [x release]; } }
- (void)postNotification:(NSNotification *)n {
  CHECK_NIL(n); NSString *name = [n name]; id from = [n object]; NSMutableArray *to = nil;
  LOCK; NSArray *a = [_entries objectForKey:name], *b = [_entries objectForKey:[NSNull null]]; NSUInteger i = 0, j = 0, na = [a count], nb = [b count];
  while (i < na || j < nb) {
    MXEObserver *x = i < na ? [a objectAtIndex:i] : nil, *y = j < nb ? [b objectAtIndex:j] : nil;
    if (!x || (y && y->number < x->number)) { x = y; j++; } else i++;
    if (!x->source || x->source == from) { if (!to) to = [[NSMutableArray alloc] init]; [to addObject:x]; }
  }
  UNLOCK;
  @try {
    for (MXEObserver *x in to) {
      if (x->gone) continue;
      if (x->callback) x->callback((CFNotificationCenterRef)self, (void *)x->address, (CFStringRef)name, from, (CFDictionaryRef)[n userInfo]);
      else if (x->selector) { id o = objc_loadWeakRetained(&x->weak); if (o) { @try { ((void (*)(id, SEL, id))objc_msgSend)(o, x->selector, n); } @finally { [o release]; } } }
      else if (x->queue && [[x->queue class] currentQueue] != x->queue) {
        // The sender waits until the block has run.
        dispatch_semaphore_t done = dispatch_semaphore_create(0); [x->queue addOperationWithBlock:^{ x->block(n); dispatch_semaphore_signal(done); }]; dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER); dispatch_release(done);
      } else x->block(n);
    }
  } @finally { [to release]; }
}
- (void)_call:(CFNotificationCallback)f address:(const void *)o name:(NSString *)n object:(const void *)from { MXEObserver *x = [[MXEObserver alloc] init]; x->address = o; x->callback = f; x->source = (id)from; [self _add:x name:n]; [x release]; }
@end

#define CENTER ((NSNotificationCenter *)c)
CFTypeID CFNotificationCenterGetTypeID(void) { return CFGetTypeID((CFTypeRef)[NSNotificationCenter defaultCenter]); }
CFNotificationCenterRef CFNotificationCenterGetLocalCenter(void) { return (CFNotificationCenterRef)[NSNotificationCenter defaultCenter]; }
// Both reach only this process.
CFNotificationCenterRef CFNotificationCenterGetDistributedCenter(void) { static id center; static dispatch_once_t once; dispatch_once(&once, ^{ center = [[NSNotificationCenter alloc] init]; }); return (CFNotificationCenterRef)center; }
CFNotificationCenterRef CFNotificationCenterGetDarwinNotifyCenter(void) { static id center; static dispatch_once_t once; dispatch_once(&once, ^{ center = [[NSNotificationCenter alloc] init]; }); return (CFNotificationCenterRef)center; }
void CFNotificationCenterAddObserver(CFNotificationCenterRef c, const void *o, CFNotificationCallback f, CFStringRef n, const void *from, CFNotificationSuspensionBehavior b) { [CENTER _call:f address:o name:(NSString *)n object:from]; }
void CFNotificationCenterRemoveObserver(CFNotificationCenterRef c, const void *o, CFStringRef n, const void *from) { if (o) [CENTER _remove:o name:(NSString *)n object:from everywhere:NO]; }
void CFNotificationCenterRemoveEveryObserver(CFNotificationCenterRef c, const void *o) { if (o) [CENTER _remove:o name:nil object:NULL everywhere:YES]; }
void CFNotificationCenterPostNotification(CFNotificationCenterRef c, CFStringRef n, const void *o, CFDictionaryRef i, Boolean now) { [CENTER postNotificationName:(NSString *)n object:(id)o userInfo:(NSDictionary *)i]; }
void CFNotificationCenterPostNotificationWithOptions(CFNotificationCenterRef c, CFStringRef n, const void *o, CFDictionaryRef i, CFOptionFlags f) { CFNotificationCenterPostNotification(c, n, o, i, true); }
