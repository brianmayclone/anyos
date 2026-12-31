/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSQueries.h>
#include <Foundation/NSNotes.h>
#include <MacTypes.h>

FOUNDATION_EXPORT NSString *const NSURLErrorDomain, *const NSURLErrorFailingURLErrorKey, *const NSURLErrorFailingURLStringErrorKey;
enum { NSURLErrorUnknown = -1, NSURLErrorCancelled = -999, NSURLErrorBadURL = -1000, NSURLErrorTimedOut = -1001, NSURLErrorUnsupportedURL = -1002, NSURLErrorCannotFindHost = -1003, NSURLErrorCannotConnectToHost = -1004,
  NSURLErrorNetworkConnectionLost = -1005, NSURLErrorHTTPTooManyRedirects = -1007, NSURLErrorNotConnectedToInternet = -1009, NSURLErrorBadServerResponse = -1011, NSURLErrorFileDoesNotExist = -1100, NSURLErrorSecureConnectionFailed = -1200,
  NSURLErrorServerCertificateUntrusted = -1202, NSURLErrorCannotCreateFile = -3000, NSURLErrorCannotWriteToFile = -3003 };
typedef NS_ENUM(NSUInteger, NSURLRequestCachePolicy) { NSURLRequestUseProtocolCachePolicy, NSURLRequestReloadIgnoringLocalCacheData, NSURLRequestReturnCacheDataElseLoad, NSURLRequestReturnCacheDataDontLoad, NSURLRequestReloadIgnoringLocalAndRemoteCacheData,
  NSURLRequestReloadRevalidatingCacheData, NSURLRequestReloadIgnoringCacheData = 1 };

@interface NSURLRequest : NSObject <NSSecureCoding, NSCopying, NSMutableCopying> { NSURL *_url; NSString *_method; NSMutableDictionary *_fields; NSData *_body; NSTimeInterval _timeout; NSUInteger _policy; }
+ (instancetype)requestWithURL:(NSURL *)u;
+ (instancetype)requestWithURL:(NSURL *)u cachePolicy:(NSURLRequestCachePolicy)p timeoutInterval:(NSTimeInterval)t;
- (instancetype)initWithURL:(NSURL *)u;
- (instancetype)initWithURL:(NSURL *)u cachePolicy:(NSURLRequestCachePolicy)p timeoutInterval:(NSTimeInterval)t;
@property (readonly, copy) NSURL *URL;
@property (readonly) NSURLRequestCachePolicy cachePolicy;
@property (readonly) NSTimeInterval timeoutInterval;
@property (readonly, copy) NSString *HTTPMethod;
@property (readonly, copy) NSDictionary *allHTTPHeaderFields;
@property (readonly, copy) NSData *HTTPBody;
- (NSString *)valueForHTTPHeaderField:(NSString *)f;
@end
@interface NSMutableURLRequest : NSURLRequest
@property (copy) NSURL *URL;
@property NSURLRequestCachePolicy cachePolicy;
@property NSTimeInterval timeoutInterval;
@property (copy) NSString *HTTPMethod;
@property (copy) NSDictionary *allHTTPHeaderFields;
@property (copy) NSData *HTTPBody;
- (void)setValue:(NSString *)v forHTTPHeaderField:(NSString *)f;
- (void)addValue:(NSString *)v forHTTPHeaderField:(NSString *)f;
@end

@interface NSURLResponse : NSObject <NSSecureCoding, NSCopying> { NSURL *_url; NSString *_type, *_encoding; long long _length; }
- (instancetype)initWithURL:(NSURL *)u MIMEType:(NSString *)t expectedContentLength:(NSInteger)n textEncodingName:(NSString *)e;
@property (readonly, copy) NSURL *URL;
@property (readonly, copy) NSString *MIMEType, *textEncodingName, *suggestedFilename;
@property (readonly) long long expectedContentLength;
@end
@interface NSHTTPURLResponse : NSURLResponse { NSInteger _status; NSDictionary *_fields; }
- (instancetype)initWithURL:(NSURL *)u statusCode:(NSInteger)s HTTPVersion:(NSString *)v headerFields:(NSDictionary *)f;
@property (readonly) NSInteger statusCode;
@property (readonly, copy) NSDictionary *allHeaderFields;
- (NSString *)valueForHTTPHeaderField:(NSString *)f;
+ (NSString *)localizedStringForStatusCode:(NSInteger)s;
@end

