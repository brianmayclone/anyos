// NSURLSession and small services of Foundation. The argument is the port of
// tests/mxe/network.py on this computer; without it nothing is loaded.
#import <Foundation/Foundation.h>
#import <SystemConfiguration/SystemConfiguration.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

@interface Watcher : NSObject <NSURLSessionDataDelegate, NSURLSessionDownloadDelegate> { @public NSMutableString *log; NSMutableData *data; NSURLSessionResponseDisposition choice; BOOL ended; NSError *error; NSUInteger size; int64_t written; }
@end
@implementation Watcher
- (instancetype)init { if ((self = [super init])) { log = [NSMutableString new]; data = [NSMutableData new]; choice = NSURLSessionResponseAllow; } return self; }
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveResponse:(NSURLResponse *)r completionHandler:(void (^)(NSURLSessionResponseDisposition))c { [log appendFormat:@"r%ld ", (long)((NSHTTPURLResponse *)r).statusCode]; NSURLSessionResponseDisposition d = choice; dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_MSEC * 20), dispatch_get_global_queue(0, 0), ^{ c(d); }); }
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveData:(NSData *)d { [data appendData:d]; }
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didWriteData:(int64_t)n totalBytesWritten:(int64_t)w totalBytesExpectedToWrite:(int64_t)e { written = w; }
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didFinishDownloadingToURL:(NSURL *)u { size = [NSData dataWithContentsOfURL:u].length; [log appendString:@"file "]; }
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)t didCompleteWithError:(NSError *)e { error = e; [log appendString:@"end "]; }
- (void)URLSession:(NSURLSession *)s didBecomeInvalidWithError:(NSError *)e { [log appendString:@"closed"]; ended = YES; }
@end

@interface Old : NSObject <NSURLConnectionDataDelegate> { @public NSMutableString *log; NSMutableData *data; NSError *error; NSThread *thread; }
@end
@implementation Old
- (instancetype)init { if ((self = [super init])) { log = [NSMutableString new]; data = [NSMutableData new]; } return self; }
- (void)connection:(NSURLConnection *)c didReceiveResponse:(NSURLResponse *)r { thread = NSThread.currentThread; [log appendFormat:@"r%ld ", (long)((NSHTTPURLResponse *)r).statusCode]; }
- (void)connection:(NSURLConnection *)c didReceiveData:(NSData *)d { [data appendData:d]; }
- (void)connectionDidFinishLoading:(NSURLConnection *)c { [log appendString:@"end"]; }
- (void)connection:(NSURLConnection *)c didFailWithError:(NSError *)e { error = e; [log appendString:@"error"]; }
@end

static BOOL until(BOOL (^b)(void)) { for (int i = 0; i < 1000 && !b(); i++) [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]]; return b(); }
static NSData *load(NSURLRequest *q, NSHTTPURLResponse **r, NSError **e) {
  __block NSData *got; __block NSURLResponse *answer; __block NSError *problem; __block BOOL done = NO;
  [[NSURLSession.sharedSession dataTaskWithRequest:q completionHandler:^(NSData *d, NSURLResponse *a, NSError *x) { got = d; answer = a; problem = x; __atomic_store_n(&done, YES, __ATOMIC_RELEASE); }] resume];
  CHECK(until(^{ return __atomic_load_n(&done, __ATOMIC_ACQUIRE); })); if (r) *r = (NSHTTPURLResponse *)answer; if (e) *e = problem; return got;
}

static int retained, released, changes;
static const void *storeRetain(const void *info) { if (info == &changes) retained++; return info; }
static void storeRelease(const void *info) { if (info == &changes) released++; }
static void storeChanged(SCDynamicStoreRef store, CFArrayRef keys, void *info) { changes++; }

static void dynamicStore(void) {
  CFStringRef name = CFSTR("MXE network"), key = CFSTR("State:/MXE/Missing");
  SCDynamicStoreRef plain = SCDynamicStoreCreate(NULL, name, NULL, NULL);
  CHECK(plain && !SCDynamicStoreCopyValue(plain, key));
  if (plain) CFRelease(plain);
  SCDynamicStoreContext context = {.info = &changes, .retain = storeRetain, .release = storeRelease};
  NSDictionary *options = @{(__bridge NSString *)kSCDynamicStoreUseSessionKeys: @YES};
  SCDynamicStoreRef store = SCDynamicStoreCreateWithOptions(NULL, name, (__bridge CFDictionaryRef)options, storeChanged, &context);
  CHECK(store && retained == 1 && !released);
  CHECK(store && !SCDynamicStoreCopyValue(store, key));
  CHECK(store && SCDynamicStoreSetNotificationKeys(store, (__bridge CFArrayRef)@[(__bridge NSString *)key], NULL));
  CFRunLoopSourceRef source = store ? SCDynamicStoreCreateRunLoopSource(NULL, store, 0) : NULL;
  if (store) CFRelease(store);
  CHECK(source && !released);
  if (source) { CFRunLoopSourceInvalidate(source); CFRelease(source); }
  CHECK(retained == 1 && released == 1 && !changes);
}

