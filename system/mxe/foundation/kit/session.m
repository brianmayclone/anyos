// NSURLSession on libcurl, which is loaded with the first request. Each task
// that runs has a thread of its own; its messages go to the queue of the
// session. Certificates are always checked, and there is no way around it.
#import "../private.h"
#import <Foundation/NSNetwork.h>
#include <dlfcn.h>
#include <pthread.h>
#include <unistd.h>
#define CURL_DISABLE_TYPECHECK 1
#include <curl/curl.h>
#undef curl_easy_setopt
#undef curl_easy_getinfo

const int64_t NSURLSessionTransferSizeUnknown = -1;
NSString *const NSURLErrorFailingURLErrorKey = @"NSErrorFailingURLKey", *const NSURLErrorFailingURLStringErrorKey = @"NSErrorFailingURLStringKey";
static struct { __typeof__(&curl_easy_init) init; __typeof__(&curl_easy_setopt) set; __typeof__(&curl_easy_perform) perform; __typeof__(&curl_easy_getinfo) get; __typeof__(&curl_easy_cleanup) cleanup; __typeof__(&curl_slist_append) append; __typeof__(&curl_slist_free_all) drop; } curl;
static void load(void) {
  void *l = dlopen("/usr/lib/libcurl.4.dylib", RTLD_NOW); if (!l) return; __typeof__(&curl_global_init) begin = dlsym(l, "curl_global_init"); if (!begin || begin(CURL_GLOBAL_ALL)) return;
  curl.set = dlsym(l, "curl_easy_setopt"); curl.perform = dlsym(l, "curl_easy_perform"); curl.get = dlsym(l, "curl_easy_getinfo"); curl.cleanup = dlsym(l, "curl_easy_cleanup"); curl.append = dlsym(l, "curl_slist_append"); curl.drop = dlsym(l, "curl_slist_free_all"); curl.init = dlsym(l, "curl_easy_init");
}

@interface NSURLSession (MXE)
- (void)_ended:(NSURLSessionTask *)t;
- (void)_tell:(void (^)(void))b wait:(BOOL)w;
@end
@interface NSURLSessionTask (MXE)
- (id)_initIn:(NSURLSession *)s request:(NSURLRequest *)r number:(NSUInteger)n done:(id)c;
@end

