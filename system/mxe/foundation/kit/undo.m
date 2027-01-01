// Groups of actions that take back what a program did.
#import "../private.h"

#define NAMED(n) NSString *const n = @#n;
NAMED(NSUndoManagerCheckpointNotification) NAMED(NSUndoManagerWillUndoChangeNotification)
NAMED(NSUndoManagerWillRedoChangeNotification) NAMED(NSUndoManagerDidUndoChangeNotification)
NAMED(NSUndoManagerDidRedoChangeNotification) NAMED(NSUndoManagerDidOpenUndoGroupNotification)
NAMED(NSUndoManagerWillCloseUndoGroupNotification) NAMED(NSUndoManagerDidCloseUndoGroupNotification)
NSUndoManagerUserInfoKey const NSUndoManagerGroupIsDiscardableKey = @"NSUndoManagerGroupIsDiscardableKey";
enum { IDLE, UNDOING, REDOING };

PRIVATE @interface MXEUndoGroup : NSObject { @public NSMutableArray *actions; NSString *name; BOOL discardable; } @end
@implementation MXEUndoGroup
- (id)init { if ((self = [super init])) actions = [[NSMutableArray alloc] init]; return self; }
- (void)dealloc { [actions release]; [name release]; [super dealloc]; }
@end

// The target is not retained: programs remove their actions before it goes.
PRIVATE @interface MXEUndoAction : NSObject { @public id target, object; SEL selector; void (^block)(id); NSInvocation *call; } @end
@implementation MXEUndoAction
- (void)run {
    if (call) [call invokeWithTarget:target];
    else if (block) block(target);
    else ((void (*)(id, SEL, id))objc_msgSend)(target, selector, object);
}
- (void)dealloc { [object release]; [block release]; [call release]; [super dealloc]; }
@end

// Records the message that is to be sent later.
PRIVATE @interface MXEUndoProxy : NSProxy { @public NSUndoManager *manager; id target; } @end
@interface NSUndoManager (MXE)
- (void)_register:(MXEUndoAction *)a;
@end
@implementation MXEUndoProxy
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { return [target methodSignatureForSelector:s]; }
- (BOOL)respondsToSelector:(SEL)s { return [target respondsToSelector:s]; }
- (void)forwardInvocation:(NSInvocation *)i {
    MXEUndoAction *a = [[[MXEUndoAction alloc] init] autorelease];
    a->target = target;
    [i setTarget:nil];
    [i retainArguments];
    a->call = [i retain];
    [manager _register:a];
}
- (void)dealloc { [manager release]; [super dealloc]; }
@end

@implementation NSUndoManager
- (id)init {
    if ((self = [super init])) {
        _undo = [[NSMutableArray alloc] init]; _redo = [[NSMutableArray alloc] init]; _open = [[NSMutableArray alloc] init];
        _modes = [[NSArray alloc] initWithObjects:NSRunLoopCommonModes, nil];
        _byEvent = YES;
    }
    return self;
}
- (void)_forget {
    if (_observer) { CFRunLoopObserverInvalidate(_observer); CFRelease(_observer); _observer = NULL; }
}
- (void)dealloc { [self _forget]; [_undo release]; [_redo release]; [_open release]; [_modes release]; [super dealloc]; }
- (void)_post:(NSString *)n { [[NSNotificationCenter defaultCenter] postNotificationName:n object:self]; }

// A group of its own for everything that happens during one event.
- (void)_beginForEvent {
    if (!_byEvent || _state != IDLE || [_open count]) return;
    [self _openGroup];
    _automatic = YES;
    if (_observer) return;
    __block NSUndoManager *me = self;
    _observer = CFRunLoopObserverCreateWithHandler(NULL, kCFRunLoopBeforeWaiting | kCFRunLoopExit, false, NSUndoCloseGroupingRunLoopOrdering,
        ^(CFRunLoopObserverRef o, CFRunLoopActivity a) { [me _endOfEvent]; });
    for (NSString *m in _modes) CFRunLoopAddObserver(CFRunLoopGetCurrent(), _observer, (CFStringRef)m);
}
- (void)_endOfEvent {
    [[self retain] autorelease];
    [self _forget];
    if (_automatic && [_open count] == 1) [self endUndoGrouping];
}

