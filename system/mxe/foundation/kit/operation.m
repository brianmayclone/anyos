// NSOperation and NSOperationQueue.
#import "../private.h"
#import <Foundation/NSQueries.h>
#include <pthread.h>

@implementation NSOperation
// `finished` and `isFinished` name the same value; changes use the second.
+ (NSSet *)keyPathsForValuesAffectingValueForKey:(NSString *)k { NSSet *pairs = [NSSet setWithObjects:@"finished", @"executing", @"ready", @"cancelled", nil]; return [pairs containsObject:k] ? [NSSet setWithObject:[@"is" stringByAppendingString:[k capitalizedString]]] : [super keyPathsForValuesAffectingValueForKey:k]; }
- (id)init { if ((self = [super init])) { _needs = [[NSMutableArray alloc] init]; _state = [[NSCondition alloc] init]; _quality = NSQualityOfServiceDefault; } return self; }
- (void)dealloc { for (NSOperation *o in _needs) [o removeObserver:self forKeyPath:@"isFinished"]; [_needs release]; [_state release]; [_completion release]; [_name release]; [super dealloc]; }
- (BOOL)isCancelled { return __atomic_load_n(&_cancelled, __ATOMIC_ACQUIRE); }
- (BOOL)isExecuting { return __atomic_load_n(&_running, __ATOMIC_ACQUIRE); }
- (BOOL)isFinished { return __atomic_load_n(&_done, __ATOMIC_ACQUIRE); }
- (BOOL)isConcurrent { return NO; }
- (BOOL)isAsynchronous { return [self isConcurrent]; }
- (BOOL)isReady { if ([self isCancelled]) return YES; @synchronized(_needs) { for (NSOperation *o in _needs) if (![o isFinished]) return NO; } return YES; }
- (void)main {}
// Subclasses tell in the same way that they have ended.
- (void)didChangeValueForKey:(NSString *)k {
  [super didChangeValueForKey:k]; if (![k isEqualToString:@"isFinished"] || ![self isFinished]) return;
  [_state lock]; BOOL first = !_told; _told = YES; void (^c)(void) = first ? [_completion retain] : nil; [_state broadcast]; [_state unlock];
  if (c) { dispatch_async(dispatch_get_global_queue(0, 0), c); [c release]; }
}
- (void)_running:(BOOL)r done:(BOOL)d {
  BOOL a = _running != r, b = _done != d; if (a) [self willChangeValueForKey:@"isExecuting"]; if (b) [self willChangeValueForKey:@"isFinished"];
  __atomic_store_n(&_running, r, __ATOMIC_RELEASE); __atomic_store_n(&_done, d, __ATOMIC_RELEASE);
  if (b) [self didChangeValueForKey:@"isFinished"]; if (a) [self didChangeValueForKey:@"isExecuting"];
}
- (void)start {
  if ([self isFinished]) return;
  if ([self isExecuting]) _MXERaise(NSInvalidArgumentException, @"*** -[%@ start]: receiver is already executing", [self class]);
  if (![self isReady]) _MXERaise(NSInvalidArgumentException, @"*** -[%@ start]: receiver is not yet ready to execute", [self class]);
  [self retain];
  if (![self isCancelled]) { [self _running:YES done:NO]; @try { @autoreleasepool { [self main]; } } @finally { [self _running:NO done:YES]; } } else [self _running:NO done:YES];
  [self release];
}
- (void)cancel {
  if ([self isCancelled] || [self isFinished]) return;
  [self willChangeValueForKey:@"isCancelled"]; [self willChangeValueForKey:@"isReady"]; __atomic_store_n(&_cancelled, YES, __ATOMIC_RELEASE); [self didChangeValueForKey:@"isReady"]; [self didChangeValueForKey:@"isCancelled"];
}
- (void)observeValueForKeyPath:(NSString *)p ofObject:(id)o change:(NSDictionary *)c context:(void *)x { if (x != &_needs) { [super observeValueForKeyPath:p ofObject:o change:c context:x]; return; } if ([self isReady]) { [self willChangeValueForKey:@"isReady"]; [self didChangeValueForKey:@"isReady"]; } }
- (void)addDependency:(NSOperation *)o { CHECK_NIL(o); @synchronized(_needs) { if ([_needs indexOfObjectIdenticalTo:o] != NSNotFound) return; [self willChangeValueForKey:@"isReady"]; [_needs addObject:o]; [self didChangeValueForKey:@"isReady"]; } [o addObserver:self forKeyPath:@"isFinished" options:0 context:&_needs]; }
- (void)removeDependency:(NSOperation *)o { @synchronized(_needs) { if ([_needs indexOfObjectIdenticalTo:o] == NSNotFound) return; [o removeObserver:self forKeyPath:@"isFinished" context:&_needs]; [self willChangeValueForKey:@"isReady"]; [_needs removeObjectIdenticalTo:o]; } [self didChangeValueForKey:@"isReady"]; }
- (NSArray *)dependencies { @synchronized(_needs) { return [[_needs copy] autorelease]; } }
- (NSOperationQueuePriority)queuePriority { return _priority; }
- (void)setQueuePriority:(NSOperationQueuePriority)p { _priority = p; }
- (void (^)(void))completionBlock { return _completion; }
- (void)setCompletionBlock:(void (^)(void))b { b = [b copy]; [_state lock]; id old = _completion; _completion = b; [_state unlock]; [old release]; }
- (void)waitUntilFinished { [_state lock]; while (![self isFinished]) [_state waitUntilDate:[NSDate dateWithTimeIntervalSinceNow:1]]; [_state unlock]; }
- (NSQualityOfService)qualityOfService { return _quality; }
- (void)setQualityOfService:(NSQualityOfService)q { _quality = q; }
- (NSString *)name { return _name; }
- (void)setName:(NSString *)n { n = [n copy]; [_name release]; _name = n; }
@end