@class NSURLSession, NSURLSessionTask, NSURLSessionDataTask, NSURLSessionDownloadTask;
FOUNDATION_EXPORT const int64_t NSURLSessionTransferSizeUnknown;
@interface NSURLSessionConfiguration : NSObject <NSCopying> { NSDictionary *_fields; NSTimeInterval _requestTime, _resourceTime; NSURLRequestCachePolicy _policy; NSString *_name; BOOL _cellular; }
@property (class, readonly, retain) NSURLSessionConfiguration *defaultSessionConfiguration, *ephemeralSessionConfiguration;
+ (NSURLSessionConfiguration *)backgroundSessionConfigurationWithIdentifier:(NSString *)n;
@property (readonly, copy) NSString *identifier;
@property (copy) NSDictionary *HTTPAdditionalHeaders;
@property NSTimeInterval timeoutIntervalForRequest, timeoutIntervalForResource;
@property NSURLRequestCachePolicy requestCachePolicy;
@property BOOL allowsCellularAccess;
@end
typedef NS_ENUM(NSInteger, NSURLSessionResponseDisposition) { NSURLSessionResponseCancel, NSURLSessionResponseAllow, NSURLSessionResponseBecomeDownload, NSURLSessionResponseBecomeStream };
typedef NS_ENUM(NSInteger, NSURLSessionTaskState) { NSURLSessionTaskStateRunning, NSURLSessionTaskStateSuspended, NSURLSessionTaskStateCanceling, NSURLSessionTaskStateCompleted };
@protocol NSURLSessionDelegate <NSObject>
@optional
- (void)URLSession:(NSURLSession *)s didBecomeInvalidWithError:(NSError *)e;
@end
@protocol NSURLSessionTaskDelegate <NSURLSessionDelegate>
@optional
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)t didCompleteWithError:(NSError *)e;
@end
@protocol NSURLSessionDataDelegate <NSURLSessionTaskDelegate>
@optional
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveResponse:(NSURLResponse *)r completionHandler:(void (^)(NSURLSessionResponseDisposition d))c;
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveData:(NSData *)d;
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didBecomeDownloadTask:(NSURLSessionDownloadTask *)d;
@end
@protocol NSURLSessionDownloadDelegate <NSURLSessionTaskDelegate>
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didFinishDownloadingToURL:(NSURL *)u;
@optional
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didWriteData:(int64_t)n totalBytesWritten:(int64_t)w totalBytesExpectedToWrite:(int64_t)e;
@end
@interface NSURLSession : NSObject { NSURLSessionConfiguration *_configuration; id _delegate; NSOperationQueue *_queue; NSMutableSet *_tasks; NSUInteger _next; BOOL _closing; NSString *_description; }
@property (class, readonly, retain) NSURLSession *sharedSession;
+ (NSURLSession *)sessionWithConfiguration:(NSURLSessionConfiguration *)c;
+ (NSURLSession *)sessionWithConfiguration:(NSURLSessionConfiguration *)c delegate:(id<NSURLSessionDelegate>)d delegateQueue:(NSOperationQueue *)q;
@property (readonly, retain) NSOperationQueue *delegateQueue;
@property (readonly, retain) id<NSURLSessionDelegate> delegate;
@property (readonly, copy) NSURLSessionConfiguration *configuration;
@property (copy) NSString *sessionDescription;
- (void)finishTasksAndInvalidate;
- (void)invalidateAndCancel;
- (NSURLSessionDataTask *)dataTaskWithRequest:(NSURLRequest *)r;
- (NSURLSessionDataTask *)dataTaskWithURL:(NSURL *)u;
- (NSURLSessionDataTask *)dataTaskWithRequest:(NSURLRequest *)r completionHandler:(void (^)(NSData *d, NSURLResponse *r, NSError *e))c;
- (NSURLSessionDataTask *)dataTaskWithURL:(NSURL *)u completionHandler:(void (^)(NSData *d, NSURLResponse *r, NSError *e))c;
- (NSURLSessionDownloadTask *)downloadTaskWithRequest:(NSURLRequest *)r;
- (NSURLSessionDownloadTask *)downloadTaskWithURL:(NSURL *)u;
- (NSURLSessionDownloadTask *)downloadTaskWithRequest:(NSURLRequest *)r completionHandler:(void (^)(NSURL *u, NSURLResponse *r, NSError *e))c;
- (NSURLSessionDownloadTask *)downloadTaskWithURL:(NSURL *)u completionHandler:(void (^)(NSURL *u, NSURLResponse *r, NSError *e))c;
@end
@interface NSURLSessionTask : NSObject <NSCopying> {
  @package NSURLSession *_session; NSURLRequest *_original, *_current; NSURLResponse *_response; NSError *_error; void (^_done)(id, NSURLResponse *, NSError *); NSMutableData *_data; NSMutableDictionary *_heads; NSString *_place, *_description, *_problem;
  NSUInteger _number; NSInteger _state; int64_t _got, _expected; int _file; BOOL _started, _cancelled, _download; float _priority; }
