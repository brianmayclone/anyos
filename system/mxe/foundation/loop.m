// NSTimer, NSRunLoop and messages that are sent later.
#import "private.h"
#include <math.h>
#include <pthread.h>

NSRunLoopMode const NSDefaultRunLoopMode = @"kCFRunLoopDefaultMode", NSRunLoopCommonModes = @"kCFRunLoopCommonModes";

// ---- NSTimer

// What a timer does. The timer holds it until it becomes invalid.
@interface MXETimerAction : NSObject { @public id target, user; SEL selector; void (^block)(NSTimer *); }
@end
@implementation MXETimerAction
- (void)dealloc { [target release]; [user release]; [block release]; [super dealloc]; }
@end
static const void *keep(const void *o) { return [(id)o retain]; }
static void drop(const void *o) { [(id)o release]; }
static void fired(CFRunLoopTimerRef t, void *info) {
  MXETimerAction *a = [(MXETimerAction *)info retain];
  @autoreleasepool {
    if (a->block) a->block((NSTimer *)t);
    else if ([a->target isKindOfClass:[NSInvocation class]] && !a->selector) [a->target invoke];
    else ((void (*)(id, SEL, id))objc_msgSend)(a->target, a->selector, (id)t);
  }
  [a release];
}
static NSTimer *timer(double at, double every, BOOL repeats, id target, SEL s, id user, void (^block)(NSTimer *)) {
  MXETimerAction *a = [[MXETimerAction alloc] init]; a->target = [target retain]; a->selector = s; a->user = [user retain]; a->block = [block copy];
  CFRunLoopTimerContext c = {0, a, keep, drop, NULL};
  CFRunLoopTimerRef t = CFRunLoopTimerCreate(DEFAULT, at, repeats ? (every > 0 ? every : 0.0001) : 0, 0, 0, fired, &c);
  [a release]; return (NSTimer *)t;
}
@interface __NSCFTimer : NSTimer
@end
@interface MXEPlaceholderTimer : NSTimer
@end
@implementation NSTimer
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSTimer class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderTimer class], 0); return p; }
#define SOON(t) (CFAbsoluteTimeGetCurrent() + ((t) > 0 ? (t) : 0.0001))
static NSTimer *scheduled(NSTimer *t) { CFRunLoopAddTimer(CFRunLoopGetCurrent(), (CFRunLoopTimerRef)t, kCFRunLoopDefaultMode); return t; }
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t invocation:(NSInvocation *)i repeats:(BOOL)r { [i retainArguments]; return [timer(SOON(t), t, r, i, NULL, nil, nil) autorelease]; }
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t invocation:(NSInvocation *)i repeats:(BOOL)r { return scheduled([self timerWithTimeInterval:t invocation:i repeats:r]); }
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r { return [timer(SOON(t), t, r, o, s, u, nil) autorelease]; }
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r { return scheduled([self timerWithTimeInterval:t target:o selector:s userInfo:u repeats:r]); }
+ (NSTimer *)timerWithTimeInterval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b { return [timer(SOON(t), t, r, nil, NULL, nil, b) autorelease]; }
+ (NSTimer *)scheduledTimerWithTimeInterval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b { return scheduled([self timerWithTimeInterval:t repeats:r block:b]); }
- (id)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r { return [super init]; }
- (id)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b { return [super init]; }
- (CFTypeID)_cfTypeID { return CFRunLoopTimerGetTypeID(); }
- (void)fire { _MXEAbstract(self, _cmd); }
- (NSDate *)fireDate { _MXEAbstract(self, _cmd); }
- (void)setFireDate:(NSDate *)d { _MXEAbstract(self, _cmd); }
- (NSTimeInterval)timeInterval { return 0; }
- (NSTimeInterval)tolerance { return 0; }
- (void)setTolerance:(NSTimeInterval)t {}
- (void)invalidate { _MXEAbstract(self, _cmd); }
- (BOOL)isValid { _MXEAbstract(self, _cmd); }
- (id)userInfo { return nil; }
- (double)_cffireTime { return [[self fireDate] timeIntervalSinceReferenceDate]; }
@end
@implementation MXEPlaceholderTimer
PLACEHOLDER_OBJECT
- (id)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t target:(id)o selector:(SEL)s userInfo:(id)u repeats:(BOOL)r { return timer([d timeIntervalSinceReferenceDate], t, r, o, s, u, nil); }
- (id)initWithFireDate:(NSDate *)d interval:(NSTimeInterval)t repeats:(BOOL)r block:(void (^)(NSTimer *))b { return timer([d timeIntervalSinceReferenceDate], t, r, nil, NULL, nil, b); }
@end
@implementation __NSCFTimer
CF_OBJECT
#define TIMER ((CFRunLoopTimerRef)self)
// Nil for a timer that C code made.
static MXETimerAction *action(CFRunLoopTimerRef t) { CFRunLoopTimerContext c = {0}; if (!CFRunLoopTimerIsValid(t)) return nil; CFRunLoopTimerGetContext(t, &c); return c.release == drop ? (MXETimerAction *)c.info : nil; }
- (void)fire { MXETimerAction *a = action(TIMER); if (!a) return; [self retain]; fired(TIMER, a); if (!CFRunLoopTimerDoesRepeat(TIMER)) [self invalidate]; [self release]; }
- (NSDate *)fireDate { return [NSDate dateWithTimeIntervalSinceReferenceDate:CFRunLoopTimerGetNextFireDate(TIMER)]; }
- (void)setFireDate:(NSDate *)d { CFRunLoopTimerSetNextFireDate(TIMER, [d timeIntervalSinceReferenceDate]); }
- (NSTimeInterval)timeInterval { return CFRunLoopTimerGetInterval(TIMER); }
- (NSTimeInterval)tolerance { return CFRunLoopTimerGetTolerance(TIMER); }
- (void)setTolerance:(NSTimeInterval)t { CFRunLoopTimerSetTolerance(TIMER, t); }
- (void)invalidate { CFRunLoopTimerInvalidate(TIMER); }
- (BOOL)isValid { return CFRunLoopTimerIsValid(TIMER); }
- (id)userInfo { MXETimerAction *a = action(TIMER); return a ? a->user : nil; }
@end