- (void)beginUndoGrouping {
    [self _beginForEvent];
    [self _openGroup];
}
- (void)_openGroup {
    [self _post:NSUndoManagerCheckpointNotification];
    MXEUndoGroup *g = [[MXEUndoGroup alloc] init];
    [_open addObject:g];
    [g release];
    [self _post:NSUndoManagerDidOpenUndoGroupNotification];
}
- (void)endUndoGrouping {
    if (![_open count]) _MXERaise(NSInternalInconsistencyException, @"endUndoGrouping called with no matching begin");
    [self _post:NSUndoManagerCheckpointNotification];
    [self _post:NSUndoManagerWillCloseUndoGroupNotification];
    MXEUndoGroup *g = [[[_open lastObject] retain] autorelease], *outer;
    [_open removeLastObject];
    outer = [_open lastObject];
    if (outer) {
        [outer->actions addObjectsFromArray:g->actions];
        if (g->name && !outer->name) outer->name = [g->name copy];
    } else {
        _automatic = NO;
        _changed = [g->actions count] != 0;
        if (_changed) {
            NSMutableArray *to = _state == UNDOING ? _redo : _undo;
            [to addObject:g];
            if (_limit && [to count] > _limit) [to removeObjectsInRange:NSMakeRange(0, [to count] - _limit)];
        }
    }
    [self _post:NSUndoManagerDidCloseUndoGroupNotification];
}
// For text views, which let one action grow while typing goes on, and for documents.
- (BOOL)_endsWith:(id)object {
    MXEUndoGroup *g = [_open count] ? [_open lastObject] : [_undo lastObject];
    if (!g || _disabled) return NO;
    MXEUndoAction *a = [g->actions lastObject];
    return a && a->object == object;
}
- (BOOL)_closedChange { return _changed; }
- (NSInteger)groupingLevel { return (NSInteger)[_open count]; }
- (void)disableUndoRegistration { _disabled++; }
- (void)enableUndoRegistration {
    if (!_disabled) _MXERaise(NSInternalInconsistencyException, @"enableUndoRegistration may only be called with matching call to disableUndoRegistration");
    _disabled--;
}
- (BOOL)isUndoRegistrationEnabled { return !_disabled; }
- (BOOL)groupsByEvent { return _byEvent; }
- (void)setGroupsByEvent:(BOOL)b { _byEvent = b; }
- (NSUInteger)levelsOfUndo { return _limit; }
- (void)setLevelsOfUndo:(NSUInteger)n {
    _limit = n;
    if (n && [_undo count] > n) [_undo removeObjectsInRange:NSMakeRange(0, [_undo count] - n)];
    if (n && [_redo count] > n) [_redo removeObjectsInRange:NSMakeRange(0, [_redo count] - n)];
}
- (NSArray *)runLoopModes { return _modes; }
- (void)setRunLoopModes:(NSArray *)m { m = [m copy]; [_modes release]; _modes = (id)m; }

- (void)_register:(MXEUndoAction *)a {
    if (_disabled) return;
    [self _beginForEvent];
    MXEUndoGroup *g = [_open lastObject];
    if (!g) _MXERaise(NSInternalInconsistencyException, @"must begin a group before registering undo");
    // A new change makes what was taken back unreachable.
    if (_state == IDLE) [_redo removeAllObjects];
    [g->actions addObject:a];
}
- (void)registerUndoWithTarget:(id)t selector:(SEL)s object:(id)o {
    MXEUndoAction *a = [[[MXEUndoAction alloc] init] autorelease];
    a->target = t; a->selector = s; a->object = [o retain];
    [self _register:a];
}
- (void)registerUndoWithTarget:(id)t handler:(void (^)(id))b {
    MXEUndoAction *a = [[[MXEUndoAction alloc] init] autorelease];
    a->target = t; a->block = [b copy];
    [self _register:a];
}
- (id)prepareWithInvocationTarget:(id)t {
    MXEUndoProxy *p = [[MXEUndoProxy alloc] autorelease];
    p->manager = [self retain]; p->target = t;
    return p;
}