@implementation NSBlockOperation
+ (id)blockOperationWithBlock:(void (^)(void))b { NSBlockOperation *o = [[[self alloc] init] autorelease]; [o addExecutionBlock:b]; return o; }
- (id)init { if ((self = [super init])) _blocks = [[NSMutableArray alloc] init]; return self; }
- (void)dealloc { [_blocks release]; [super dealloc]; }
- (void)addExecutionBlock:(void (^)(void))b { CHECK_NIL(b); if ([self isExecuting] || [self isFinished]) _MXERaise(NSInvalidArgumentException, @"*** -[NSBlockOperation addExecutionBlock:]: blocks cannot be added after the operation has started"); b = [b copy]; [_blocks addObject:b]; [b release]; }
- (NSArray *)executionBlocks { return [[_blocks copy] autorelease]; }
- (void)main { NSArray *a = _blocks; if ([a count] == 1) ((void (^)(void))[a objectAtIndex:0])(); else if ([a count]) dispatch_apply([a count], dispatch_get_global_queue(0, 0), ^(size_t i) { ((void (^)(void))[a objectAtIndex:i])(); }); }
@end
@implementation NSInvocationOperation
- (id)initWithTarget:(id)t selector:(SEL)s object:(id)a { NSMethodSignature *m = [t methodSignatureForSelector:s]; if (!m) { [self release]; return nil; } NSInvocation *i = [NSInvocation invocationWithMethodSignature:m]; [i setTarget:t]; [i setSelector:s]; if ([m numberOfArguments] > 2) [i setArgument:&a atIndex:2]; return [self initWithInvocation:i]; }
- (id)initWithInvocation:(NSInvocation *)i { if ((self = [super init])) { _invocation = [i retain]; [i retainArguments]; } return self; }
- (void)dealloc { [_invocation release]; [super dealloc]; }
- (void)main { [_invocation invoke]; }
- (NSInvocation *)invocation { return _invocation; }
- (id)result { if (![self isFinished] || *[[_invocation methodSignature] methodReturnType] != '@') return nil; id r = nil; [_invocation getReturnValue:&r]; return r; }
@end