@property (readonly) NSUInteger taskIdentifier;
@property (readonly, copy) NSURLRequest *originalRequest, *currentRequest;
@property (readonly, copy) NSURLResponse *response;
@property (readonly, copy) NSError *error;
@property (readonly) int64_t countOfBytesReceived, countOfBytesExpectedToReceive;
@property (readonly) NSURLSessionTaskState state;
@property (copy) NSString *taskDescription;
@property float priority;
- (void)resume;
- (void)suspend;
- (void)cancel;
@end
@interface NSURLSessionDataTask : NSURLSessionTask @end
@interface NSURLSessionDownloadTask : NSURLSessionTask @end

typedef NSString *NSValueTransformerName;
@interface NSValueTransformer : NSObject
+ (void)setValueTransformer:(NSValueTransformer *)t forName:(NSValueTransformerName)n;
+ (NSValueTransformer *)valueTransformerForName:(NSValueTransformerName)n;
+ (NSArray *)valueTransformerNames;
+ (Class)transformedValueClass;
+ (BOOL)allowsReverseTransformation;
- (id)transformedValue:(id)v;
- (id)reverseTransformedValue:(id)v;
@end
FOUNDATION_EXPORT NSValueTransformerName const NSNegateBooleanTransformerName, NSIsNilTransformerName, NSIsNotNilTransformerName;