// What the actions register in turn goes to the other list.
- (void)_run:(NSMutableArray *)from as:(int)state {
    MXEUndoGroup *g = [[[from lastObject] retain] autorelease];
    if (!g) return;
    [self _post:state == UNDOING ? NSUndoManagerWillUndoChangeNotification : NSUndoManagerWillRedoChangeNotification];
    [from removeLastObject];
    NSMutableArray *open = _open;
    _open = [[NSMutableArray alloc] init];
    _state = state;
    @try {
        [self beginUndoGrouping];
        [self setActionName:g->name];
        for (MXEUndoAction *a in [g->actions reverseObjectEnumerator]) [a run];
        while ([_open count]) [self endUndoGrouping];
    } @finally {
        _state = IDLE;
        [_open release];
        _open = open;
    }
    [self _post:state == UNDOING ? NSUndoManagerDidUndoChangeNotification : NSUndoManagerDidRedoChangeNotification];
}
- (void)undoNestedGroup {
    if (_state != IDLE) _MXERaise(NSInternalInconsistencyException, @"undoNestedGroup called while undoing or redoing");
    [self _post:NSUndoManagerCheckpointNotification];
    [self _run:_undo as:UNDOING];
}
- (void)undo {
    if ([_open count] == 1) [self endUndoGrouping];
    if ([_open count]) _MXERaise(NSInternalInconsistencyException, @"undo was called with too many nested undo groups");
    [self undoNestedGroup];
}
- (void)redo {
    if (_state != IDLE) _MXERaise(NSInternalInconsistencyException, @"redo called while undoing or redoing");
    [self _post:NSUndoManagerCheckpointNotification];
    [self _run:_redo as:REDOING];
}
- (BOOL)canUndo {
    if ([_undo count]) return YES;
    for (MXEUndoGroup *g in _open) if ([g->actions count]) return YES;
    return NO;
}
- (BOOL)canRedo { [self _post:NSUndoManagerCheckpointNotification]; return [_redo count] != 0; }
- (BOOL)isUndoing { return _state == UNDOING; }
- (BOOL)isRedoing { return _state == REDOING; }
- (void)removeAllActions {
    [_undo removeAllObjects]; [_redo removeAllObjects];
    [self _forget];
    if (_state == IDLE) { [_open removeAllObjects]; _automatic = NO; }
    _disabled = 0;
}
- (void)removeAllActionsWithTarget:(id)t {
    for (NSMutableArray *list in @[_undo, _redo, _open]) for (NSUInteger i = [list count]; i--;) {
        MXEUndoGroup *g = [list objectAtIndex:i];
        for (NSUInteger k = [g->actions count]; k--;) if (((MXEUndoAction *)[g->actions objectAtIndex:k])->target == t) [g->actions removeObjectAtIndex:k];
        if (list != _open && ![g->actions count]) [list removeObjectAtIndex:i];
    }
}
- (void)setActionIsDiscardable:(BOOL)d { MXEUndoGroup *g = [_open lastObject]; if (g) g->discardable = d; }
- (BOOL)undoActionIsDiscardable { MXEUndoGroup *g = [_undo lastObject]; return g && g->discardable; }
- (BOOL)redoActionIsDiscardable { MXEUndoGroup *g = [_redo lastObject]; return g && g->discardable; }

- (NSString *)_nameIn:(NSArray *)list { MXEUndoGroup *g = [list lastObject]; return g && g->name ? g->name : @""; }
- (NSString *)undoActionName { return [self _nameIn:[_open count] ? _open : _undo]; }
- (NSString *)redoActionName { return [self _nameIn:_redo]; }
- (void)setActionName:(NSString *)n {
    MXEUndoGroup *g = [_open count] ? [_open objectAtIndex:0] : [_undo lastObject];
    if (g) { n = [n copy]; [g->name release]; g->name = n; }
}
- (NSString *)undoMenuTitleForUndoActionName:(NSString *)n { return [n length] ? [@"Undo " stringByAppendingString:n] : @"Undo"; }
- (NSString *)redoMenuTitleForUndoActionName:(NSString *)n { return [n length] ? [@"Redo " stringByAppendingString:n] : @"Redo"; }
- (NSString *)undoMenuItemTitle { return [self undoMenuTitleForUndoActionName:[self undoActionName]]; }
- (NSString *)redoMenuItemTitle { return [self redoMenuTitleForUndoActionName:[self redoActionName]]; }
@end
