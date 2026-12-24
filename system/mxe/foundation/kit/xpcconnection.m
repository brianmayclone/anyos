// NSXPCConnection: calls to an object in another process, and calls from there.
#import "xpc.h"
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#include <Block_private.h>
#include <errno.h>
#include <sys/socket.h>
#include <stdatomic.h>
#include <unistd.h>

static NSError *problem(NSInteger code) {
  NSString *why = code == NSXPCConnectionInterrupted ? @"The connection to the service was interrupted." : code == NSXPCConnectionReplyInvalid ? @"The service gave no answer." : @"The connection to the service was invalidated.";
  return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:[NSDictionary dictionaryWithObject:why forKey:NSLocalizedDescriptionKey]];
}

// ---- an object on the other side

@implementation MXERemote
- (void)dealloc {
  if (_owned) [_connection _forget:_number];
  [_connection release];
  [_kind release];
  [_failed release];
  [super dealloc];
}
- (BOOL)conformsToProtocol:(Protocol *)p { return protocol_conformsToProtocol([_kind protocol], p) || [super conformsToProtocol:p]; }
- (BOOL)respondsToSelector:(SEL)s { return [_kind _typesOf:s] || [super respondsToSelector:s]; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s {
  const char *t = [_kind _typesOf:s];
  return t ? [NSMethodSignature signatureWithObjCTypes:t] : [super methodSignatureForSelector:s];
}
- (void)forwardInvocation:(NSInvocation *)i { [_connection _send:i to:self]; }
- (id)_with:(void (^)(NSError *))failed waits:(BOOL)y {
  MXERemote *r = [[[MXERemote alloc] init] autorelease];
  r->_connection = [_connection retain];
  r->_kind = [_kind retain];
  r->_number = _number;
  r->_failed = [failed copy];
  r->_waits = y;
  return r;
}
- (id)remoteObjectProxy { return self; }
- (id)remoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { return [self _with:b waits:NO]; }
- (id)synchronousRemoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { return [self _with:b waits:YES]; }
@end

// ---- calls that wait for an answer

@interface MXEPending : NSObject {
@public
  id _block;
  void (^_failed)(NSError *);
  NSXPCInterface *_kind;
  SEL _selector;
  dispatch_semaphore_t _bell; // of a call that waits
  NSDictionary *_answer;
  NSInteger _problem;
}
@end
@implementation MXEPending
- (void)dealloc {
  [_block release];
  [_failed release];
  [_kind release];
  [_answer release];
  if (_bell) dispatch_release(_bell);
  [super dealloc];
}
- (void)_finishOn:(NSXPCConnection *)c {
  if (_problem) {
    if (_failed) _failed(problem(_problem));
    return;
  }
  const char *types = _Block_signature(_block);
  if (!types) return;
  NSInvocation *i = [NSInvocation invocationWithMethodSignature:[NSMethodSignature signatureWithObjCTypes:types]];
  _MXEUnpack(_answer, i, 1, _kind, _selector, YES, c);
  _MXECallBlock(_block, i);
}
@end

@interface MXEExport : NSObject { @public id _object; NSXPCInterface *_kind; }
@end
@implementation MXEExport
- (void)dealloc {
  [_object release];
  [_kind release];
  [super dealloc];
}
@end

// The block that a method of this side calls with its answer. If it goes away
// without a call, the other side hears so and does not wait for ever.
@interface MXEAnswer : NSObject {
@public
  NSXPCConnection *_connection;
  NSNumber *_number;
  NSXPCInterface *_kind;
  SEL _selector;
  _Atomic(BOOL) _given;
}
@end
@implementation MXEAnswer
- (void)_give:(NSInvocation *)i {
  if (!atomic_exchange(&_given, YES)) [_connection _reply:_number as:_kind selector:_selector with:i];
}
- (void)dealloc {
  if (!_given) [_connection _dropped:_number];
  [_connection release];
  [_number release];
  [_kind release];
  [super dealloc];
}
@end

// ---- the connection

@implementation NSXPCConnection {
  NSString *_name;
  NSXPCListenerEndpoint *_endpoint;
  NSXPCInterface *_here, *_there;
  id _object;
  void (^_invalid)(void), (^_cut)(void);
  NSRecursiveLock *_lock;         // of all below
  NSLock *_writing;
  dispatch_queue_t _queue;
  NSMutableDictionary *_pending, *_exports;
  NSUInteger _next, _exported;
  int _socket, _process;
  BOOL _begun, _over, _reading;
}
- (id)init {
  if ((self = [super init])) {
    _socket = -1;
    _lock = [[NSRecursiveLock alloc] init];
    _writing = [[NSLock alloc] init];
    _pending = [[NSMutableDictionary alloc] init];
    _exports = [[NSMutableDictionary alloc] init];
    _queue = dispatch_queue_create("NSXPCConnection", NULL);
  }
  return self;
}
- (id)initWithServiceName:(NSString *)n {
  if ((self = [self init])) _name = [n copy];
  return self;
}
// Services of the system: none of them is here.
- (id)initWithMachServiceName:(NSString *)n options:(NSXPCConnectionOptions)o { return [self initWithServiceName:n]; }
- (id)initWithListenerEndpoint:(NSXPCListenerEndpoint *)e {
  if (!(self = [self init])) return nil;
  _endpoint = [e retain];
  int ends[2];
  _MXEPair(ends);
  if (ends[0] >= 0 && _MXESendDescriptor([e _control], ends[1], getpid())) _socket = ends[0];
  else close(ends[0]);
  close(ends[1]);
  return self;
}
- (id)_initWithSocket:(int)s process:(int)p {
  if ((self = [self init])) {
    _socket = s;
    _process = p;
  }
  return self;
}
- (void)dealloc {
  if (_socket >= 0) close(_socket);
  [_name release];
  [_endpoint release];
  [_here release];
  [_there release];
  [_object release];
  [_invalid release];
  [_cut release];
  [_lock release];
  [_writing release];
  [_pending release];
  [_exports release];
  dispatch_release(_queue);
  [super dealloc];
}
- (NSString *)serviceName { return _name; }
- (NSXPCListenerEndpoint *)endpoint { return _endpoint; }
#define KEPT(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { [field autorelease]; field = [v retain]; }
KEPT(NSXPCInterface *, exportedInterface, setExportedInterface, _here)
KEPT(NSXPCInterface *, remoteObjectInterface, setRemoteObjectInterface, _there)
KEPT(id, exportedObject, setExportedObject, _object)
- (void (^)(void))invalidationHandler { return _invalid; }
- (void)setInvalidationHandler:(void (^)(void))b {
  [_invalid autorelease];
  _invalid = [b copy];
}
- (void (^)(void))interruptionHandler { return _cut; }
- (void)setInterruptionHandler:(void (^)(void))b {
  [_cut autorelease];
  _cut = [b copy];
}
- (int)processIdentifier { return _process; }
- (unsigned)effectiveUserIdentifier { return geteuid(); }
- (unsigned)effectiveGroupIdentifier { return getegid(); }
- (int)auditSessionIdentifier { return 0; }
- (void)setCodeSigningRequirement:(NSString *)s { }
+ (NSXPCConnection *)currentConnection { return [[[NSThread currentThread] threadDictionary] objectForKey:@"NSXPCConnection"]; }

// ---- begin and end

- (void)activate { [self resume]; }
- (void)suspend { }
- (void)resume {
  [_lock lock];
  if (!_begun && !_over) {
    _begun = YES;
    [self retain]; // until the end, as nobody else has to keep it
    if (_socket >= 0) [self _listen];
    else if (!_name || !_MXEServiceExists(_name)) [self _end];
  }
  [_lock unlock];
}
// The service starts with the first message, and again if it was gone.
- (BOOL)_connect {
  if (_over) return NO;
  if (_socket >= 0) return YES;
  if (!_name || (_socket = _MXEServiceConnect(_name, &_process)) < 0) {
    [self _end];
    return NO;
  }
  if (_begun) [self _listen];
  return YES;
}
- (void)_listen {
  if (_reading) return;
  _reading = YES;
  int s = _socket;
  [NSThread detachNewThreadWithBlock:^{
    char greeting[XPC_GREETING];
    ssize_t n = 1;
    if (_name) while ((n = recv(s, greeting, sizeof greeting, MSG_WAITALL)) < 0 && errno == EINTR);
    while (n > 0) {
      @autoreleasepool {
        MXEXPCParcel *p = [[[MXEXPCParcel alloc] init] autorelease];
        NSDictionary *m = nil;
        @try { m = _MXEReceive(s, p); } @catch (NSException *e) { NSLog(@"NSXPCConnection: a message cannot be read: %@", e); }
        if (!m) break;
        [self _take:m];
      }
    }
    [self _lost:s];
  }];
}
- (void)_lost:(int)s {
  if (_name) _MXEServiceDoubt(_process);
  // Nobody may still write there: the number can soon belong to another file.
  shutdown(s, SHUT_RDWR);
  [_writing lock];
  [_lock lock];
  _reading = NO;
  if (_socket == s) _socket = -1;
  close(s);
  BOOL again = _name && !_over;
  if (again) [self _failAll:NSXPCConnectionInterrupted];
  else [self _end];
  [_lock unlock];
  [_writing unlock];
  if (again) dispatch_async(_queue, ^{
    void (^b)(void) = [[_cut retain] autorelease];
    if (b) b();
  });
}
- (void)_failAll:(NSInteger)code {
  NSArray *all = [_pending allValues];
  [_pending removeAllObjects];
  for (MXEPending *p in all) {
    p->_problem = code;
    [self _finish:p];
  }
}
- (void)_finish:(MXEPending *)p {
  if (p->_bell) dispatch_semaphore_signal(p->_bell);
  else dispatch_async(_queue, ^{ [self _as:^{ [p _finishOn:self]; }]; });
}
- (void)invalidate { [self _end]; }
- (void)_end {
  [_lock lock];
  if (!_over) {
    _over = YES;
    [self _failAll:NSXPCConnectionInvalid];
    if (_socket >= 0) {
      shutdown(_socket, SHUT_RDWR);
      if (!_reading) {
        close(_socket);
        _socket = -1;
      }
    }
    BOOL kept = _begun;
    dispatch_async(_queue, ^{
      void (^b)(void) = [[_invalid retain] autorelease];
      if (b) b();
      // These often keep the connection, which would stay for ever.
      [self setInvalidationHandler:nil];
      [self setInterruptionHandler:nil];
      [self setExportedObject:nil];
      [_exports removeAllObjects];
      if (kept) [self release];
    });
  }
  [_lock unlock];
}
- (void)scheduleSendBarrierBlock:(void (^)(void))b { dispatch_async(_queue, b); }

// ---- calls to the other side

- (id)_proxy:(void (^)(NSError *))b waits:(BOOL)y {
  MXERemote *r = [self _remote:0 as:_there];
  r->_owned = NO;
  r->_failed = [b copy];
  r->_waits = y;
  return r;
}
- (id)remoteObjectProxy { return [self _proxy:nil waits:NO]; }
- (id)remoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { return [self _proxy:b waits:NO]; }
- (id)synchronousRemoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { return [self _proxy:b waits:YES]; }
- (MXERemote *)_remote:(NSUInteger)number as:(NSXPCInterface *)kind {
  MXERemote *r = [[[MXERemote alloc] init] autorelease];
  r->_connection = [self retain];
  r->_kind = [kind retain];
  r->_number = number;
  r->_owned = number != 0;
  return r;
}
- (NSUInteger)_export:(id)o as:(NSXPCInterface *)kind {
  MXEExport *e = [[[MXEExport alloc] init] autorelease];
  e->_object = [o retain];
  e->_kind = [kind retain];
  [_lock lock];
  NSUInteger n = ++_exported;
  [_exports setObject:e forKey:[NSNumber numberWithUnsignedInteger:n]];
  [_lock unlock];
  return n;
}
- (BOOL)_write:(NSDictionary *)m {
  MXEXPCParcel *p = [[[MXEXPCParcel alloc] init] autorelease];
  p->_connection = self;
  [_writing lock];
  @try {
    [_lock lock];
    int s = [self _connect] ? _socket : -1;
    [_lock unlock];
    return s >= 0 && _MXESend(s, m, p);
  } @finally {
    [_writing unlock];
  }
}
- (void)_send:(NSInvocation *)i to:(MXERemote *)r {
  id block = nil;
  SEL s = [i selector];
  NSDictionary *arguments = _MXEPack(i, 2, r->_kind, s, NO, self, &block);
  NSMutableDictionary *m = [NSMutableDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:XPC_CALL], @"k", NSStringFromSelector(s), @"s", arguments, @"a", [NSNumber numberWithUnsignedInteger:r->_number], @"t", nil];
  MXEPending *p = [[[MXEPending alloc] init] autorelease];
  p->_failed = [r->_failed copy];
  p->_kind = [r->_kind retain];
  p->_selector = s;
  NSNumber *n = nil;
  if (block) {
    const char *types = _Block_signature(block);
    if (!types) [NSException raise:NSInvalidArgumentException format:@"NSXPCConnection: the block for the answer to %s has no signature", sel_getName(s)];
    p->_block = [block copy];
    if (r->_waits) p->_bell = dispatch_semaphore_create(0);
    [_lock lock];
    n = [NSNumber numberWithUnsignedInteger:++_next];
    [_pending setObject:p forKey:n];
    [_lock unlock];
    [m setObject:n forKey:@"n"];
    [m setObject:[NSString stringWithUTF8String:types] forKey:@"r"];
  }
  BOOL sent = NO;
  @try {
    sent = [self _write:m];
  } @catch (NSException *e) { // something that cannot be archived
    [_lock lock];
    if (n) [_pending removeObjectForKey:n];
    [_lock unlock];
    @throw;
  }
  if (!sent) {
    [_lock lock];
    BOOL mine = !n || [_pending objectForKey:n];
    if (n) [_pending removeObjectForKey:n];
    [_lock unlock];
    if (mine) {
      p->_problem = _over ? NSXPCConnectionInvalid : NSXPCConnectionInterrupted;
      [self _finish:p];
    }
  }
  if (p->_bell) {
    dispatch_semaphore_wait(p->_bell, DISPATCH_TIME_FOREVER);
    [p _finishOn:self];
  }
}

