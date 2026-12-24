// Progress of work, also of work that consists of parts.
#import "../private.h"
#include <pthread.h>

NSProgressKind const NSProgressKindFile = @"NSProgressKindFile";
NSProgressFileOperationKind const NSProgressFileOperationKindDownloading = @"NSProgressFileOperationKindDownloading",
    NSProgressFileOperationKindReceiving = @"NSProgressFileOperationKindReceiving",
    NSProgressFileOperationKindCopying = @"NSProgressFileOperationKindCopying",
    NSProgressFileOperationKindDecompressingAfterDownloading = @"NSProgressFileOperationKindDecompressingAfterDownloading",
    NSProgressFileOperationKindUploading = @"NSProgressFileOperationKindUploading";
NSProgressUserInfoKey const NSProgressEstimatedTimeRemainingKey = @"NSProgressEstimatedTimeRemainingKey",
    NSProgressThroughputKey = @"NSProgressThroughputKey", NSProgressFileOperationKindKey = @"NSProgressFileOperationKindKey",
    NSProgressFileURLKey = @"NSProgressFileURLKey", NSProgressFileTotalCountKey = @"NSProgressFileTotalCountKey",
    NSProgressFileCompletedCountKey = @"NSProgressFileCompletedCountKey";

// The progress that new ones on this thread become a part of.
static pthread_key_t current;
static NSMutableArray *stack(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{ pthread_key_create(&current, (void (*)(void *))CFRelease); });
    NSMutableArray *a = pthread_getspecific(current);
    if (!a) pthread_setspecific(current, a = [[NSMutableArray alloc] init]);
    return a;
}

@implementation NSProgress
+ (NSProgress *)currentProgress { return [stack() lastObject]; }
+ (NSProgress *)discreteProgressWithTotalUnitCount:(int64_t)n {
    NSProgress *p = [[[self alloc] initWithParent:nil userInfo:nil] autorelease];
    p->_total = n;
    return p;
}
+ (NSProgress *)progressWithTotalUnitCount:(int64_t)n {
    NSProgress *p = [[[self alloc] initWithParent:[self currentProgress] userInfo:nil] autorelease];
    p->_total = n;
    return p;
}
+ (NSProgress *)progressWithTotalUnitCount:(int64_t)n parent:(NSProgress *)parent pendingUnitCount:(int64_t)c {
    NSProgress *p = [self discreteProgressWithTotalUnitCount:n];
    [parent addChild:p withPendingUnitCount:c];
    return p;
}
- (id)init { return [self initWithParent:[NSProgress currentProgress] userInfo:nil]; }
- (id)initWithParent:(NSProgress *)p userInfo:(NSDictionary *)i {
    if (!(self = [super init])) return nil;
    _info = i ? [i mutableCopy] : [[NSMutableDictionary alloc] init];
    _children = [[NSMutableArray alloc] init];
    if (p && p->_pending) {
        [p addChild:self withPendingUnitCount:p->_pending];
        p->_pending = 0;
    }
    return self;
}
- (void)dealloc {
    for (NSProgress *c in _children) c->_parent = nil;
    [_children release]; [_info release]; [_kind release]; [_text release]; [_more release];
    [_onCancel release]; [_onPause release]; [_onResume release];
    [super dealloc];
}

- (void)becomeCurrentWithPendingUnitCount:(int64_t)n { _pending = n; [stack() addObject:self]; }
- (void)resignCurrent {
    if ([stack() lastObject] != self) _MXERaise(NSInternalInconsistencyException, @"NSProgress was not the current progress running on this thread");
    // Nobody took the units over, so they count as done.
    const int64_t rest = _pending;
    _pending = 0;
    [[self retain] autorelease];
    [stack() removeLastObject];
    if (rest) [self setCompletedUnitCount:_done + rest];
}
- (void)addChild:(NSProgress *)c withPendingUnitCount:(int64_t)n {
    if (!c || c->_parent) return;
    @synchronized(self) { [_children addObject:c]; }
    c->_parent = self;
    c->_share = n;
    [self _passFraction:^{}];
}

