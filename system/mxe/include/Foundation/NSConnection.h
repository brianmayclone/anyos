/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSBase.h>
#include <Foundation/NSPlaces.h>
#include <Foundation/NSString.h>
NS_ASSUME_NONNULL_BEGIN
@class NSDistantObject, NSConnection, NSData, NSArray;

@interface NSPort : NSObject <NSCopying> { @private void *_source; uint32_t _number; BOOL _invalid; id _delegate; }
+ (NSPort *)port;
- (void)invalidate;
@property (readonly, getter=isValid) BOOL valid;
@property (nullable, assign) id delegate;
- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m;
- (void)removeFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m;
@property (readonly) uint32_t machPort;
@end
@interface NSMachPort : NSPort @end
@interface NSRunLoop (NSPortRunLoop)
- (void)addPort:(NSPort *)p forMode:(NSString *)m;
- (void)removePort:(NSPort *)p forMode:(NSString *)m;
@end
FOUNDATION_EXPORT NSString *const NSPortDidBecomeInvalidNotification, *const NSConnectionReplyMode, *const NSConnectionDidDieNotification,
    *const NSConnectionDidInitializeNotification, *const NSFailedAuthenticationException;

@interface NSConnection : NSObject { @private struct MXELink *_link; }
@property (class, readonly, copy) NSArray *allConnections;
+ (NSConnection *)defaultConnection;
+ (nullable instancetype)connectionWithRegisteredName:(NSString *)n host:(nullable NSString *)h;
+ (nullable NSDistantObject *)rootProxyForConnectionWithRegisteredName:(NSString *)n host:(nullable NSString *)h;
+ (nullable instancetype)serviceConnectionWithName:(NSString *)n rootObject:(id)o;
+ (nullable instancetype)connectionWithReceivePort:(nullable NSPort *)r sendPort:(nullable NSPort *)s;
- (nullable instancetype)initWithReceivePort:(nullable NSPort *)r sendPort:(nullable NSPort *)s;
- (BOOL)registerName:(nullable NSString *)n;
@property (nullable, retain) id rootObject;
@property (nullable, assign) id delegate;
@property (readonly, retain) NSDistantObject *rootProxy;
@property NSTimeInterval requestTimeout, replyTimeout;
@property BOOL independentConversationQueueing;
@property (readonly, getter=isValid) BOOL valid;
- (void)invalidate;
@property (readonly, copy) NSArray *requestModes, *remoteObjects, *localObjects;
- (void)addRequestMode:(NSString *)m;
- (void)removeRequestMode:(NSString *)m;
- (void)addRunLoop:(NSRunLoop *)l;
- (void)removeRunLoop:(NSRunLoop *)l;
- (void)runInNewThread;
- (void)enableMultipleThreads;
@property (readonly) BOOL multipleThreadsEnabled;
@property (readonly, retain) NSPort *sendPort, *receivePort;
@end
@interface NSObject (NSConnectionDelegate)
- (BOOL)connection:(NSConnection *)parent shouldMakeNewConnection:(NSConnection *)c;
- (BOOL)makeNewConnection:(NSConnection *)c sender:(NSConnection *)parent;
@end

@interface NSDistantObject : NSProxy { @package NSConnection *_connection; uint64_t _number; NSUInteger _received; Protocol *_protocol; }
@property (readonly, retain) NSConnection *connectionForProxy;
- (void)setProtocolForProxy:(nullable Protocol *)p;
@end
@interface NSProtocolChecker : NSProxy { id _target; Protocol *_protocol; }
+ (instancetype)protocolCheckerWithTarget:(NSObject *)t protocol:(Protocol *)p;
- (instancetype)initWithTarget:(NSObject *)t protocol:(Protocol *)p;
@property (readonly) Protocol *protocol;
@property (nullable, readonly, retain) NSObject *target;
@end
NS_ASSUME_NONNULL_END

NS_ASSUME_NONNULL_BEGIN
typedef struct { CGFloat m11, m12, m21, m22, tX, tY; } NSAffineTransformStruct;
@interface NSAffineTransform : NSObject <NSCopying, NSSecureCoding> { NSAffineTransformStruct _m; }
+ (NSAffineTransform *)transform;
- (instancetype)initWithTransform:(NSAffineTransform *)t;
- (void)translateXBy:(CGFloat)x yBy:(CGFloat)y;
- (void)rotateByDegrees:(CGFloat)a;
- (void)rotateByRadians:(CGFloat)a;
- (void)scaleBy:(CGFloat)s;
- (void)scaleXBy:(CGFloat)x yBy:(CGFloat)y;
- (void)invert;
- (void)appendTransform:(NSAffineTransform *)t;
- (void)prependTransform:(NSAffineTransform *)t;
- (NSPoint)transformPoint:(NSPoint)p;
- (NSSize)transformSize:(NSSize)s;
@property NSAffineTransformStruct transformStruct;
@end
NS_ASSUME_NONNULL_END