// ---- messages from the other side

- (void)_as:(void (^)(void))work {
  NSMutableDictionary *d = [[NSThread currentThread] threadDictionary];
  @autoreleasepool {
    [d setObject:self forKey:@"NSXPCConnection"];
    @try { work(); } @catch (NSException *e) { NSLog(@"NSXPCConnection: %@: %@", [e name], [e reason]); } @finally { [d removeObjectForKey:@"NSXPCConnection"]; }
  }
}
- (void)_take:(NSDictionary *)m {
  int k = [[m objectForKey:@"k"] intValue];
  NSNumber *n = [m objectForKey:@"n"];
  if (k == XPC_CALL) {
    dispatch_async(_queue, ^{ [self _as:^{ [self _perform:m]; }]; });
  } else if (k == XPC_RELEASE) {
    // After the calls that came before.
    dispatch_async(_queue, ^{
      [_lock lock];
      // Its end may send a message, which must not happen with the lock.
      if (n) [[[_exports objectForKey:n] retain] autorelease], [_exports removeObjectForKey:n];
      [_lock unlock];
    });
  } else if (n) {
    [_lock lock];
    MXEPending *p = [[[_pending objectForKey:n] retain] autorelease];
    [_pending removeObjectForKey:n];
    [_lock unlock];
    if (!p) return;
    p->_answer = [[m objectForKey:@"a"] retain];
    if (k == XPC_FAILED) p->_problem = NSXPCConnectionReplyInvalid;
    [self _finish:p];
  }
}
// Only what the interface names can be called.
- (void)_perform:(NSDictionary *)m {
  SEL s = NSSelectorFromString([m objectForKey:@"s"]);
  NSNumber *n = [m objectForKey:@"n"], *target = [m objectForKey:@"t"];
  id object = _object;
  NSXPCInterface *kind = _here;
  if ([target unsignedIntegerValue]) {
    [_lock lock];
    MXEExport *e = [[[_exports objectForKey:target] retain] autorelease];
    [_lock unlock];
    object = e ? e->_object : nil;
    kind = e ? e->_kind : nil;
  }
  object = [[object retain] autorelease];
  const char *types = s ? [kind _typesOf:s] : NULL;
  if (!types || ![object respondsToSelector:s]) {
    NSLog(@"NSXPCConnection: %@ cannot be called here", [m objectForKey:@"s"]);
    if (n) [self _dropped:n];
    return;
  }
  NSInvocation *i = [NSInvocation invocationWithMethodSignature:[NSMethodSignature signatureWithObjCTypes:types]];
  _MXEUnpack([m objectForKey:@"a"], i, 2, kind, s, NO, self);
  [i setSelector:s];
  NSString *shape = [m objectForKey:@"r"];
  if (n && shape) {
    NSMethodSignature *all = [i methodSignature];
    MXEAnswer *answer = [[[MXEAnswer alloc] init] autorelease];
    answer->_connection = [self retain];
    answer->_number = [n retain];
    answer->_kind = [kind retain];
    answer->_selector = s;
    id b = _MXEMakeBlock([shape UTF8String], ^(NSInvocation *x) { [answer _give:x]; });
    for (NSUInteger a = 2; a < [all numberOfArguments]; a++) {
      const char *t = [all getArgumentTypeAtIndex:a];
      if (t[0] == '@' && t[1] == '?') [i setArgument:&b atIndex:(NSInteger)a];
    }
  }
  [i invokeWithTarget:object];
}
- (void)_reply:(NSNumber *)n as:(NSXPCInterface *)kind selector:(SEL)s with:(NSInvocation *)i {
  NSDictionary *a = _MXEPack(i, 1, kind, s, YES, self, NULL);
  [self _write:[NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:XPC_REPLY], @"k", n, @"n", a, @"a", nil]];
}
- (void)_dropped:(NSNumber *)n { [self _write:[NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:XPC_FAILED], @"k", n, @"n", nil]]; }
- (void)_forget:(NSUInteger)number {
  [_lock lock];
  BOOL open = _socket >= 0 && !_over;
  [_lock unlock];
  if (open) [self _write:[NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:XPC_RELEASE], @"k", [NSNumber numberWithUnsignedInteger:number], @"n", nil]];
}
@end