@implementation NSURLSessionConfiguration
+ (NSURLSessionConfiguration *)defaultSessionConfiguration { return [[[self alloc] init] autorelease]; }
+ (NSURLSessionConfiguration *)ephemeralSessionConfiguration { return [[[self alloc] init] autorelease]; }
+ (NSURLSessionConfiguration *)backgroundSessionConfigurationWithIdentifier:(NSString *)n { NSURLSessionConfiguration *c = [[[self alloc] init] autorelease]; c->_name = [n copy]; return c; }
- (id)init { if ((self = [super init])) { _requestTime = 60; _resourceTime = 7 * 24 * 3600; _cellular = YES; } return self; }
- (void)dealloc { [_fields release]; [_name release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSURLSessionConfiguration *c = [[[self class] alloc] init]; c->_fields = [_fields copy]; c->_name = [_name copy]; c->_requestTime = _requestTime; c->_resourceTime = _resourceTime; c->_policy = _policy; c->_cellular = _cellular; return c; }
@synthesize identifier = _name, HTTPAdditionalHeaders = _fields, timeoutIntervalForRequest = _requestTime, timeoutIntervalForResource = _resourceTime, requestCachePolicy = _policy, allowsCellularAccess = _cellular;
@end

@implementation NSURLSession
+ (NSURLSession *)sharedSession { static NSURLSession *s; static dispatch_once_t once; dispatch_once(&once, ^{ s = [[self sessionWithConfiguration:[NSURLSessionConfiguration defaultSessionConfiguration]] retain]; }); return s; }
+ (NSURLSession *)sessionWithConfiguration:(NSURLSessionConfiguration *)c { return [self sessionWithConfiguration:c delegate:nil delegateQueue:nil]; }
+ (NSURLSession *)sessionWithConfiguration:(NSURLSessionConfiguration *)c delegate:(id)d delegateQueue:(NSOperationQueue *)q {
  NSURLSession *s = [[[self alloc] init] autorelease]; s->_configuration = c ? [c copy] : [[NSURLSessionConfiguration alloc] init]; s->_delegate = [d retain]; s->_queue = [q retain]; s->_tasks = [[NSMutableSet alloc] init];
  if (!q) { s->_queue = [[NSOperationQueue alloc] init]; [s->_queue setMaxConcurrentOperationCount:1]; } return s;
}
- (void)dealloc { [_configuration release]; [_delegate release]; [_queue release]; [_tasks release]; [_description release]; [super dealloc]; }
- (NSOperationQueue *)delegateQueue { return _queue; }
- (id)delegate { @synchronized(self) { return [[_delegate retain] autorelease]; } }
- (NSURLSessionConfiguration *)configuration { return [[_configuration copy] autorelease]; }
@synthesize sessionDescription = _description;
- (void)_tell:(void (^)(void))b wait:(BOOL)w {
  if (!w) { [_queue addOperationWithBlock:b]; return; }
  dispatch_semaphore_t s = dispatch_semaphore_create(0); [_queue addOperationWithBlock:^{ @try { b(); } @finally { dispatch_semaphore_signal(s); } }]; dispatch_semaphore_wait(s, DISPATCH_TIME_FOREVER); dispatch_release(s);
}
- (void)_close { // With the lock held and no task left.
  id d = _delegate; _delegate = nil; if (!d) return;
  [_queue addOperationWithBlock:^{ if ([d respondsToSelector:@selector(URLSession:didBecomeInvalidWithError:)]) [d URLSession:self didBecomeInvalidWithError:nil]; [d release]; }];
}
- (void)_ended:(NSURLSessionTask *)t { @synchronized(self) { [_tasks removeObject:t]; if (_closing && ![_tasks count]) [self _close]; } }
- (void)_end:(BOOL)cancel {
  if (self == [NSURLSession sharedSession]) return; NSArray *all; @synchronized(self) { _closing = YES; all = [_tasks allObjects]; if (![all count]) [self _close]; } if (cancel) for (NSURLSessionTask *t in all) [t cancel];
}
- (void)finishTasksAndInvalidate { [self _end:NO]; }
- (void)getAllTasksWithCompletionHandler:(void (^)(NSArray *))b { NSArray *all; @synchronized(self) { all = [_tasks allObjects]; } b = [[b copy] autorelease]; if (_queue) [_queue addOperationWithBlock:^{ b(all); }]; else dispatch_async(dispatch_get_global_queue(0, 0), ^{ b(all); }); }
- (void)invalidateAndCancel { [self _end:YES]; }
- (id)_task:(Class)c request:(NSURLRequest *)r done:(id)done {
  CHECK_NIL(r); @synchronized(self) { if (_closing) _MXERaise(NSGenericException, @"Task created in a session that has been invalidated"); NSURLSessionTask *t = [[[c alloc] _initIn:self request:r number:++_next done:done] autorelease]; [_tasks addObject:t]; return t; }
}
- (NSURLSessionDataTask *)dataTaskWithRequest:(NSURLRequest *)r { return [self dataTaskWithRequest:r completionHandler:nil]; }
- (NSURLSessionDataTask *)dataTaskWithURL:(NSURL *)u { return [self dataTaskWithRequest:[NSURLRequest requestWithURL:u] completionHandler:nil]; }
- (NSURLSessionDataTask *)dataTaskWithURL:(NSURL *)u completionHandler:(void (^)(NSData *, NSURLResponse *, NSError *))c { return [self dataTaskWithRequest:[NSURLRequest requestWithURL:u] completionHandler:c]; }
- (NSURLSessionDataTask *)dataTaskWithRequest:(NSURLRequest *)r completionHandler:(void (^)(NSData *, NSURLResponse *, NSError *))c { return [self _task:[NSURLSessionDataTask class] request:r done:c]; }
- (NSURLSessionDownloadTask *)downloadTaskWithRequest:(NSURLRequest *)r { return [self downloadTaskWithRequest:r completionHandler:nil]; }
- (NSURLSessionDownloadTask *)downloadTaskWithURL:(NSURL *)u { return [self downloadTaskWithRequest:[NSURLRequest requestWithURL:u] completionHandler:nil]; }
- (NSURLSessionDownloadTask *)downloadTaskWithURL:(NSURL *)u completionHandler:(void (^)(NSURL *, NSURLResponse *, NSError *))c { return [self downloadTaskWithRequest:[NSURLRequest requestWithURL:u] completionHandler:c]; }
- (NSURLSessionDownloadTask *)downloadTaskWithRequest:(NSURLRequest *)r completionHandler:(void (^)(NSURL *, NSURLResponse *, NSError *))c { return [self _task:[NSURLSessionDownloadTask class] request:r done:c]; }
@end

@implementation NSURLSessionTask
- (id)_initIn:(NSURLSession *)s request:(NSURLRequest *)r number:(NSUInteger)n done:(id)c {
  if ((self = [super init])) { _session = [s retain]; _original = [r copy]; _current = [_original retain]; _number = n; _done = [c copy]; _state = NSURLSessionTaskStateSuspended; _expected = -1; _file = -1; _priority = .5; _download = [self isKindOfClass:[NSURLSessionDownloadTask class]]; } return self;
}
- (void)dealloc { if (_file >= 0) close(_file); [_session release]; [_original release]; [_current release]; [_response release]; [_error release]; [_done release]; [_data release]; [_heads release]; [_place release]; [_description release]; [_problem release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSUInteger)taskIdentifier { return _number; }
- (NSURLRequest *)originalRequest { return _original; }
- (NSURLRequest *)currentRequest { @synchronized(self) { return [[_current retain] autorelease]; } }
- (NSURLResponse *)response { @synchronized(self) { return [[_response retain] autorelease]; } }
- (NSError *)error { @synchronized(self) { return [[_error retain] autorelease]; } }
- (int64_t)countOfBytesReceived { return __atomic_load_n(&_got, __ATOMIC_RELAXED); }
- (int64_t)countOfBytesExpectedToReceive { return __atomic_load_n(&_expected, __ATOMIC_RELAXED); }
- (NSURLSessionTaskState)state { return __atomic_load_n(&_state, __ATOMIC_ACQUIRE); }
@synthesize taskDescription = _description, priority = _priority;
- (void)suspend { @synchronized(self) { if (_state == NSURLSessionTaskStateRunning) __atomic_store_n(&_state, NSURLSessionTaskStateSuspended, __ATOMIC_RELEASE); } }
- (void)_start { // With the lock held.
  if (_started) return; _started = YES; [self retain]; pthread_t t; pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
  int r = pthread_create(&t, &a, run, self); pthread_attr_destroy(&a); if (r) dispatch_async(dispatch_get_global_queue(0, 0), ^{ run(self); });
}
- (void)resume { @synchronized(self) { if (_state != NSURLSessionTaskStateSuspended) return; __atomic_store_n(&_state, NSURLSessionTaskStateRunning, __ATOMIC_RELEASE); [self _start]; } }
- (void)cancel { @synchronized(self) { if (_state == NSURLSessionTaskStateCompleted) return; __atomic_store_n(&_cancelled, YES, __ATOMIC_RELEASE); __atomic_store_n(&_state, NSURLSessionTaskStateCanceling, __ATOMIC_RELEASE); [self _start]; } }

static BOOL cancelled(NSURLSessionTask *t) { return __atomic_load_n(&t->_cancelled, __ATOMIC_ACQUIRE); }
static size_t head(char *p, size_t s, size_t n, void *to) { @autoreleasepool {
  NSURLSessionTask *t = to; size_t k = s * n; NSString *l = [[[NSString alloc] initWithBytes:p length:k encoding:NSUTF8StringEncoding] autorelease] ?: [[[NSString alloc] initWithBytes:p length:k encoding:NSISOLatin1StringEncoding] autorelease];
  l = [l stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]]; NSRange c = [l rangeOfString:@":"];
  if ([l hasPrefix:@"HTTP/"]) [t->_heads removeAllObjects]; // Of the last answer only.
  else if (c.location != NSNotFound) { NSString *f = [l substringToIndex:c.location], *v = [[l substringFromIndex:c.location + 1] stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]], *old = nil;
    for (NSString *o in t->_heads) if ([o caseInsensitiveCompare:f] == NSOrderedSame) { f = o; old = [t->_heads objectForKey:o]; break; }
    [t->_heads setObject:old ? [NSString stringWithFormat:@"%@, %@", old, v] : v forKey:f]; }
  return k;
} }
// Tells about the answer before its first byte. NO ends the task.
static BOOL answer(NSURLSessionTask *t, CURL *h) {
  if (t->_response) return YES; long code = 0; char *at = NULL; curl_off_t size = -1; curl.get(h, CURLINFO_RESPONSE_CODE, &code); curl.get(h, CURLINFO_EFFECTIVE_URL, &at); curl.get(h, CURLINFO_CONTENT_LENGTH_DOWNLOAD_T, &size);
  NSURL *u = (at ? [NSURL URLWithString:[NSString stringWithUTF8String:at]] : nil) ?: [t->_original URL]; BOOL packed = NO; for (NSString *k in t->_heads) if ([k caseInsensitiveCompare:@"Content-Encoding"] == NSOrderedSame) packed = YES;
  NSURLResponse *r = code ? [[NSHTTPURLResponse alloc] initWithURL:u statusCode:code HTTPVersion:@"HTTP/1.1" headerFields:t->_heads] : [[NSURLResponse alloc] initWithURL:u MIMEType:nil expectedContentLength:(NSInteger)size textEncodingName:nil];
  @synchronized(t) { t->_response = r; if (![u isEqual:[t->_current URL]]) { NSMutableURLRequest *q = [t->_current mutableCopy]; [q setURL:u]; [t->_current release]; t->_current = [q copy]; [q release]; } } __atomic_store_n(&t->_expected, packed ? -1 : size, __ATOMIC_RELAXED);
  id d = [t->_session delegate]; if (t->_done || t->_download || ![d respondsToSelector:@selector(URLSession:dataTask:didReceiveResponse:completionHandler:)]) return YES;
  // The program may answer later and from any thread.
  dispatch_semaphore_t s = dispatch_semaphore_create(0); __block NSInteger choice = NSURLSessionResponseCancel;
  [t->_session _tell:^{ [d URLSession:t->_session dataTask:(NSURLSessionDataTask *)t didReceiveResponse:r completionHandler:^(NSURLSessionResponseDisposition x) { choice = x; dispatch_semaphore_signal(s); }]; } wait:NO];
  while (dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 10))) if (cancelled(t)) return NO; // The semaphore stays, the program may still use it.
  dispatch_release(s); if (choice == NSURLSessionResponseAllow) return YES; __atomic_store_n(&t->_cancelled, YES, __ATOMIC_RELEASE); return NO;
}
struct run { NSURLSessionTask *task; CURL *handle; };
static size_t body(char *p, size_t s, size_t n, void *to) { @autoreleasepool {
  struct run *x = to; NSURLSessionTask *t = x->task; size_t k = s * n; if (!k) return 0; if (!answer(t, x->handle)) return 0; __atomic_fetch_add(&t->_got, k, __ATOMIC_RELAXED); id d = [t->_session delegate];
  if (t->_download) {
    for (size_t at = 0; at < k;) { ssize_t w = write(t->_file, p + at, k - at); if (w <= 0) return 0; at += (size_t)w; }
    if (!t->_done && [d respondsToSelector:@selector(URLSession:downloadTask:didWriteData:totalBytesWritten:totalBytesExpectedToWrite:)]) { int64_t got = t->_got, all = t->_expected; [t->_session _tell:^{ [d URLSession:t->_session downloadTask:(NSURLSessionDownloadTask *)t didWriteData:(int64_t)k totalBytesWritten:got totalBytesExpectedToWrite:all]; } wait:YES]; }
  } else if (t->_done) [t->_data appendBytes:p length:k];
  else if ([d respondsToSelector:@selector(URLSession:dataTask:didReceiveData:)]) { NSData *part = [NSData dataWithBytes:p length:k]; [t->_session _tell:^{ [d URLSession:t->_session dataTask:(NSURLSessionDataTask *)t didReceiveData:part]; } wait:YES]; }
  return k;
} }
static int watch(void *to, curl_off_t a, curl_off_t b, curl_off_t c, curl_off_t d) { NSURLSessionTask *t = to; while (!cancelled(t) && [t state] == NSURLSessionTaskStateSuspended) usleep(50000); return cancelled(t); }
static NSError *problem(NSURLSessionTask *t, CURLcode r, const char *text) {
  NSInteger c = NSURLErrorUnknown;
  if (cancelled(t)) c = NSURLErrorCancelled; else switch (r) {
    case CURLE_UNSUPPORTED_PROTOCOL: c = NSURLErrorUnsupportedURL; break; case CURLE_URL_MALFORMAT: c = NSURLErrorBadURL; break; case CURLE_COULDNT_RESOLVE_HOST: c = NSURLErrorCannotFindHost; break; case CURLE_COULDNT_CONNECT: c = NSURLErrorCannotConnectToHost; break;
    case CURLE_OPERATION_TIMEDOUT: c = NSURLErrorTimedOut; break; case CURLE_TOO_MANY_REDIRECTS: c = NSURLErrorHTTPTooManyRedirects; break; case CURLE_PEER_FAILED_VERIFICATION: c = NSURLErrorServerCertificateUntrusted; break; case CURLE_SSL_CONNECT_ERROR: case CURLE_SSL_CACERT_BADFILE: c = NSURLErrorSecureConnectionFailed; break;
    case CURLE_FILE_COULDNT_READ_FILE: c = NSURLErrorFileDoesNotExist; break; case CURLE_WRITE_ERROR: c = NSURLErrorCannotWriteToFile; break; case CURLE_WEIRD_SERVER_REPLY: c = NSURLErrorBadServerResponse; break; case CURLE_GOT_NOTHING: case CURLE_RECV_ERROR: case CURLE_SEND_ERROR: case CURLE_PARTIAL_FILE: c = NSURLErrorNetworkConnectionLost; break; default: break; }
  NSMutableDictionary *i = [NSMutableDictionary dictionaryWithObject:cancelled(t) ? @"cancelled" : [NSString stringWithUTF8String:text] ?: @"unknown error" forKey:NSLocalizedDescriptionKey]; NSURL *u = [t->_current URL]; if (u) { [i setObject:u forKey:NSURLErrorFailingURLErrorKey]; [i setObject:[u absoluteString] forKey:NSURLErrorFailingURLStringErrorKey]; }
  return [NSError errorWithDomain:NSURLErrorDomain code:c userInfo:i];
}
static void *run(void *a) { @autoreleasepool {
  NSURLSessionTask *t = a; NSURLSession *session = t->_session; NSURLRequest *q = t->_original; NSURLSessionConfiguration *set = [session configuration]; static pthread_once_t once = PTHREAD_ONCE_INIT; pthread_once(&once, load);
  char text[CURL_ERROR_SIZE] = "The network library is missing."; CURLcode r = CURLE_FAILED_INIT; t->_heads = [[NSMutableDictionary alloc] init]; t->_data = [[NSMutableData alloc] init]; CURL *h = curl.init && !cancelled(t) ? curl.init() : NULL;
  if (t->_download) { char name[1024]; snprintf(name, sizeof name, "%s/CFNetworkDownload_XXXXXX", [NSTemporaryDirectory() fileSystemRepresentation]); t->_file = mkstemp(name); if (t->_file >= 0) t->_place = [[NSString alloc] initWithUTF8String:name]; else { strcpy(text, "The file for the download cannot be created."); r = CURLE_WRITE_ERROR; } }
  if (h && (!t->_download || t->_file >= 0)) {
    struct run x = { t, h }; struct curl_slist *lines = NULL; text[0] = 0;
    curl.set(h, CURLOPT_ERRORBUFFER, text); curl.set(h, CURLOPT_URL, [[[q URL] absoluteString] UTF8String] ?: ""); curl.set(h, CURLOPT_PROTOCOLS_STR, "http,https,file"); curl.set(h, CURLOPT_REDIR_PROTOCOLS_STR, "http,https");
    curl.set(h, CURLOPT_FOLLOWLOCATION, 1L); curl.set(h, CURLOPT_MAXREDIRS, 20L); curl.set(h, CURLOPT_NOSIGNAL, 1L); curl.set(h, CURLOPT_ACCEPT_ENCODING, ""); curl.set(h, CURLOPT_COOKIEFILE, "");
    // Time without any data, as the program gives it, and time for everything.
    NSTimeInterval quiet = [q timeoutInterval]; if (quiet == 60 || quiet <= 0) quiet = [set timeoutIntervalForRequest]; long quiet_s = MAX(1L, (long)MIN(quiet, 1e6)); curl.set(h, CURLOPT_CONNECTTIMEOUT, quiet_s); curl.set(h, CURLOPT_LOW_SPEED_LIMIT, 1L); curl.set(h, CURLOPT_LOW_SPEED_TIME, quiet_s); curl.set(h, CURLOPT_TIMEOUT, MAX(1L, (long)MIN([set timeoutIntervalForResource], 1e8)));
    NSMutableURLRequest *all = [q mutableCopy]; for (NSString *k in [set HTTPAdditionalHeaders]) if (![q valueForHTTPHeaderField:k]) [all setValue:[[[set HTTPAdditionalHeaders] objectForKey:k] description] forHTTPHeaderField:k];
    if (![all valueForHTTPHeaderField:@"User-Agent"]) { NSBundle *b = [NSBundle mainBundle]; [all setValue:[NSString stringWithFormat:@"%@/%@", [b objectForInfoDictionaryKey:@"CFBundleName"] ?: [[NSProcessInfo processInfo] processName], [b objectForInfoDictionaryKey:@"CFBundleVersion"] ?: @"1"] forHTTPHeaderField:@"User-Agent"]; }
    NSDictionary *f = [all allHTTPHeaderFields]; for (NSString *k in f) { NSString *v = [f objectForKey:k]; lines = curl.append(lines, [[v length] ? [NSString stringWithFormat:@"%@: %@", k, v] : [k stringByAppendingString:@";"] UTF8String]); } [all release]; curl.set(h, CURLOPT_HTTPHEADER, lines);
    NSData *send = [q HTTPBody]; NSString *m = [q HTTPMethod]; if (send) { curl.set(h, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)[send length]); curl.set(h, CURLOPT_POSTFIELDS, [send length] ? [send bytes] : ""); }
    if ([m isEqualToString:@"HEAD"]) curl.set(h, CURLOPT_NOBODY, 1L); else if ([m isEqualToString:@"POST"]) { if (!send) { curl.set(h, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)0); curl.set(h, CURLOPT_POSTFIELDS, ""); } } else if (send || ![m isEqualToString:@"GET"]) curl.set(h, CURLOPT_CUSTOMREQUEST, [m UTF8String]);
    curl.set(h, CURLOPT_HEADERFUNCTION, head); curl.set(h, CURLOPT_HEADERDATA, t); curl.set(h, CURLOPT_WRITEFUNCTION, body); curl.set(h, CURLOPT_WRITEDATA, &x); curl.set(h, CURLOPT_NOPROGRESS, 0L); curl.set(h, CURLOPT_XFERINFOFUNCTION, watch); curl.set(h, CURLOPT_XFERINFODATA, t);
    r = curl.perform(h); if (r == CURLE_OK && !answer(t, h)) r = CURLE_ABORTED_BY_CALLBACK; if (r != CURLE_OK && !text[0]) strcpy(text, "The connection failed."); if (lines) curl.drop(lines);
  }
  if (h) curl.cleanup(h); if (t->_file >= 0) { close(t->_file); t->_file = -1; }
  NSError *e = r == CURLE_OK && !cancelled(t) ? nil : problem(t, r, text); @synchronized(t) { t->_error = [e retain]; __atomic_store_n(&t->_state, NSURLSessionTaskStateCompleted, __ATOMIC_RELEASE); }
  id d = [session delegate]; NSURL *u = t->_place ? [NSURL fileURLWithPath:t->_place] : nil;
  [session _tell:^{
    if (t->_done) t->_done(e ? nil : t->_download ? (id)u : (id)t->_data, t->_response, e);
    else { if (t->_download && !e && [d respondsToSelector:@selector(URLSession:downloadTask:didFinishDownloadingToURL:)]) [d URLSession:session downloadTask:(NSURLSessionDownloadTask *)t didFinishDownloadingToURL:u]; if ([d respondsToSelector:@selector(URLSession:task:didCompleteWithError:)]) [d URLSession:session task:t didCompleteWithError:e]; }
    // The program has moved the file if it wants to keep it.
    if (t->_place) unlink([t->_place fileSystemRepresentation]); [t->_done release]; t->_done = nil; [session _ended:t];
  } wait:NO];
  [t release];
} return NULL; }
@end
@implementation NSURLSessionDataTask @end
@implementation NSURLSessionDownloadTask @end