// ---- NSRunLoop

// A message that a run loop still has to send, by a timer or in order.
@interface MXELater : NSObject { @public id target, argument; SEL selector; CFRunLoopTimerRef timer; CFRunLoopObserverRef observer; }
@end
@implementation MXELater
- (void)stop { if (timer) CFRunLoopTimerInvalidate(timer); if (observer) CFRunLoopObserverInvalidate(observer); }
- (void)dealloc { if (timer) CFRelease(timer); if (observer) CFRelease(observer); [target release]; [argument release]; [super dealloc]; }
@end
@interface NSRunLoop (MXERunLoop)
- (void)_send:(MXELater *)l modes:(NSArray *)modes;
- (void)_cancel:(id)o selector:(SEL)s argument:(id)a all:(BOOL)all;
@end

static NSRunLoop *wrap(CFRunLoopRef loop) {
  // The address finds the object. It does not hold the loop, which ends with its
  // thread; a new loop at the same address takes the object over.
  static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static CFMutableDictionaryRef all;
  pthread_mutex_lock(&lock);
  if (!all) all = CFDictionaryCreateMutable(DEFAULT, 0, NULL, NULL);
  NSRunLoop *r = (NSRunLoop *)CFDictionaryGetValue(all, loop);
  if (!r) { r = class_createInstance([NSRunLoop class], 0); object_setInstanceVariable(r, "_loop", loop); CFDictionarySetValue(all, loop, r); }
  pthread_mutex_unlock(&lock); return r;
}
@implementation NSRunLoop
+ (NSRunLoop *)currentRunLoop { return wrap(CFRunLoopGetCurrent()); }
+ (NSRunLoop *)mainRunLoop { return wrap(CFRunLoopGetMain()); }
- (id)init { [self release]; return [[NSRunLoop currentRunLoop] retain]; }
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (void)dealloc { if (0) [super dealloc]; }
- (CFRunLoopRef)getCFRunLoop { return _loop; }
- (NSString *)currentMode { return [(id)CFRunLoopCopyCurrentMode(_loop) autorelease]; }
- (void)addTimer:(NSTimer *)t forMode:(NSString *)m { CFRunLoopAddTimer(_loop, (CFRunLoopTimerRef)t, (CFStringRef)m); }
- (NSDate *)limitDateForMode:(NSString *)m {
  if (CFRunLoopRunInMode((CFStringRef)m, 0, true) == kCFRunLoopRunFinished) return nil;
  double t = CFRunLoopGetNextTimerFireDate(_loop, (CFStringRef)m); return t ? [NSDate dateWithTimeIntervalSinceReferenceDate:t] : [NSDate distantFuture];
}
- (void)acceptInputForMode:(NSString *)m beforeDate:(NSDate *)d { [self runMode:m beforeDate:d]; }
- (void)_send:(MXELater *)l modes:(NSArray *)modes {
  if (!_waiting) _waiting = [[NSMutableArray alloc] init];
  [_waiting addObject:l];
  for (NSString *m in modes) { if (l->timer) CFRunLoopAddTimer(_loop, l->timer, (CFStringRef)m); else CFRunLoopAddObserver(_loop, l->observer, (CFStringRef)m); }
}
- (void)_sent:(MXELater *)l {
  [l retain]; [_waiting removeObjectIdenticalTo:l];
  @autoreleasepool { ((void (*)(id, SEL, id))objc_msgSend)(l->target, l->selector, l->argument); }
  [l release];
}
- (void)_cancel:(id)o selector:(SEL)s argument:(id)a all:(BOOL)all {
  // Letting go of an object can cancel further messages.
  NSMutableArray *gone = [[NSMutableArray alloc] init];
  for (MXELater *l in _waiting) if (l->target == o && (all || (l->selector == s && (l->argument == a || [l->argument isEqual:a])))) [gone addObject:l];
  for (MXELater *l in gone) { [l stop]; [_waiting removeObjectIdenticalTo:l]; }
  [gone release];
}
@end
@implementation NSRunLoop (NSRunLoopConveniences)
- (void)run { while ([self runMode:NSDefaultRunLoopMode beforeDate:[NSDate distantFuture]]); }
- (void)runUntilDate:(NSDate *)d { double end = [d timeIntervalSinceReferenceDate]; do { if (![self runMode:NSDefaultRunLoopMode beforeDate:d]) break; } while (CFAbsoluteTimeGetCurrent() < end); }
- (BOOL)runMode:(NSString *)m beforeDate:(NSDate *)d {
  double left = [d timeIntervalSinceReferenceDate] - CFAbsoluteTimeGetCurrent();
  return CFRunLoopRunInMode((CFStringRef)m, left > 0 ? left : 0, true) != kCFRunLoopRunFinished;
}
- (void)performInModes:(NSArray *)modes block:(void (^)(void))b { CFRunLoopPerformBlock(_loop, (CFTypeRef)modes, b); CFRunLoopWakeUp(_loop); }
- (void)performBlock:(void (^)(void))b { CFRunLoopPerformBlock(_loop, kCFRunLoopDefaultMode, b); CFRunLoopWakeUp(_loop); }
- (void)performSelector:(SEL)s target:(id)o argument:(id)a order:(NSUInteger)n modes:(NSArray *)modes {
  MXELater *l = [[MXELater alloc] init]; l->target = [o retain]; l->argument = [a retain]; l->selector = s;
  __block NSRunLoop *loop = self; __block MXELater *later = l;
  l->observer = CFRunLoopObserverCreateWithHandler(DEFAULT, kCFRunLoopBeforeTimers, false, n > NSIntegerMax ? NSIntegerMax : (CFIndex)n, ^(CFRunLoopObserverRef x, CFRunLoopActivity y) { [loop _sent:later]; });
  [self _send:l modes:modes]; [l release]; CFRunLoopWakeUp(_loop);
}
- (void)cancelPerformSelector:(SEL)s target:(id)o argument:(id)a { [self _cancel:o selector:s argument:a all:NO]; }
- (void)cancelPerformSelectorsWithTarget:(id)o { [self _cancel:o selector:NULL argument:nil all:YES]; }
@end
@implementation NSObject (NSDelayedPerforming)
- (void)performSelector:(SEL)s withObject:(id)a afterDelay:(NSTimeInterval)t inModes:(NSArray *)modes {
  MXELater *l = [[MXELater alloc] init]; l->target = [self retain]; l->argument = [a retain]; l->selector = s;
  __block NSRunLoop *loop = [NSRunLoop currentRunLoop]; __block MXELater *later = l;
  l->timer = CFRunLoopTimerCreateWithHandler(DEFAULT, CFAbsoluteTimeGetCurrent() + (t > 0 ? t : 0), 0, 0, 0, ^(CFRunLoopTimerRef x) { [loop _sent:later]; });
  [loop _send:l modes:modes]; [l release];
}
- (void)performSelector:(SEL)s withObject:(id)a afterDelay:(NSTimeInterval)t { [self performSelector:s withObject:a afterDelay:t inModes:[NSArray arrayWithObject:NSDefaultRunLoopMode]]; }
+ (void)cancelPreviousPerformRequestsWithTarget:(id)o selector:(SEL)s object:(id)a { [[NSRunLoop currentRunLoop] _cancel:o selector:s argument:a all:NO]; }
+ (void)cancelPreviousPerformRequestsWithTarget:(id)o { [[NSRunLoop currentRunLoop] _cancel:o selector:NULL argument:nil all:YES]; }
@end