// Those above change as well.
- (void)_passFraction:(void (^)(void))change {
    [self willChangeValueForKey:@"fractionCompleted"];
    if (_parent) [_parent _passFraction:change]; else change();
    [self didChangeValueForKey:@"fractionCompleted"];
}
- (int64_t)totalUnitCount { return _total; }
- (void)setTotalUnitCount:(int64_t)n {
    [self _passFraction:^{ _total = n; }];
    if ([self isFinished]) [_parent _ended:self];
}
- (int64_t)completedUnitCount { return _done; }
- (void)setCompletedUnitCount:(int64_t)n {
    [self _passFraction:^{ _done = n; }];
    if ([self isFinished]) [_parent _ended:self];
}
// A finished part becomes units of the whole.
- (void)_ended:(NSProgress *)c {
    [[c retain] autorelease];
    @synchronized(self) { [_children removeObjectIdenticalTo:c]; }
    c->_parent = nil;
    [self setCompletedUnitCount:_done + c->_share];
}
- (BOOL)isIndeterminate { return _total < 0 || _done < 0 || (!_total && !_done); }
- (BOOL)isFinished { return _total > 0 ? _done >= _total : !_total && _done > 0; }
- (double)fractionCompleted {
    if ([self isIndeterminate]) return 0;
    if (_total <= 0) return 1;
    double done = (double)_done;
    @synchronized(self) { for (NSProgress *c in _children) done += [c fractionCompleted] * (double)c->_share; }
    return done / (double)_total;
}

- (BOOL)isCancellable { return !_fixed; }
- (void)setCancellable:(BOOL)y { _fixed = !y; }
- (BOOL)isPausable { return _pausable; }
- (void)setPausable:(BOOL)y { _pausable = y; }
- (BOOL)isCancelled { return _cancelled; }
- (BOOL)isPaused { return _paused; }
- (void (^)(void))cancellationHandler { return _onCancel; }
- (void)setCancellationHandler:(void (^)(void))b { [_onCancel autorelease]; _onCancel = [b copy]; }
- (void (^)(void))pausingHandler { return _onPause; }
- (void)setPausingHandler:(void (^)(void))b { [_onPause autorelease]; _onPause = [b copy]; }
- (void (^)(void))resumingHandler { return _onResume; }
- (void)setResumingHandler:(void (^)(void))b { [_onResume autorelease]; _onResume = [b copy]; }
- (NSArray *)_parts { @synchronized(self) { return [[_children copy] autorelease]; } }
static void later(void (^b)(void)) { if (b) dispatch_async(dispatch_get_global_queue(0, 0), b); }
- (void)cancel {
    [self willChangeValueForKey:@"cancelled"];
    _cancelled = YES;
    [self didChangeValueForKey:@"cancelled"];
    later(_onCancel);
    for (NSProgress *c in [self _parts]) [c cancel];
}
- (void)_pause:(BOOL)y {
    [self willChangeValueForKey:@"paused"];
    _paused = y;
    [self didChangeValueForKey:@"paused"];
    later(y ? _onPause : _onResume);
    for (NSProgress *c in [self _parts]) [c _pause:y];
}
- (void)pause { [self _pause:YES]; }
- (void)resume { [self _pause:NO]; }

- (NSProgressKind)kind { return _kind; }
- (void)setKind:(NSProgressKind)k { [_kind autorelease]; _kind = [k copy]; }
- (NSString *)localizedDescription {
    return _text ? _text : [self isIndeterminate] ? @"" : [NSString stringWithFormat:@"%.0f%% completed", [self fractionCompleted] * 100];
}
- (void)setLocalizedDescription:(NSString *)s { [_text autorelease]; _text = [s copy]; }
- (NSString *)localizedAdditionalDescription {
    return _more ? _more : [self isIndeterminate] ? @"" : [NSString stringWithFormat:@"%lld of %lld", _done, _total];
}
- (void)setLocalizedAdditionalDescription:(NSString *)s { [_more autorelease]; _more = [s copy]; }
- (NSDictionary *)userInfo { @synchronized(_info) { return [[_info copy] autorelease]; } }
- (id)_info:(NSString *)k { @synchronized(_info) { return [[[_info objectForKey:k] retain] autorelease]; } }
- (void)setUserInfoObject:(id)o forKey:(NSString *)k {
    @synchronized(_info) { if (o) [_info setObject:o forKey:k]; else [_info removeObjectForKey:k]; }
}
#define INFO(type, get, set, key) \
    - (type)get { return [self _info:key]; } \
    - (void)set:(type)v { [self setUserInfoObject:v forKey:key]; }
INFO(NSString *, fileOperationKind, setFileOperationKind, NSProgressFileOperationKindKey)
INFO(NSURL *, fileURL, setFileURL, NSProgressFileURLKey)
INFO(NSNumber *, estimatedTimeRemaining, setEstimatedTimeRemaining, NSProgressEstimatedTimeRemainingKey)
INFO(NSNumber *, throughput, setThroughput, NSProgressThroughputKey)
INFO(NSNumber *, fileTotalCount, setFileTotalCount, NSProgressFileTotalCountKey)
INFO(NSNumber *, fileCompletedCount, setFileCompletedCount, NSProgressFileCompletedCountKey)

// The file manager of anyOS does not show the progress of other programs.
- (void)publish {}
- (void)unpublish {}
@end
