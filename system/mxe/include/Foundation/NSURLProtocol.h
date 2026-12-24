/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSNetwork.h>
typedef NS_ENUM(NSUInteger, NSURLCacheStoragePolicy) { NSURLCacheStorageAllowed, NSURLCacheStorageAllowedInMemoryOnly, NSURLCacheStorageNotAllowed };
@class NSURLProtocol, NSCachedURLResponse;
@protocol NSURLProtocolClient <NSObject>
- (void)URLProtocol:(NSURLProtocol *)p didReceiveResponse:(NSURLResponse *)r cacheStoragePolicy:(NSURLCacheStoragePolicy)c;
- (void)URLProtocol:(NSURLProtocol *)p didLoadData:(NSData *)d;
- (void)URLProtocolDidFinishLoading:(NSURLProtocol *)p;
- (void)URLProtocol:(NSURLProtocol *)p didFailWithError:(NSError *)e;
- (void)URLProtocol:(NSURLProtocol *)p wasRedirectedToRequest:(NSURLRequest *)n redirectResponse:(NSURLResponse *)r;
@end
@interface NSURLProtocol : NSObject { NSURLRequest *_request; NSCachedURLResponse *_cached; id<NSURLProtocolClient> _client; }
+ (BOOL)registerClass:(Class)c;
+ (void)unregisterClass:(Class)c;
+ (BOOL)canInitWithRequest:(NSURLRequest *)r;
+ (NSURLRequest *)canonicalRequestForRequest:(NSURLRequest *)r;
+ (BOOL)requestIsCacheEquivalent:(NSURLRequest *)a toRequest:(NSURLRequest *)b;
+ (id)propertyForKey:(NSString *)k inRequest:(NSURLRequest *)r;
+ (void)setProperty:(id)v forKey:(NSString *)k inRequest:(NSMutableURLRequest *)r;
+ (void)removePropertyForKey:(NSString *)k inRequest:(NSMutableURLRequest *)r;
- (instancetype)initWithRequest:(NSURLRequest *)r cachedResponse:(NSCachedURLResponse *)c client:(id<NSURLProtocolClient>)l;
@property (readonly, copy) NSURLRequest *request;
@property (readonly, copy) NSCachedURLResponse *cachedResponse;
@property (readonly, retain) id<NSURLProtocolClient> client;
- (void)startLoading;
- (void)stopLoading;
@end
