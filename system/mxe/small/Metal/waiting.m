// Events: queues and the program wait for each other with a number that only grows.
// Command buffers publish and observe these values between encoder submissions.
#import "mtl.h"
@implementation MTLSharedEventListener
- (id)initWithDispatchQueue:(dispatch_queue_t)q { if ((self = [super init])) { _queue = q; if (q) dispatch_retain(q); else _queue = dispatch_queue_create("anyos.mxe.metal.event", NULL); } return self; } - (id)init { return [self initWithDispatchQueue:NULL]; }
- (void)dealloc { dispatch_release(_queue); [super dealloc]; } - (dispatch_queue_t)dispatchQueue { return _queue; }
+ (id)sharedListener { static id one; static dispatch_once_t o; dispatch_once(&o, ^{ one = [self new]; }); return one; }
@end

@implementation MXEEvent
- (id)initWithDevice:(id)d { if ((self = [super init])) { _device = [d retain]; _turn = [NSCondition new]; _told = [NSMutableArray new]; } return self; } - (void)dealloc { [_turn release]; [_told release]; [super dealloc]; }
- (uint64_t)signaledValue { [_turn lock]; uint64_t v = _value; [_turn unlock]; return v; }
- (void)setSignaledValue:(uint64_t)v {
  NSMutableArray *now = [NSMutableArray array]; [_turn lock]; if (v > _value) _value = v; for (NSUInteger i = 0; i < [_told count];) { NSArray *t = [_told objectAtIndex:i]; if ([[t objectAtIndex:0] unsignedLongLongValue] > _value) { i++; continue; } [now addObject:t]; [_told removeObjectAtIndex:i]; }
  [_turn broadcast]; uint64_t is = _value; [_turn unlock]; for (NSArray *t in now) [self _tell:[t objectAtIndex:1] block:[t objectAtIndex:2] value:is];
}
- (void)_tell:(MTLSharedEventListener *)l block:(void (^)(id, uint64_t))b value:(uint64_t)v { [self retain]; [l retain]; dispatch_async(l->_queue, ^{ @autoreleasepool { b(self, v); } [l release]; [self release]; }); }
- (void)notifyListener:(MTLSharedEventListener *)l atValue:(uint64_t)v block:(void (^)(id, uint64_t))b {
  b = [[b copy] autorelease]; [_turn lock]; uint64_t is = _value; if (is < v) [_told addObject:@[@(v), l, b]]; [_turn unlock]; if (is >= v) [self _tell:l block:b value:is];
}
- (BOOL)_waitFor:(uint64_t)v until:(NSDate *)end { BOOL y = YES; [_turn lock]; while (_value < v && y) { if (end) y = [_turn waitUntilDate:end]; else [_turn wait]; } y = _value >= v; [_turn unlock]; return y; }
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)ms { return [self _waitFor:v until:ms > 1000000000 ? nil : [NSDate dateWithTimeIntervalSinceNow:ms / 1000.]]; } - (id)newSharedEventHandle { return [self retain]; }
@end