static void services(void) {
  dynamicStore();
  NSURLRequest *q = [NSURLRequest requestWithURL:[NSURL URLWithString:@"http://a/b"]]; CHECK([q.HTTPMethod isEqual:@"GET"] && q.timeoutInterval == 60); NSMutableURLRequest *m = [q mutableCopy]; CHECK([m isEqual:q]);
  [m setValue:@"1\r\nEvil: 2" forHTTPHeaderField:@"X-A"]; CHECK([[m valueForHTTPHeaderField:@"x-a"] rangeOfString:@"\n"].location == NSNotFound); [m addValue:@"3" forHTTPHeaderField:@"x-a"]; CHECK(m.allHTTPHeaderFields.count == 1 && q.allHTTPHeaderFields.count == 0); m.HTTPMethod = @"POST"; CHECK(![m isEqual:q] && [[m copy] isEqual:m]);
  NSHTTPURLResponse *r = [[NSHTTPURLResponse alloc] initWithURL:q.URL statusCode:200 HTTPVersion:@"HTTP/1.1" headerFields:@{@"content-type": @"Text/HTML; charset=\"UTF-8\"", @"Content-Length": @"12", @"Content-Disposition": @"attachment; filename=\"../../.ssh/evil\""}];
  CHECK([r.MIMEType isEqual:@"text/html"] && [r.textEncodingName isEqual:@"utf-8"] && r.expectedContentLength == 12); CHECK([r.suggestedFilename isEqual:@"evil"]); CHECK([[[[NSURLResponse alloc] initWithURL:q.URL MIMEType:nil expectedContentLength:-1 textEncodingName:nil] suggestedFilename] isEqual:@"b"]);
  NSValueTransformer *t = [NSValueTransformer valueTransformerForName:NSNegateBooleanTransformerName]; CHECK([[t transformedValue:@YES] isEqual:@NO] && [[t reverseTransformedValue:@NO] isEqual:@YES]); CHECK([[[NSValueTransformer valueTransformerForName:NSIsNilTransformerName] transformedValue:nil] boolValue] && [[[NSValueTransformer valueTransformerForName:NSIsNotNilTransformerName] transformedValue:@1] boolValue]); CHECK(![NSValueTransformer valueTransformerForName:@"NSObject"]);
  __block int seen = 0; id o = [NSNotificationCenter.defaultCenter addObserverForName:@"N" object:nil queue:nil usingBlock:^(NSNotification *n) { seen++; }]; NSNotification *n = [NSNotification notificationWithName:@"N" object:nil]; NSNotificationQueue *nq = NSNotificationQueue.defaultQueue;
  [nq enqueueNotification:n postingStyle:NSPostASAP]; [nq enqueueNotification:n postingStyle:NSPostWhenIdle]; CHECK(seen == 0); until(^{ return (BOOL)(seen > 0); }); [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]]; CHECK(seen == 1); [nq enqueueNotification:n postingStyle:NSPostNow]; CHECK(seen == 2); [NSNotificationCenter.defaultCenter removeObserver:o];
  NSHost *h = NSHost.currentHost; CHECK(h.name.length > 0 && [h.addresses containsObject:@"127.0.0.1"]);
  NSString *s = @"See https://a.org/x_(y), or www.b.de. Mail me@c.org! magnet:?xt=urn:btih:12"; NSArray<NSTextCheckingResult *> *l = [[NSDataDetector dataDetectorWithTypes:NSTextCheckingTypeLink error:NULL] matchesInString:s options:0 range:NSMakeRange(0, s.length)];
  CHECK(l.count == 4); if (l.count == 4) { CHECK([l[0].URL.absoluteString isEqual:@"https://a.org/x_(y)"]); CHECK([l[1].URL.absoluteString isEqual:@"http://www.b.de"] && [[s substringWithRange:l[1].range] isEqual:@"www.b.de"]); CHECK([l[2].URL.absoluteString isEqual:@"mailto:me@c.org"]); CHECK([l[3].URL.scheme isEqual:@"magnet"]); }
}

