/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <Foundation/NSNetwork.h>

@class NSURLConnection, NSOperationQueue, NSRunLoop;
@protocol NSURLConnectionDelegate <NSObject>
@optional
- (void)connection:(NSURLConnection *)c didFailWithError:(NSError *)e;
- (BOOL)connectionShouldUseCredentialStorage:(NSURLConnection *)c;
@end
@protocol NSURLConnectionDataDelegate <NSURLConnectionDelegate>
@optional
- (NSURLRequest *)connection:(NSURLConnection *)c willSendRequest:(NSURLRequest *)r redirectResponse:(NSURLResponse *)a;
- (void)connection:(NSURLConnection *)c didReceiveResponse:(NSURLResponse *)r;
- (void)connection:(NSURLConnection *)c didReceiveData:(NSData *)d;
- (void)connectionDidFinishLoading:(NSURLConnection *)c;
@end

/// The interface before NSURLSession, which does the work.
@interface NSURLConnection : NSObject {
  NSURLRequest *_request;
  NSURLSession *_session;
  NSURLSessionTask *_task;
  id _delegate;
  NSOperationQueue *_queue;
  NSMutableArray *_places; // run loops and their modes
  BOOL _started, _over;
}
+ (BOOL)canHandleRequest:(NSURLRequest *)r;
+ (NSData *)sendSynchronousRequest:(NSURLRequest *)r returningResponse:(NSURLResponse **)a error:(NSError **)e;
+ (void)sendAsynchronousRequest:(NSURLRequest *)r queue:(NSOperationQueue *)q completionHandler:(void (^)(NSURLResponse *a, NSData *d, NSError *e))c;
+ (NSURLConnection *)connectionWithRequest:(NSURLRequest *)r delegate:(id)d;
- (id)initWithRequest:(NSURLRequest *)r delegate:(id)d;
- (id)initWithRequest:(NSURLRequest *)r delegate:(id)d startImmediately:(BOOL)now;
@property(readonly, copy) NSURLRequest *originalRequest, *currentRequest;
- (void)start;
- (void)cancel;
- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m;
- (void)unscheduleFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m;
- (void)setDelegateQueue:(NSOperationQueue *)q;
@end
