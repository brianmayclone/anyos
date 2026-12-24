// Work that is done now and then while the program runs.
#import "../private.h"
#import <Foundation/NSBackground.h>

@implementation NSBackgroundActivityScheduler
@synthesize identifier = _name, qualityOfService = _quality, repeats = _repeats, interval = _interval, tolerance = _tolerance;
- (id)initWithIdentifier:(NSString *)n { if ((self = [super init])) { _name = [n copy]; _interval = 600; } return self; }
- (void)dealloc { [_name release]; [super dealloc]; }
- (BOOL)shouldDefer { return NO; }
// Another schedule or `invalidate` begins a new round, so older ones end.
- (void)_after:(unsigned long)round run:(void (^)(NSBackgroundActivityCompletionHandler))b {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(MAX(_interval, 1) * NSEC_PER_SEC)), dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_LOW, 0), ^{
        if (__atomic_load_n(&_round, __ATOMIC_ACQUIRE) != round) return;
        b(^(NSBackgroundActivityResult r) {
            if ((_repeats || r == NSBackgroundActivityResultDeferred) && __atomic_load_n(&_round, __ATOMIC_ACQUIRE) == round) [self _after:round run:b];
        });
    });
}
- (void)scheduleWithBlock:(void (^)(NSBackgroundActivityCompletionHandler))b { [self _after:__atomic_add_fetch(&_round, 1, __ATOMIC_ACQ_REL) run:[[b copy] autorelease]]; }
- (void)invalidate { __atomic_add_fetch(&_round, 1, __ATOMIC_ACQ_REL); }
@end