static void sessions(int port) {
  NSString *base = [NSString stringWithFormat:@"http://127.0.0.1:%d", port]; NSURL *(^at)(NSString *) = ^(NSString *p) { return [NSURL URLWithString:[base stringByAppendingString:p]]; }; NSHTTPURLResponse *r; NSError *e;
  NSData *d = load([NSURLRequest requestWithURL:at(@"/hello")], &r, &e); CHECK(!e && r.statusCode == 200 && [d isEqual:[@"hello" dataUsingEncoding:NSUTF8StringEncoding]] && r.expectedContentLength == 5 && [r.MIMEType isEqual:@"text/plain"]);
  d = load([NSURLRequest requestWithURL:at(@"/move")], &r, &e); CHECK(!e && [r.URL.path isEqual:@"/hello"] && d.length == 5); d = load([NSURLRequest requestWithURL:at(@"/none")], &r, &e); CHECK(!e && r.statusCode == 404);
  load([NSURLRequest requestWithURL:at(@"/loop")], &r, &e); CHECK(e.code == NSURLErrorHTTPTooManyRedirects); d = load([NSURLRequest requestWithURL:at(@"/file")], &r, &e); CHECK(!d && e.code == NSURLErrorUnsupportedURL); // From a server never to a file.
  NSMutableURLRequest *q = [NSMutableURLRequest requestWithURL:at(@"/echo")]; q.HTTPMethod = @"POST"; q.HTTPBody = [@"a=b" dataUsingEncoding:NSUTF8StringEncoding]; [q setValue:@"yes" forHTTPHeaderField:@"X-Test"]; d = load(q, &r, &e); CHECK([[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] isEqual:@"POST yes a=b"]);
  d = load([NSURLRequest requestWithURL:at(@"/zip")], &r, &e); CHECK(!e && d.length == 100000); load([NSURLRequest requestWithURL:[NSURL URLWithString:@"http://127.0.0.1:1/"]], &r, &e); CHECK(!r && e.code == NSURLErrorCannotConnectToHost && [e.domain isEqual:NSURLErrorDomain] && e.localizedDescription.length);
  load([NSURLRequest requestWithURL:at(@"/slow") cachePolicy:0 timeoutInterval:1], &r, &e); CHECK(e.code == NSURLErrorTimedOut); load([NSURLRequest requestWithURL:[NSURL URLWithString:[NSString stringWithFormat:@"https://127.0.0.1:%d/", port + 1]]], &r, &e); CHECK(!r && e.code == NSURLErrorServerCertificateUntrusted);

  Watcher *w = [Watcher new]; NSURLSession *s = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.defaultSessionConfiguration delegate:w delegateQueue:NSOperationQueue.mainQueue]; NSURLSessionTask *t = [s dataTaskWithURL:at(@"/big")]; CHECK(t.state == NSURLSessionTaskStateSuspended); [t resume]; [s finishTasksAndInvalidate];
  CHECK(until(^{ return w->ended; })); CHECK([w->log isEqual:@"r200 end closed"] && w->data.length == 3000000 && !w->error); CHECK(t.countOfBytesReceived == 3000000 && t.state == NSURLSessionTaskStateCompleted);
  w = [Watcher new]; s = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.defaultSessionConfiguration delegate:w delegateQueue:nil]; [[s downloadTaskWithURL:at(@"/big")] resume]; [s finishTasksAndInvalidate]; CHECK(until(^{ return w->ended; })); CHECK([w->log isEqual:@"file end closed"] && w->size == 3000000 && w->written == 3000000);
  w = [Watcher new]; w->choice = NSURLSessionResponseCancel; s = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.defaultSessionConfiguration delegate:w delegateQueue:nil]; [[s dataTaskWithURL:at(@"/big")] resume]; [s finishTasksAndInvalidate]; CHECK(until(^{ return w->ended; })); CHECK(w->error.code == NSURLErrorCancelled && !w->data.length);
  w = [Watcher new]; s = [NSURLSession sessionWithConfiguration:NSURLSessionConfiguration.defaultSessionConfiguration delegate:w delegateQueue:nil]; [[s dataTaskWithURL:at(@"/slow")] resume]; [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]]; [s invalidateAndCancel]; CHECK(until(^{ return w->ended; })); CHECK(w->error.code == NSURLErrorCancelled);
  __block int left = 40; for (int i = 0; i < 40; i++) [[NSURLSession.sharedSession dataTaskWithURL:at(@"/hello") completionHandler:^(NSData *x, NSURLResponse *y, NSError *z) { if (x.length == 5) __atomic_fetch_sub(&left, 1, __ATOMIC_RELAXED); }] resume]; CHECK(until(^{ return (BOOL)(__atomic_load_n(&left, __ATOMIC_RELAXED) == 0); }));
  BOOL refused = NO; @try { [s dataTaskWithURL:at(@"/hello")]; } @catch (NSException *x) { refused = YES; } CHECK(refused);
}

