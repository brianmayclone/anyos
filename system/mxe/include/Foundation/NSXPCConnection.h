/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once

NS_ASSUME_NONNULL_BEGIN
@class NSError, NSSet, NSString, NSXPCConnection, NSXPCInterface, NSXPCListener, NSXPCListenerEndpoint;
typedef NSUInteger NSXPCConnectionOptions;
enum { NSXPCConnectionPrivileged = 1 << 12 };
enum { NSXPCConnectionInterrupted = 4097, NSXPCConnectionInvalid = 4099, NSXPCConnectionReplyInvalid = 4101 };

@protocol NSXPCProxyCreating
- (id)remoteObjectProxy;
- (id)remoteObjectProxyWithErrorHandler:(void (^)(NSError *error))handler;
- (id)synchronousRemoteObjectProxyWithErrorHandler:(void (^)(NSError *error))handler;
@end

@interface NSXPCConnection : NSObject <NSXPCProxyCreating>
- (instancetype)initWithServiceName:(NSString *)name;
- (instancetype)initWithMachServiceName:(NSString *)name options:(NSXPCConnectionOptions)options;
- (instancetype)initWithListenerEndpoint:(NSXPCListenerEndpoint *)endpoint;
@property (nullable, readonly, copy) NSString *serviceName;
@property (readonly, retain) NSXPCListenerEndpoint *endpoint;
@property (nullable, retain) NSXPCInterface *exportedInterface, *remoteObjectInterface;
@property (nullable, retain) id exportedObject;
@property (readonly, retain) id remoteObjectProxy;
@property (nullable, copy) void (^interruptionHandler)(void), (^invalidationHandler)(void);
@property (readonly) int processIdentifier;
@property (readonly) unsigned effectiveUserIdentifier, effectiveGroupIdentifier;
@property (readonly) int auditSessionIdentifier;
- (void)activate; - (void)resume; - (void)suspend; - (void)invalidate;
- (void)scheduleSendBarrierBlock:(void (^)(void))block;
- (void)setCodeSigningRequirement:(NSString *)requirement;
+ (nullable NSXPCConnection *)currentConnection;
@end

@protocol NSXPCListenerDelegate <NSObject>
@optional
- (BOOL)listener:(NSXPCListener *)listener shouldAcceptNewConnection:(NSXPCConnection *)connection;
@end
@interface NSXPCListener : NSObject
+ (NSXPCListener *)serviceListener;
+ (NSXPCListener *)anonymousListener;
- (instancetype)initWithMachServiceName:(NSString *)name;
@property (nullable, assign) id<NSXPCListenerDelegate> delegate;
@property (readonly, retain) NSXPCListenerEndpoint *endpoint;
- (void)activate; - (void)resume; - (void)suspend; - (void)invalidate;
- (void)setConnectionCodeSigningRequirement:(NSString *)requirement;
@end
@interface NSXPCListenerEndpoint : NSObject <NSSecureCoding>
@end

@interface NSXPCInterface : NSObject
+ (NSXPCInterface *)interfaceWithProtocol:(Protocol *)protocol;
@property (assign) Protocol *protocol;
- (void)setClasses:(NSSet<Class> *)classes forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)reply;
- (NSSet<Class> *)classesForSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)reply;
- (void)setInterface:(NSXPCInterface *)i forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)reply;
- (nullable NSXPCInterface *)interfaceForSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)reply;
@end
NS_ASSUME_NONNULL_END
