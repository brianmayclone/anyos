// Locks, NSThread and messages to other threads.
#import "../private.h"
#include <errno.h>
#include <math.h>
#include <pthread.h>
#include <sys/time.h>
#include <unistd.h>

#define NAME - (NSString *)name { return _name; } - (void)setName:(NSString *)n { n = [n copy]; [_name release]; _name = n; }
static struct timespec until(NSDate *d) { double t = MIN(MAX([d timeIntervalSince1970], 0), 4e9), s = floor(t); return (struct timespec){(time_t)s, (long)((t - s) * 1e9)}; }
static void *mutex(int type) { pthread_mutexattr_t a; pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, type); pthread_mutex_t *m = malloc(sizeof *m); pthread_mutex_init(m, &a); pthread_mutexattr_destroy(&a); return m; }
static void drop_mutex(void *m) { pthread_mutex_destroy(m); free(m); }
// macOS has no mutex with a time limit.
static BOOL lock_before(pthread_mutex_t *m, NSDate *d) {
  for (useconds_t wait = 50; pthread_mutex_trylock(m); wait = MIN(wait * 2, 2000)) { if ([d timeIntervalSinceNow] <= 0) return NO; usleep(wait); }
  return YES;
}
@implementation NSLock
- (id)init { if ((self = [super init])) _lock = mutex(PTHREAD_MUTEX_ERRORCHECK); return self; }
- (void)dealloc { drop_mutex(_lock); [_name release]; [super dealloc]; }
- (void)lock { if (pthread_mutex_lock(_lock) == EDEADLK) { NSLog(@"*** -[NSLock lock]: deadlock (%@)", self); for (;;) pause(); } }
- (void)unlock { if (pthread_mutex_unlock(_lock)) NSLog(@"*** -[NSLock unlock]: lock (%@) unlocked when not locked", self); }
- (BOOL)tryLock { return !pthread_mutex_trylock(_lock); }
- (BOOL)lockBeforeDate:(NSDate *)d { return lock_before(_lock, d); }
NAME
@end
@implementation NSRecursiveLock
- (id)init { if ((self = [super init])) _lock = mutex(PTHREAD_MUTEX_RECURSIVE); return self; }
- (void)dealloc { drop_mutex(_lock); [_name release]; [super dealloc]; }
- (void)lock { pthread_mutex_lock(_lock); }
- (void)unlock { pthread_mutex_unlock(_lock); }
- (BOOL)tryLock { return !pthread_mutex_trylock(_lock); }
- (BOOL)lockBeforeDate:(NSDate *)d { return lock_before(_lock, d); }
NAME
@end
@implementation NSCondition
- (id)init { if ((self = [super init])) { _lock = mutex(PTHREAD_MUTEX_DEFAULT); _changed = malloc(sizeof(pthread_cond_t)); pthread_cond_init(_changed, NULL); } return self; }
- (void)dealloc { pthread_cond_destroy(_changed); free(_changed); drop_mutex(_lock); [_name release]; [super dealloc]; }
- (void)lock { pthread_mutex_lock(_lock); }
- (void)unlock { pthread_mutex_unlock(_lock); }
- (void)wait { pthread_cond_wait(_changed, _lock); }
- (BOOL)waitUntilDate:(NSDate *)d { struct timespec t = until(d); return !pthread_cond_timedwait(_changed, _lock, &t); }
- (void)signal { pthread_cond_signal(_changed); }
- (void)broadcast { pthread_cond_broadcast(_changed); }
NAME
@end
@implementation NSConditionLock
- (id)init { return [self initWithCondition:0]; }
- (id)initWithCondition:(NSInteger)c { if ((self = [super init])) { _state = [[NSCondition alloc] init]; _value = c; } return self; }
- (void)dealloc { [_state release]; [_name release]; [super dealloc]; }
- (NSInteger)condition { return _value; }
- (BOOL)_take:(BOOL)any value:(NSInteger)c before:(NSDate *)d {
  [_state lock]; BOOL good = YES;
  while (_held || (!any && _value != c)) { if (!d) [_state wait]; else if (![_state waitUntilDate:d] && (_held || (!any && _value != c))) { good = NO; break; } }
  if (good) _held = YES;
  [_state unlock]; return good;
}
- (void)lock { [self _take:YES value:0 before:nil]; }
- (void)lockWhenCondition:(NSInteger)c { [self _take:NO value:c before:nil]; }
- (BOOL)tryLock { return [self _take:YES value:0 before:[NSDate distantPast]]; }
- (BOOL)tryLockWhenCondition:(NSInteger)c { return [self _take:NO value:c before:[NSDate distantPast]]; }
- (BOOL)lockBeforeDate:(NSDate *)d { return [self _take:YES value:0 before:d]; }
- (BOOL)lockWhenCondition:(NSInteger)c beforeDate:(NSDate *)d { return [self _take:NO value:c before:d]; }
- (void)unlock { [_state lock]; _held = NO; [_state broadcast]; [_state unlock]; }
- (void)unlockWithCondition:(NSInteger)c { [_state lock]; _held = NO; _value = c; [_state broadcast]; [_state unlock]; }
NAME
@end