static __thread NSOperationQueue *here;
@implementation NSOperationQueue
+ (NSOperationQueue *)mainQueue { static NSOperationQueue *q; static dispatch_once_t once; dispatch_once(&once, ^{ q = [[NSOperationQueue alloc] init]; q->_main = YES; q->_limit = 1; q->_name = @"NSOperationQueue Main Queue"; }); return q; }
+ (NSOperationQueue *)currentQueue { return here ? here : [NSThread isMainThread] ? [self mainQueue] : nil; }
- (id)init { if ((self = [super init])) { _all = [[NSMutableArray alloc] init]; _waiting = [[NSMutableArray alloc] init]; _state = [[NSCondition alloc] init]; _limit = -1; _quality = NSQualityOfServiceDefault; } return self; }
- (void)dealloc { [_all release]; [_waiting release]; [_state release]; [_name release]; if (_on) dispatch_release(_on); [super dealloc]; }
- (NSString *)description { return [NSString stringWithFormat:@"%@{name = '%@'}", [super description], [self name]]; }
// Starts what may run now. More threads than this would only wait for each other.
- (void)_go {
  for (;;) {
    [_state lock]; NSUInteger limit = _limit < 0 ? 64 : (NSUInteger)_limit; NSOperation *best = nil;
    if (!_suspended && _running < limit) for (NSOperation *o in _waiting) if ((!best || [o queuePriority] > [best queuePriority]) && [o isReady]) best = o;
    if (best) { [[best retain] autorelease]; [_waiting removeObjectIdenticalTo:best]; _running++; }
    [_state unlock]; if (!best) return;
    dispatch_async(_main ? dispatch_get_main_queue() : _on ? _on : dispatch_get_global_queue(0, 0), ^{ NSOperationQueue *old = here; here = self; @autoreleasepool { @try { [best start]; } @finally { here = old; } } });
  }
}
- (void)observeValueForKeyPath:(NSString *)p ofObject:(id)o change:(NSDictionary *)c context:(void *)x {
  if ([p isEqualToString:@"isFinished"]) {
    if (![o isFinished]) return;
    [self retain]; [o retain]; [_state lock]; NSUInteger i = [_all indexOfObjectIdenticalTo:o]; BOOL mine = i != NSNotFound;
    if (mine) { [_all removeObjectAtIndex:i]; NSUInteger w = [_waiting indexOfObjectIdenticalTo:o]; if (w != NSNotFound) [_waiting removeObjectAtIndex:w]; else _running--; }
    if (![_all count]) [_state broadcast];
    [_state unlock];
    if (mine) { [o removeObserver:self forKeyPath:@"isFinished" context:&_all]; [o removeObserver:self forKeyPath:@"isReady" context:&_all]; [self _go]; [self release]; }
    [o release]; [self release]; return;
  }
  [self _go];
}
- (void)addOperation:(NSOperation *)o {
  CHECK_NIL(o); if ([o isFinished] || [o isExecuting]) _MXERaise(NSInvalidArgumentException, @"*** -[NSOperationQueue addOperation:]: operation is finished or executing and cannot be enqueued");
  // The queue stays until its last operation has ended.
  [self retain]; [_state lock]; [_all addObject:o]; [_state unlock];
  [o addObserver:self forKeyPath:@"isFinished" options:0 context:&_all]; [o addObserver:self forKeyPath:@"isReady" options:0 context:&_all];
  [_state lock]; [_waiting addObject:o]; [_state unlock]; [self _go];
}
- (void)addOperations:(NSArray *)a waitUntilFinished:(BOOL)w { for (NSOperation *o in a) [self addOperation:o]; if (w) for (NSOperation *o in a) [o waitUntilFinished]; }
- (void)addOperationWithBlock:(void (^)(void))b { [self addOperation:[NSBlockOperation blockOperationWithBlock:b]]; }
- (void)addBarrierBlock:(void (^)(void))b { NSOperation *o = [NSBlockOperation blockOperationWithBlock:b]; for (NSOperation *x in [self operations]) [o addDependency:x]; [self addOperation:o]; }
- (NSInteger)maxConcurrentOperationCount { return _limit; }
- (void)setMaxConcurrentOperationCount:(NSInteger)n { if (_main) return; [_state lock]; _limit = n; [_state unlock]; [self _go]; }
- (BOOL)isSuspended { return _suspended; }
- (void)setSuspended:(BOOL)s { if (_main) return; [_state lock]; _suspended = s; [_state unlock]; if (!s) [self _go]; }
- (NSString *)name { return _name ? _name : [NSString stringWithFormat:@"NSOperationQueue %p", self]; }
- (void)setName:(NSString *)n { n = [n copy]; [_name release]; _name = n; }
- (NSQualityOfService)qualityOfService { return _quality; }
- (void)setQualityOfService:(NSQualityOfService)q { _quality = q; }
- (dispatch_queue_t)underlyingQueue { return _main ? dispatch_get_main_queue() : _on; }
- (void)setUnderlyingQueue:(dispatch_queue_t)q { if (q) dispatch_retain(q); if (_on) dispatch_release(_on); _on = q; }
- (void)cancelAllOperations { for (NSOperation *o in [self operations]) [o cancel]; }
- (void)waitUntilAllOperationsAreFinished { [_state lock]; while ([_all count]) [_state wait]; [_state unlock]; }
- (NSArray *)operations { [_state lock]; NSArray *a = [[_all copy] autorelease]; [_state unlock]; return a; }
- (NSUInteger)operationCount { [_state lock]; NSUInteger n = [_all count]; [_state unlock]; return n; }
@end