typedef NS_ENUM(NSUInteger, NSPostingStyle) { NSPostWhenIdle = 1, NSPostASAP, NSPostNow };
typedef NS_OPTIONS(NSUInteger, NSNotificationCoalescing) { NSNotificationNoCoalescing, NSNotificationCoalescingOnName, NSNotificationCoalescingOnSender };
@interface NSNotificationQueue : NSObject { NSNotificationCenter *_center; NSMutableArray *_waiting; }
@property (class, readonly, retain) NSNotificationQueue *defaultQueue;
- (instancetype)initWithNotificationCenter:(NSNotificationCenter *)c;
- (void)enqueueNotification:(NSNotification *)n postingStyle:(NSPostingStyle)s;
- (void)enqueueNotification:(NSNotification *)n postingStyle:(NSPostingStyle)s coalesceMask:(NSNotificationCoalescing)m forModes:(NSArray *)modes;
- (void)dequeueNotificationsMatching:(NSNotification *)n coalesceMask:(NSUInteger)m;
@end
typedef NS_ENUM(NSUInteger, NSNotificationSuspensionBehavior) { NSNotificationSuspensionBehaviorDrop = 1, NSNotificationSuspensionBehaviorCoalesce, NSNotificationSuspensionBehaviorHold, NSNotificationSuspensionBehaviorDeliverImmediately };
@interface NSDistributedNotificationCenter : NSNotificationCenter
+ (NSDistributedNotificationCenter *)defaultCenter;
+ (NSDistributedNotificationCenter *)notificationCenterForType:(NSString *)t;
- (void)addObserver:(id)o selector:(SEL)s name:(NSNotificationName)n object:(NSString *)from suspensionBehavior:(NSNotificationSuspensionBehavior)b;
- (void)postNotificationName:(NSNotificationName)n object:(NSString *)o userInfo:(NSDictionary *)i deliverImmediately:(BOOL)d;
@property BOOL suspended;
@end

@interface NSHost : NSObject { NSArray *_names, *_addresses; }
+ (instancetype)currentHost;
+ (instancetype)hostWithName:(NSString *)n;
@property (readonly, copy) NSString *name, *address, *localizedName;
@property (readonly, copy) NSArray *names, *addresses;
@end
@class NSNetService;
FOUNDATION_EXPORT NSString *const NSNetServicesErrorCode, *const NSNetServicesErrorDomain;
@protocol NSNetServiceDelegate <NSObject>
@optional
- (void)netServiceWillPublish:(NSNetService *)s;
- (void)netServiceDidPublish:(NSNetService *)s;
- (void)netService:(NSNetService *)s didNotPublish:(NSDictionary *)e;
- (void)netService:(NSNetService *)s didNotResolve:(NSDictionary *)e;
- (void)netServiceDidStop:(NSNetService *)s;
@end
@interface NSNetService : NSObject { NSString *_domain, *_type, *_name; NSInteger _port; id _delegate; }
- (instancetype)initWithDomain:(NSString *)d type:(NSString *)t name:(NSString *)n port:(int)p;
@property (readonly, copy) NSString *name, *type, *domain;
@property (readonly) NSInteger port;
@property (assign) id<NSNetServiceDelegate> delegate;
- (void)publish;
- (void)resolveWithTimeout:(NSTimeInterval)t;
- (void)stop;
@end
@class NSNetServiceBrowser;
@protocol NSNetServiceBrowserDelegate <NSObject>
@optional
- (void)netServiceBrowserWillSearch:(NSNetServiceBrowser *)b;
- (void)netServiceBrowserDidStopSearch:(NSNetServiceBrowser *)b;
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didNotSearch:(NSDictionary *)e;
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didFindDomain:(NSString *)d moreComing:(BOOL)more;
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didFindService:(NSNetService *)s moreComing:(BOOL)more;
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didRemoveDomain:(NSString *)d moreComing:(BOOL)more;
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didRemoveService:(NSNetService *)s moreComing:(BOOL)more;
@end
@interface NSNetServiceBrowser : NSObject { id _delegate; BOOL _peer; }
@property (assign) id<NSNetServiceBrowserDelegate> delegate;
@property BOOL includesPeerToPeer;
- (void)searchForBrowsableDomains;
- (void)searchForRegistrationDomains;
- (void)searchForServicesOfType:(NSString *)t inDomain:(NSString *)d;
- (void)stop;
@end

@interface NSDataDetector : NSRegularExpression { uint64_t _kinds; }
+ (NSDataDetector *)dataDetectorWithTypes:(uint64_t)t error:(NSError **)e;
- (instancetype)initWithTypes:(uint64_t)t error:(NSError **)e;
@property (readonly) uint64_t checkingTypes;
@end
@interface NSTextCheckingResult (NSLinks)
@property (readonly, copy) NSURL *URL;
@end