// The interface before NSURLSession.
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static void connections(int port) {
  NSURLRequest *(^at)(NSString *) = ^(NSString *p) { return [NSURLRequest requestWithURL:[NSURL URLWithString:[NSString stringWithFormat:@"http://127.0.0.1:%d%@", port, p]]]; };
  NSURLResponse *r = nil; NSError *e = nil; NSData *d = [NSURLConnection sendSynchronousRequest:at(@"/hello") returningResponse:&r error:&e]; CHECK(d.length == 5 && ((NSHTTPURLResponse *)r).statusCode == 200 && !e);
  d = [NSURLConnection sendSynchronousRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"http://127.0.0.1:1/"]] returningResponse:&r error:&e]; CHECK(!d && !r && e.code == NSURLErrorCannotConnectToHost);
  CHECK([NSURLConnection canHandleRequest:at(@"/hello")] && ![NSURLConnection canHandleRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"mailto:a@b.c"]]]);
  Old *o = [Old new]; NSURLConnection *c = [NSURLConnection connectionWithRequest:at(@"/big") delegate:o]; CHECK(c && !o->log.length); CHECK(until(^{ return [o->log hasSuffix:@"end"]; })); CHECK([o->log isEqual:@"r200 end"] && o->data.length == 3000000 && o->thread == NSThread.currentThread);
  o = [Old new]; CHECK([NSURLConnection connectionWithRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"http://127.0.0.1:1/"]] delegate:o] && until(^{ return (BOOL)(o->log.length > 0); })); CHECK([o->log isEqual:@"error"] && o->error.code == NSURLErrorCannotConnectToHost);
  o = [Old new]; c = [[NSURLConnection alloc] initWithRequest:at(@"/hello") delegate:o startImmediately:NO]; c.delegateQueue = [NSOperationQueue new]; [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]]; CHECK(!o->log.length); [c start]; for (int i = 0; i < 500 && ![o->log hasSuffix:@"end"]; i++) usleep(10000); CHECK([o->log isEqual:@"r200 end"] && o->thread != NSThread.currentThread);
  o = [Old new]; c = [NSURLConnection connectionWithRequest:at(@"/hello") delegate:o]; [c cancel]; [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.3]]; CHECK(!o->log.length);
  __block NSData *got = nil; [NSURLConnection sendAsynchronousRequest:at(@"/hello") queue:NSOperationQueue.mainQueue completionHandler:^(NSURLResponse *a, NSData *x, NSError *y) { got = x; }]; CHECK(until(^{ return (BOOL)(got != nil); }) && got.length == 5);
}

// A system call returns two registers. Chromium wants the second one to be empty after `send`.
#include <sys/socket.h>
static void registers(void) {
  typedef struct { long first, second; } Pair; int s[2]; char text[8] = "abcdefg", got[8]; struct iovec v = {text, 8}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1}; CHECK(!socketpair(AF_UNIX, SOCK_STREAM, 0, s));
  Pair p = ((Pair (*)(int, const void *, size_t, int))send)(s[0], text, 8, 0); CHECK(p.first == 8 && p.second == 0);
  p = ((Pair (*)(int, void *, size_t, int))recv)(s[1], got, 8, 0); CHECK(p.first == 8 && p.second == 0 && !memcmp(text, got, 8));
  p = ((Pair (*)(int, const struct msghdr *, int))sendmsg)(s[0], &m, 0); CHECK(p.first == 8 && p.second == 0); v.iov_base = got; p = ((Pair (*)(int, struct msghdr *, int))recvmsg)(s[1], &m, 0); CHECK(p.first == 8 && p.second == 0);
  close(s[0]); close(s[1]);
}

// Nothing announces services in the network. A search has to say so and leave the program alone after that.
@interface Seeker : NSObject <NSNetServiceBrowserDelegate> { @public NSMutableString *log; } @end
@implementation Seeker
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didNotSearch:(NSDictionary *)e { [log appendString:e[NSNetServicesErrorCode] ? @"no " : @"? "]; }
- (void)netServiceBrowserDidStopSearch:(NSNetServiceBrowser *)b { [log appendString:@"stop "]; }
@end
static void browser(void) {
  Seeker *k = [Seeker new]; k->log = [NSMutableString new]; NSNetServiceBrowser *b = [[NSNetServiceBrowser alloc] init]; CHECK(b != nil); b.delegate = k;
  [b searchForServicesOfType:@"_smb._tcp." inDomain:@"local."]; CHECK(k->log.length == 0); [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]]; CHECK([k->log isEqual:@"no "]);
  [b searchForServicesOfType:@"_smb._tcp." inDomain:@"local."]; [b stop]; [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]]; CHECK([k->log isEqual:@"no stop "]);
}

int main(int argc, char **argv) { @autoreleasepool { services(); browser(); registers(); if (argc > 1) { sessions(atoi(argv[1])); connections(atoi(argv[1])); } printf("network: %d checks, %d failures\n", checks, failures); return failures != 0; } }
