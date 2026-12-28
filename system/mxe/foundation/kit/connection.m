// NSURLConnection, the interface before NSURLSession. A session does the work,
// this class brings its messages to the run loop or the queue that the program
// chose. Redirections are followed by the session without asking.
#import "../private.h"
#import <Foundation/NSURLConnection.h>

@interface NSURLConnection (MXE) <NSURLSessionDataDelegate>
@end

@implementation NSURLConnection
+ (BOOL)canHandleRequest:(NSURLRequest *)r {
  NSString *scheme = [[[r URL] scheme] lowercaseString];
  return [@[@"http", @"https", @"file"] containsObject:scheme ?: @""];
}

+ (NSData *)sendSynchronousRequest:(NSURLRequest *)r returningResponse:(NSURLResponse **)answer error:(NSError **)error {
  // A session of its own, for the program may block the queue of the shared one.
  NSURLSession *session = [NSURLSession sessionWithConfiguration:[NSURLSessionConfiguration defaultSessionConfiguration]];
  __block NSData *data = nil;
  __block NSURLResponse *response = nil;
  __block NSError *problem = nil;
  dispatch_semaphore_t done = dispatch_semaphore_create(0);
  [[session dataTaskWithRequest:r completionHandler:^(NSData *d, NSURLResponse *a, NSError *e) {
    data = [d retain];
    response = [a retain];
    problem = [e retain];
    dispatch_semaphore_signal(done);
  }] resume];
  dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
  dispatch_release(done);
  [session finishTasksAndInvalidate];
  [data autorelease];
  [response autorelease];
  [problem autorelease];
  if (answer) *answer = response;
  if (error) *error = problem;
  return problem ? nil : data ?: [NSData data];
}

+ (void)sendAsynchronousRequest:(NSURLRequest *)r queue:(NSOperationQueue *)queue completionHandler:(void (^)(NSURLResponse *, NSData *, NSError *))c {
  c = [[c copy] autorelease];
  [queue retain];
  [[[NSURLSession sharedSession] dataTaskWithRequest:r completionHandler:^(NSData *d, NSURLResponse *a, NSError *e) {
    [queue ?: [NSOperationQueue mainQueue] addOperationWithBlock:^{ if (c) c(a, e ? nil : d, e); }];
    [queue release];
  }] resume];
}

+ (NSURLConnection *)connectionWithRequest:(NSURLRequest *)r delegate:(id)d { return [[[self alloc] initWithRequest:r delegate:d] autorelease]; }
- (id)initWithRequest:(NSURLRequest *)r delegate:(id)d { return [self initWithRequest:r delegate:d startImmediately:YES]; }
- (id)initWithRequest:(NSURLRequest *)r delegate:(id)d startImmediately:(BOOL)now {
  if (!(self = [super init])) return nil;
  _request = [r copy];
  _delegate = [d retain]; // until the end, as documented
  _places = [[NSMutableArray alloc] init];
  if (now) [self start];
  return self;
}
- (void)dealloc {
  [_request release];
  [_session release];
  [_task release];
  [_delegate release];
  [_queue release];
  [_places release];
  [super dealloc];
}

- (NSURLRequest *)originalRequest { return _request; }
- (NSURLRequest *)currentRequest { return [_task currentRequest] ?: _request; }

- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m {
  if (!l || !m) return;
  @synchronized (self) { [_places addObject:@[l, m]]; }
}
- (void)unscheduleFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m {
  if (!l || !m) return;
  @synchronized (self) { [_places removeObject:@[l, m]]; }
}
- (void)setDelegateQueue:(NSOperationQueue *)q {
  @synchronized (self) {
    if (q == _queue) return;
    [_queue release];
    _queue = [q retain];
  }
}

- (void)start {
  @synchronized (self) {
    if (_started) return;
    _started = YES;
    if (!_queue && ![_places count]) [self scheduleInRunLoop:[NSRunLoop currentRunLoop] forMode:NSDefaultRunLoopMode];
    // The session keeps this object until it is closed.
    _session = [[NSURLSession sessionWithConfiguration:[NSURLSessionConfiguration defaultSessionConfiguration] delegate:self delegateQueue:nil] retain];
    _task = [[_session dataTaskWithRequest:_request] retain];
    [_task resume];
    [_session finishTasksAndInvalidate];
  }
}

/// After this the program hears nothing more.
- (void)_finish {
  id d;
  @synchronized (self) {
    _over = YES;
    d = _delegate;
    _delegate = nil;
  }
  [d release];
}
- (void)cancel {
  [self _finish];
  [_task cancel];
}

/// Calls the program on its run loop or queue, one message after the other.
- (void)_tell:(SEL)message with:(id)thing last:(BOOL)last {
  void (^call)(void) = ^{
    id d;
    @synchronized (self) { d = _over ? nil : [[_delegate retain] autorelease]; }
    if ([d respondsToSelector:message]) {
      if (thing) ((void (*)(id, SEL, id, id))[d methodForSelector:message])(d, message, self, thing);
      else ((void (*)(id, SEL, id))[d methodForSelector:message])(d, message, self);
    }
    if (last) [self _finish];
  };
  NSOperationQueue *queue;
  NSArray *places;
  @synchronized (self) {
    queue = [[_queue retain] autorelease];
    places = [[_places copy] autorelease];
  }
  if (queue || ![places count]) {
    [queue ?: [NSOperationQueue mainQueue] addOperationWithBlock:call];
    return;
  }
  NSRunLoop *loop = [[places objectAtIndex:0] objectAtIndex:0];
  NSMutableArray *modes = [NSMutableArray array];
  for (NSArray *p in places) if ([p objectAtIndex:0] == loop) [modes addObject:[p objectAtIndex:1]];
  CFRunLoopPerformBlock([loop getCFRunLoop], (CFTypeRef)modes, call);
  CFRunLoopWakeUp([loop getCFRunLoop]);
}

- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveResponse:(NSURLResponse *)r completionHandler:(void (^)(NSURLSessionResponseDisposition))c {
  [self _tell:@selector(connection:didReceiveResponse:) with:r last:NO];
  c(NSURLSessionResponseAllow);
}
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveData:(NSData *)d { [self _tell:@selector(connection:didReceiveData:) with:d last:NO]; }
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)t didCompleteWithError:(NSError *)e {
  [self _tell:e ? @selector(connection:didFailWithError:) : @selector(connectionDidFinishLoading:) with:e last:YES];
}
@end
