/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSPlaces.h>
@class NSInputStream, NSOutputStream, NSStream;
typedef NSString *NSStreamPropertyKey;
FOUNDATION_EXPORT NSStreamPropertyKey const NSStreamDataWrittenToMemoryStreamKey, NSStreamFileCurrentOffsetKey, NSStreamSocketSecurityLevelKey, NSStreamSOCKSProxyConfigurationKey, NSStreamNetworkServiceType;
FOUNDATION_EXPORT NSString *const NSStreamSocketSecurityLevelNone, *const NSStreamSocketSecurityLevelSSLv2, *const NSStreamSocketSecurityLevelSSLv3, *const NSStreamSocketSecurityLevelTLSv1, *const NSStreamSocketSecurityLevelNegotiatedSSL;
FOUNDATION_EXPORT NSString *const NSStreamSocketSSLErrorDomain, *const NSStreamSOCKSErrorDomain;
typedef NS_ENUM(NSUInteger, NSStreamStatus) { NSStreamStatusNotOpen, NSStreamStatusOpening, NSStreamStatusOpen, NSStreamStatusReading, NSStreamStatusWriting, NSStreamStatusAtEnd, NSStreamStatusClosed, NSStreamStatusError };
typedef NS_OPTIONS(NSUInteger, NSStreamEvent) { NSStreamEventNone = 0, NSStreamEventOpenCompleted = 1, NSStreamEventHasBytesAvailable = 2, NSStreamEventHasSpaceAvailable = 4, NSStreamEventErrorOccurred = 8, NSStreamEventEndEncountered = 16 };
@protocol NSStreamDelegate <NSObject>
@optional
- (void)stream:(NSStream *)s handleEvent:(NSStreamEvent)e;
@end
@interface NSStream : NSObject
- (void)open;
- (void)close;
@property (assign) id<NSStreamDelegate> delegate;
- (id)propertyForKey:(NSStreamPropertyKey)k;
- (BOOL)setProperty:(id)p forKey:(NSStreamPropertyKey)k;
- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSRunLoopMode)m;
- (void)removeFromRunLoop:(NSRunLoop *)l forMode:(NSRunLoopMode)m;
@property (readonly) NSStreamStatus streamStatus;
@property (readonly, copy) NSError *streamError;
@end
@interface NSInputStream : NSStream
- (NSInteger)read:(uint8_t *)to maxLength:(NSUInteger)n;
- (BOOL)getBuffer:(uint8_t **)b length:(NSUInteger *)n;
@property (readonly) BOOL hasBytesAvailable;
- (instancetype)initWithData:(NSData *)d;
- (instancetype)initWithURL:(NSURL *)u;
@end
@interface NSOutputStream : NSStream
- (NSInteger)write:(const uint8_t *)b maxLength:(NSUInteger)n;
@property (readonly) BOOL hasSpaceAvailable;
- (instancetype)initToMemory;
- (instancetype)initToBuffer:(uint8_t *)b capacity:(NSUInteger)n;
- (instancetype)initWithURL:(NSURL *)u append:(BOOL)a;
@end
@interface NSStream (NSSocketStreamCreationExtensions)
+ (void)getStreamsToHostWithName:(NSString *)h port:(NSInteger)p inputStream:(NSInputStream **)i outputStream:(NSOutputStream **)o;
+ (void)getBoundStreamsWithBufferSize:(NSUInteger)n inputStream:(NSInputStream **)i outputStream:(NSOutputStream **)o;
@end
@interface NSInputStream (NSInputStreamExtensions)
- (instancetype)initWithFileAtPath:(NSString *)p;
+ (instancetype)inputStreamWithData:(NSData *)d;
+ (instancetype)inputStreamWithFileAtPath:(NSString *)p;
+ (instancetype)inputStreamWithURL:(NSURL *)u;
@end
@interface NSOutputStream (NSOutputStreamExtensions)
- (instancetype)initToFileAtPath:(NSString *)p append:(BOOL)a;
+ (instancetype)outputStreamToMemory;
+ (instancetype)outputStreamToBuffer:(uint8_t *)b capacity:(NSUInteger)n;
+ (instancetype)outputStreamToFileAtPath:(NSString *)p append:(BOOL)a;
+ (instancetype)outputStreamWithURL:(NSURL *)u append:(BOOL)a;
@end