// ---- NSThread

NSNotificationName const NSWillBecomeMultiThreadedNotification = @"NSWillBecomeMultiThreadedNotification", NSDidBecomeSingleThreadedNotification = @"NSDidBecomeSingleThreadedNotification", NSThreadWillExitNotification = @"NSThreadWillExitNotification";
static pthread_key_t current; static NSThread *first; static BOOL several;
// A message for another thread, and what a source knows: whose messages, in which mode.
@interface MXEErrand : NSObject { @public void (^work)(void); NSArray *modes; } @end
@implementation MXEErrand - (void)dealloc { [work release]; [modes release]; [super dealloc]; } @end
@interface MXEErrands : NSObject { @public NSThread *thread; NSString *mode; } @end
@implementation MXEErrands - (void)dealloc { [thread release]; [mode release]; [super dealloc]; } @end
@interface NSThread (Errands) - (void)_errandsIn:(NSString *)mode; @end
static void errands(void *info) { MXEErrands *of = [(MXEErrands *)info retain]; @try { [of->thread _errandsIn:of->mode]; } @finally { [of release]; } }
static pthread_mutex_t guard = PTHREAD_MUTEX_INITIALIZER; // protects `_loop`, `_errands` and `_sources`
enum { NEW, STARTED, RUNNING, DONE };
@interface NSThread (MXEThread)
- (void)_run;
- (void)_end;
@end
static void ended(void *t) { [(NSThread *)t _end]; [(NSThread *)t release]; }
@implementation NSThread
+ (void)load { pthread_key_create(&current, ended); }
+ (NSThread *)mainThread { static dispatch_once_t once; dispatch_once(&once, ^{ first = [[NSThread alloc] init]; first->_main = YES; first->_state = RUNNING; first->_loop = CFRunLoopGetMain(); }); return first; }
+ (NSThread *)currentThread {
  if (pthread_main_np()) return [self mainThread];
  NSThread *t = pthread_getspecific(current);
  // A thread that Foundation did not start.
  if (!t) { t = [[NSThread alloc] init]; t->_state = RUNNING; t->_loop = CFRunLoopGetCurrent(); pthread_setspecific(current, t); }
  return t;
}
+ (BOOL)isMainThread { return pthread_main_np() != 0; }
+ (BOOL)isMultiThreaded { return several; }
+ (void)detachNewThreadWithBlock:(void (^)(void))b { NSThread *t = [[self alloc] initWithBlock:b]; [t start]; [t release]; }
+ (void)detachNewThreadSelector:(SEL)s toTarget:(id)o withObject:(id)a { NSThread *t = [[self alloc] initWithTarget:o selector:s object:a]; [t start]; [t release]; }
+ (void)sleepUntilDate:(NSDate *)d { [self sleepForTimeInterval:[d timeIntervalSinceNow]]; }
+ (void)sleepForTimeInterval:(NSTimeInterval)t { if (t <= 0) return; struct timespec w = {(time_t)MIN(t, 4e9), (long)((t - floor(t)) * 1e9)}; while (nanosleep(&w, &w) && errno == EINTR); }
+ (void)exit { pthread_exit(NULL); }
+ (double)threadPriority { return [[self currentThread] threadPriority]; }
+ (BOOL)setThreadPriority:(double)p { [[self currentThread] setThreadPriority:p]; return YES; }
+ (NSArray *)callStackReturnAddresses { return [NSArray array]; }
+ (NSArray *)callStackSymbols { return [NSArray array]; }
- (id)init { if ((self = [super init])) { _stack = 512 << 10; _priority = 0.5; _quality = NSQualityOfServiceDefault; } return self; }
- (id)initWithTarget:(id)o selector:(SEL)s object:(id)a { if ((self = [self init])) { _target = [o retain]; _selector = s; _argument = [a retain]; } return self; }
- (id)initWithBlock:(void (^)(void))b { if ((self = [self init])) _block = [b copy]; return self; }
- (void)dealloc { [_errands release]; [_sources release]; [_target release]; [_argument release]; [_block release]; [_values release]; [_name release]; [super dealloc]; }
- (NSString *)description { return [NSString stringWithFormat:@"%@{number = %d, name = %@}", [super description], _main ? 1 : 0, _main && !_name ? @"main" : _name]; }
- (NSMutableDictionary *)threadDictionary { @synchronized(self) { if (!_values) _values = [[NSMutableDictionary alloc] init]; return _values; } }
- (double)threadPriority { return _priority; }
- (void)setThreadPriority:(double)p { _priority = MIN(MAX(p, 0), 1); }
- (NSQualityOfService)qualityOfService { return _quality; }
- (void)setQualityOfService:(NSQualityOfService)q { _quality = q; }
- (NSString *)name { @synchronized(self) { return [[_name retain] autorelease]; } }
- (void)setName:(NSString *)n { @synchronized(self) { n = [n copy]; [_name release]; _name = n; } if ([NSThread currentThread] == self) pthread_setname_np(n ? [n UTF8String] : ""); }
- (NSUInteger)stackSize { return _stack; }
- (void)setStackSize:(NSUInteger)n { if (_state == NEW) _stack = (MAX(n, 64 << 10) + 4095) & ~4095ul; }
- (BOOL)isMainThread { return _main; }
- (BOOL)isExecuting { return __atomic_load_n(&_state, __ATOMIC_ACQUIRE) == RUNNING; }
- (BOOL)isFinished { return __atomic_load_n(&_state, __ATOMIC_ACQUIRE) == DONE; }
- (BOOL)isCancelled { return __atomic_load_n(&_cancelled, __ATOMIC_ACQUIRE); }
- (void)cancel { __atomic_store_n(&_cancelled, YES, __ATOMIC_RELEASE); }
- (void)main { if (_block) _block(); else if (_target) ((void (*)(id, SEL, id))objc_msgSend)(_target, _selector, _argument); }
static void *enter(void *p) { NSThread *t = p; pthread_setspecific(current, t); [t _run]; return NULL; }
- (void)_run {
  // Others may already wait to send it a message.
  CFRunLoopRef l = CFRunLoopGetCurrent(); pthread_mutex_lock(&guard); _loop = l; pthread_mutex_unlock(&guard);
  __atomic_store_n(&_state, RUNNING, __ATOMIC_RELEASE);
  if (_name) pthread_setname_np([_name UTF8String]);
  @autoreleasepool { [self main]; }
}
- (void)_end {
  @autoreleasepool { [[NSNotificationCenter defaultCenter] postNotificationName:NSThreadWillExitNotification object:self]; }
  pthread_mutex_lock(&guard); _loop = NULL; NSArray *left = _errands; NSDictionary *sources = _sources; _errands = nil; _sources = nil; pthread_mutex_unlock(&guard);
  for (id r in [sources allValues]) CFRunLoopSourceInvalidate((CFRunLoopSourceRef)r);
  [sources release]; [left release]; __atomic_store_n(&_state, DONE, __ATOMIC_RELEASE);
}
- (void)start {
  int was = NEW; if (_main || !__atomic_compare_exchange_n(&_state, &was, STARTED, NO, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) _MXERaise(NSInvalidArgumentException, @"*** -[NSThread start]: attempt to start the thread again");
  if (!__atomic_exchange_n(&several, YES, __ATOMIC_ACQ_REL)) [[NSNotificationCenter defaultCenter] postNotificationName:NSWillBecomeMultiThreadedNotification object:nil];
  pthread_attr_t a; pthread_t t; pthread_attr_init(&a); pthread_attr_setstacksize(&a, _stack); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
  [self retain]; int e = pthread_create(&t, &a, enter, self); pthread_attr_destroy(&a);
  if (e) { [self release]; __atomic_store_n(&_state, NEW, __ATOMIC_RELEASE); _MXERaise(NSInternalInconsistencyException, @"*** -[NSThread start]: no thread: error %d", e); }
}
// A message for a thread arrives through a source of its run loop, one per mode: running the loop
// once has to return after it, which a block of the loop does not do. A source goes with its last message.
- (BOOL)_perform:(void (^)(void))b modes:(NSArray *)modes {
  // A started thread gets its run loop in a moment.
  for (;;) {
    pthread_mutex_lock(&guard); CFRunLoopRef l = _loop ? (CFRunLoopRef)CFRetain(_loop) : NULL;
    // Read under the lock: later the thread may be past its start, with a loop that was not seen here.
    int state = __atomic_load_n(&_state, __ATOMIC_ACQUIRE);
    if (l) {
      if (!_errands) { _errands = [[NSMutableArray alloc] init]; _sources = [[NSMutableDictionary alloc] init]; }
      MXEErrand *e = [[MXEErrand alloc] init]; e->work = [b copy]; e->modes = [modes copy]; [_errands addObject:e]; [e release];
      for (NSString *m in modes) {
        CFRunLoopSourceRef r = (CFRunLoopSourceRef)[_sources objectForKey:m];
        if (!r) {
          MXEErrands *of = [[MXEErrands alloc] init]; of->thread = [self retain]; of->mode = [m copy];
          CFRunLoopSourceContext c = {0, of, CFRetain, CFRelease, NULL, NULL, NULL, NULL, NULL, errands};
          r = CFRunLoopSourceCreate(NULL, 0, &c); [of release];
          [_sources setObject:(id)r forKey:m]; CFRunLoopAddSource(l, r, (CFStringRef)m); CFRelease(r);
        }
        CFRunLoopSourceSignal(r);
      }
    }
    pthread_mutex_unlock(&guard);
    if (l) { CFRunLoopWakeUp(l); CFRelease(l); return YES; }
    if (state != STARTED) return NO;
    usleep(100);
  }
}
// The sources of these modes that no message needs any more. The caller holds the lock and releases them without it.
- (NSArray *)_unneeded:(NSArray *)modes {
  NSMutableArray *gone = [[NSMutableArray alloc] init];
  for (NSString *m in modes) {
    BOOL needed = NO; for (MXEErrand *e in _errands) if ([e->modes containsObject:m]) { needed = YES; break; }
    id r = [_sources objectForKey:m]; if (!r) continue;
    // A message may run the loop itself, which then has to see the next ones.
    if (needed) { CFRunLoopSourceSignal((CFRunLoopSourceRef)r); continue; }
    [gone addObject:r]; [_sources removeObjectForKey:m];
  }
  return gone;
}
- (void)_errandsIn:(NSString *)mode {
  // Messages that arrive meanwhile wait for the next round.
  pthread_mutex_lock(&guard); NSUInteger most = [_errands count]; pthread_mutex_unlock(&guard);
  while (most--) {
    MXEErrand *next = nil; NSArray *gone = nil;
    pthread_mutex_lock(&guard);
    for (MXEErrand *e in _errands) if ([e->modes containsObject:mode]) { next = [e retain]; break; }
    if (next) { [_errands removeObjectIdenticalTo:next]; gone = [self _unneeded:next->modes]; }
    pthread_mutex_unlock(&guard);
    if (!next) return;
    for (id r in gone) CFRunLoopSourceInvalidate((CFRunLoopSourceRef)r);
    [gone release];
    @try { next->work(); } @finally { [next release]; }
  }
}
@end

@implementation NSObject (NSThreadPerformAdditions)
- (void)performSelector:(SEL)s onThread:(NSThread *)t withObject:(id)a waitUntilDone:(BOOL)w modes:(NSArray *)modes {
  if (!t || ![modes count]) return;
  if (w && t == [NSThread currentThread]) { ((void (*)(id, SEL, id))objc_msgSend)(self, s, a); return; }
  dispatch_semaphore_t done = w ? dispatch_semaphore_create(0) : NULL; __block id thrown = nil;
  BOOL sent = [t _perform:^{
    @try { ((void (*)(id, SEL, id))objc_msgSend)(self, s, a); } @catch (id e) { if (!done) @throw; thrown = [e retain]; } @finally { if (done) dispatch_semaphore_signal(done); }
  } modes:modes];
  if (!done) return;
  if (sent) dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
  dispatch_release(done); if (thrown) @throw [thrown autorelease];
}
#define COMMON [NSArray arrayWithObject:NSRunLoopCommonModes]
- (void)performSelector:(SEL)s onThread:(NSThread *)t withObject:(id)a waitUntilDone:(BOOL)w { [self performSelector:s onThread:t withObject:a waitUntilDone:w modes:COMMON]; }
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)a waitUntilDone:(BOOL)w modes:(NSArray *)modes { [self performSelector:s onThread:[NSThread mainThread] withObject:a waitUntilDone:w modes:modes]; }
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)a waitUntilDone:(BOOL)w { [self performSelector:s onThread:[NSThread mainThread] withObject:a waitUntilDone:w modes:COMMON]; }
- (void)performSelectorInBackground:(SEL)s withObject:(id)a { [NSThread detachNewThreadSelector:s toTarget:self withObject:a]; }
@end

@implementation NSAutoreleasePool
- (id)init { if ((self = [super init])) _pool = objc_autoreleasePoolPush(); return self; }
+ (void)addObject:(id)o { [o autorelease]; }
- (void)addObject:(id)o { [o autorelease]; }
- (id)retain { _MXERaise(NSInvalidArgumentException, @"*** -[NSAutoreleasePool retain]: a pool cannot be retained"); }
- (id)autorelease { _MXERaise(NSInvalidArgumentException, @"*** -[NSAutoreleasePool autorelease]: a pool cannot be autoreleased"); }
- (void)drain { [self release]; }
- (void)dealloc { objc_autoreleasePoolPop(_pool); [super dealloc]; }
@end
