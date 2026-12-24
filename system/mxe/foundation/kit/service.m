// Services in processes of their own (XPC). MXE does not start them: a
// connection is invalid from the start, which programs have to expect anyway.
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
@interface NSXPCInterface : NSObject { @public Protocol *_kind; }
@end
@implementation NSXPCInterface
+ (id)interfaceWithProtocol:(Protocol *)p { NSXPCInterface *i = [[[self alloc] init] autorelease]; i->_kind = p; return i; } - (Protocol *)protocol { return _kind; } - (void)setProtocol:(Protocol *)p { _kind = p; }
- (void)setClasses:(NSSet *)c forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { } - (NSSet *)classesForSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { return [NSSet set]; } - (void)setInterface:(NSXPCInterface *)i forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { }
@end
// Stands for the object on the other side. Every message fails.
@interface MXEAway : NSObject { @public Protocol *_kind; void (^_failed)(NSError *); }
@end
@implementation MXEAway
- (void)dealloc { [_failed release]; [super dealloc]; } - (BOOL)conformsToProtocol:(Protocol *)p { return p == _kind || [super conformsToProtocol:p]; }
static const char *shape(Protocol *p, SEL s) { if (!p) return NULL; struct objc_method_description d = protocol_getMethodDescription(p, s, YES, YES); if (!d.types) d = protocol_getMethodDescription(p, s, NO, YES); if (d.types) return d.types; unsigned n = 0; Protocol **up = (Protocol **)protocol_copyProtocolList(p, &n); const char *t = NULL; for (unsigned i = 0; i < n && !t; i++) t = shape(up[i], s); free(up); return t; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { const char *t = shape(_kind, s); return t ? [NSMethodSignature signatureWithObjCTypes:t] : [super methodSignatureForSelector:s]; } - (BOOL)respondsToSelector:(SEL)s { return shape(_kind, s) || [super respondsToSelector:s]; }
- (void)forwardInvocation:(NSInvocation *)i { void (^f)(NSError *) = [[_failed retain] autorelease]; if (f) dispatch_async(dispatch_get_global_queue(0, 0), ^{ f([NSError errorWithDomain:NSCocoaErrorDomain code:4099 userInfo:nil]); }); }
@end
@interface NSXPCConnection : NSObject { NSXPCInterface *_there, *_here; id _object, _endpoint; NSString *_name; void (^_invalid)(void); void (^_cut)(void); BOOL _begun, _over; }
@end
@implementation NSXPCConnection
- (id)initWithServiceName:(NSString *)n { if ((self = [super init])) _name = [n copy]; return self; } - (id)initWithMachServiceName:(NSString *)n options:(NSUInteger)o { return [self initWithServiceName:n]; } - (id)initWithListenerEndpoint:(id)e { if ((self = [super init])) _endpoint = [e retain]; return self; } + (id)currentConnection { return nil; }
- (void)dealloc { [_there release]; [_here release]; [_object release]; [_endpoint release]; [_name release]; [_invalid release]; [_cut release]; [super dealloc]; } - (NSString *)serviceName { return _name; } - (id)endpoint { return _endpoint; }
- (id)remoteObjectInterface { return _there; } - (void)setRemoteObjectInterface:(id)i { [_there autorelease]; _there = [i retain]; } - (id)exportedInterface { return _here; } - (void)setExportedInterface:(id)i { [_here autorelease]; _here = [i retain]; } - (id)exportedObject { return _object; } - (void)setExportedObject:(id)o { [_object autorelease]; _object = [o retain]; }
- (void (^)(void))invalidationHandler { return _invalid; } - (void)setInvalidationHandler:(void (^)(void))b { [_invalid autorelease]; _invalid = [b copy]; } - (void (^)(void))interruptionHandler { return _cut; } - (void)setInterruptionHandler:(void (^)(void))b { [_cut autorelease]; _cut = [b copy]; }
- (void)_end { if (_over) return; _over = YES; [self retain]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ void (^b)(void) = [[_invalid retain] autorelease]; if (b) b(); [self release]; }); }
- (void)setCodeSigningRequirement:(NSString *)s { } - (void)resume { if (!_begun) { _begun = YES; [self _end]; } } - (void)activate { [self resume]; } - (void)suspend { } - (void)invalidate { [self _end]; } - (int)processIdentifier { return 0; } - (unsigned)effectiveUserIdentifier { return (unsigned)-1; } - (unsigned)effectiveGroupIdentifier { return (unsigned)-1; } - (void)scheduleSendBarrierBlock:(void (^)(void))b { b = [[b copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), b); }
- (id)remoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { MXEAway *a = [[[MXEAway alloc] init] autorelease]; a->_kind = [_there protocol]; a->_failed = [b copy]; return a; } - (id)synchronousRemoteObjectProxyWithErrorHandler:(void (^)(NSError *))b { return [self remoteObjectProxyWithErrorHandler:b]; } - (id)remoteObjectProxy { return [self remoteObjectProxyWithErrorHandler:nil]; }
@end
@interface NSXPCListenerEndpoint : NSObject <NSCopying>
@end
@implementation NSXPCListenerEndpoint
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
@end
@interface NSXPCListener : NSObject { id _delegate, _endpoint; }
@end
@implementation NSXPCListener
+ (id)anonymousListener { return [[[self alloc] init] autorelease]; } + (id)serviceListener { static id s; if (!s) s = [[self alloc] init]; return s; } - (id)initWithMachServiceName:(NSString *)n { return [self init]; } - (void)dealloc { [_endpoint release]; [super dealloc]; }
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (id)endpoint { if (!_endpoint) _endpoint = [[NSXPCListenerEndpoint alloc] init]; return _endpoint; } - (void)setConnectionCodeSigningRequirement:(NSString *)s { } - (void)resume { } - (void)activate { } - (void)suspend { } - (void)invalidate { }
@end
