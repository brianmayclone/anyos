// Services in processes of their own. The test makes an application with a
// service from copies of itself: started as it is it builds them, in the
// application it asks, and in the service it answers.
#import <Foundation/Foundation.h>
#include <signal.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; printf("FAIL %d: %s\n", __LINE__, #__VA_ARGS__); } } while (0)
#define SERVICE @"org.example.mxe.service"

typedef struct { float part; unsigned long long state; } Progress;
typedef struct { double a, b, c, d, e; } Large;
@protocol Listener <NSObject>
- (void)progress:(Progress)p of:(NSString *)name;
@end
@protocol Counter <NSObject>
- (void)add:(int)n reply:(void (^)(int sum))b;
@end
@protocol Work <NSObject>
- (void)join:(NSArray<NSString *> *)parts with:(NSString *)s reply:(void (^)(NSString *text, NSError *e))b;
- (void)numbers:(int8_t)a b:(double)b c:(Large)c d:(BOOL)d reply:(void (^)(Progress p, double sum, Large back))r;
- (void)work:(int)steps reply:(void (^)(void))b;
- (void)read:(NSFileHandle *)file reply:(void (^)(NSData *d))b;
- (void)counter:(void (^)(id<Counter> c))b;
- (void)forget:(void (^)(int n))b;
- (void)load:(NSURLRequest *)q reply:(void (^)(NSURLResponse *r))b;
- (void)process:(void (^)(int mine, int other))b;
- (void)hold:(void (^)(int n))b;
- (void)listener:(void (^)(NSXPCListenerEndpoint *e))b;
- (void)end;
@end

static NSXPCInterface *work_interface(void) {
  NSXPCInterface *i = [NSXPCInterface interfaceWithProtocol:@protocol(Work)];
  [i setInterface:[NSXPCInterface interfaceWithProtocol:@protocol(Counter)] forSelector:@selector(counter:) argumentIndex:0 ofReply:YES];
  return i;
}

// ---- the service

@interface Sum : NSObject <Counter> { int _sum; }
@end
@implementation Sum
- (void)add:(int)n reply:(void (^)(int))b { b(_sum += n); }
@end

@interface Server : NSObject <Work, NSXPCListenerDelegate> { NSMutableArray *_held; NSXPCListener *_other; }
@end
@implementation Server
- (BOOL)listener:(NSXPCListener *)l shouldAcceptNewConnection:(NSXPCConnection *)c {
  c.exportedInterface = work_interface();
  c.exportedObject = self;
  c.remoteObjectInterface = [NSXPCInterface interfaceWithProtocol:@protocol(Listener)];
  [c resume];
  return YES;
}
- (void)join:(NSArray *)parts with:(NSString *)s reply:(void (^)(NSString *, NSError *))b {
  if (parts.count) b([parts componentsJoinedByString:s], nil);
  else b(nil, [NSError errorWithDomain:@"Join" code:7 userInfo:@{NSLocalizedDescriptionKey: @"nothing to join"}]);
}
- (void)numbers:(int8_t)a b:(double)b c:(Large)c d:(BOOL)d reply:(void (^)(Progress, double, Large))r {
  r((Progress){d ? .5f : 0, (unsigned long long)-a}, a + b + c.a + c.e, (Large){c.e, c.d, c.c, c.b, c.a});
}
- (void)work:(int)steps reply:(void (^)(void))b {
  id<Listener> l = NSXPCConnection.currentConnection.remoteObjectProxy;
  for (int i = 1; i <= steps; i++) [l progress:(Progress){(float)i / steps, (unsigned long long)i} of:@"work"];
  // The answer may come later and from somewhere else.
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20000000), dispatch_get_global_queue(0, 0), b);
}
- (void)read:(NSFileHandle *)file reply:(void (^)(NSData *))b { b([file readDataToEndOfFile]); }
- (void)counter:(void (^)(id<Counter>))b { b([Sum new]); }
- (void)forget:(void (^)(int))b { }
- (void)load:(NSURLRequest *)q reply:(void (^)(NSURLResponse *))b { b([[NSHTTPURLResponse alloc] initWithURL:q.URL statusCode:q.HTTPBody.length HTTPVersion:nil headerFields:@{@"Way": q.HTTPMethod, @"X": [q valueForHTTPHeaderField:@"X"]}]); }
- (void)process:(void (^)(int, int))b { b(getpid(), NSXPCConnection.currentConnection.processIdentifier); }
- (void)hold:(void (^)(int))b { if (!_held) _held = [NSMutableArray new]; [_held addObject:b]; }
- (void)listener:(void (^)(NSXPCListenerEndpoint *))b {
  _other = [NSXPCListener anonymousListener];
  _other.delegate = self;
  [_other resume];
  b(_other.endpoint);
}
- (void)end { raise(SIGKILL); }
@end

// ---- the application

@interface Watcher : NSObject <Listener> { @public NSMutableArray *_seen; }
@end
@implementation Watcher
- (void)progress:(Progress)p of:(NSString *)name { @synchronized (self) { if (!_seen) _seen = [NSMutableArray new]; [_seen addObject:[NSString stringWithFormat:@"%@ %.2f %llu", name, p.part, p.state]]; } }
@end
static BOOL heard(dispatch_semaphore_t s) { return !dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, 20000000000)); }

static void ask(void) {
  dispatch_semaphore_t bell = dispatch_semaphore_create(0), cut = dispatch_semaphore_create(0), over = dispatch_semaphore_create(0);
  NSXPCConnection *c = [[NSXPCConnection alloc] initWithServiceName:SERVICE];
  Watcher *w = [Watcher new];
  c.remoteObjectInterface = work_interface();
  c.exportedInterface = [NSXPCInterface interfaceWithProtocol:@protocol(Listener)];
  c.exportedObject = w;
  c.interruptionHandler = ^{ dispatch_semaphore_signal(cut); };
  c.invalidationHandler = ^{ dispatch_semaphore_signal(over); };
  [c resume];
  __block NSInteger code = 0;
  void (^failed)(NSError *) = ^(NSError *e) { code = [e.domain isEqual:NSCocoaErrorDomain] ? e.code : -1; dispatch_semaphore_signal(bell); };
  id<Work> far = [c remoteObjectProxyWithErrorHandler:failed];

  [far join:@[@"a", @"b", @"ü"] with:@"-" reply:^(NSString *s, NSError *e) { CHECK([s isEqual:@"a-b-ü"] && !e); dispatch_semaphore_signal(bell); }];
  CHECK(heard(bell));
  [far join:@[] with:@"-" reply:^(NSString *s, NSError *e) { CHECK(!s && e.code == 7 && [e.localizedDescription isEqual:@"nothing to join"]); dispatch_semaphore_signal(bell); }];
  CHECK(heard(bell));
  [far numbers:-3 b:.25 c:(Large){1, 2, 3, 4, 5} d:YES reply:^(Progress p, double sum, Large back) {
    CHECK(p.part == .5f && p.state == 3); CHECK(sum == 3.25); CHECK(back.a == 5 && back.c == 3 && back.e == 1); dispatch_semaphore_signal(bell);
  }];
  CHECK(heard(bell));

  [far work:4 reply:^{ dispatch_semaphore_signal(bell); }];
  CHECK(heard(bell));
  CHECK([w->_seen isEqual:@[@"work 0.25 1", @"work 0.50 2", @"work 0.75 3", @"work 1.00 4"]]);

  // A call that waits, also from the queue of the connection itself.
  __block int here = 0, there = 0;
  id<Work> waiting = [c synchronousRemoteObjectProxyWithErrorHandler:failed];
  [waiting process:^(int mine, int other) { there = mine; here = other; }];
  CHECK(there > 0 && there != getpid() && here == getpid() && c.processIdentifier == there);
  [far join:@[@"x"] with:@"" reply:^(NSString *s, NSError *e) {
    CHECK(NSXPCConnection.currentConnection == c); __block NSString *t = nil; [waiting join:@[s, @"y"] with:@"" reply:^(NSString *u, NSError *f) { t = u; }]; CHECK([t isEqual:@"xy"]); dispatch_semaphore_signal(bell);
  }];
  CHECK(heard(bell));

  // Large data, an open file, and an object that stays on the other side.
  NSString *big = [@"" stringByPaddingToLength:3000000 withString:@"0123456789" startingAtIndex:0];
  __block NSUInteger length = 0;
  [waiting join:@[big, big] with:@"" reply:^(NSString *s, NSError *e) { length = s.length; }];
  CHECK(length == 6000000);
  NSPipe *pipe = [NSPipe pipe];
  [pipe.fileHandleForWriting writeData:[@"through a pipe" dataUsingEncoding:NSUTF8StringEncoding]];
  [pipe.fileHandleForWriting closeFile];
  __block NSData *read = nil;
  [waiting read:pipe.fileHandleForReading reply:^(NSData *d) { read = d; }];
  CHECK([read isEqual:[@"through a pipe" dataUsingEncoding:NSUTF8StringEncoding]]);
  __block id<Counter> counter = nil;
  [waiting counter:^(id<Counter> k) { counter = k; }];
  CHECK(counter && [(id)counter conformsToProtocol:@protocol(Counter)]);
  __block int sum = 0;
  [counter add:3 reply:^(int n) { sum = n; }];
  [counter add:4 reply:^(int n) { sum = n; dispatch_semaphore_signal(bell); }];
  CHECK(heard(bell) && sum == 7);

  NSMutableURLRequest *q = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:@"http://example.org/a?b"]];
  q.HTTPMethod = @"PUT"; q.HTTPBody = [NSMutableData dataWithLength:201]; [q setValue:@"y" forHTTPHeaderField:@"X"];
  __block NSHTTPURLResponse *r = nil;
  [waiting load:q reply:^(NSURLResponse *x) { r = (id)x; }];
  CHECK([r isKindOfClass:[NSHTTPURLResponse class]] && r.statusCode == 201 && [r.URL isEqual:q.URL] && [r.allHeaderFields isEqual:@{@"Way": @"PUT", @"X": @"y"}]);
  BOOL thrown = NO; // what cannot travel
  @try { [far join:(id)@[[NSObject new]] with:@"" reply:^(NSString *s, NSError *e) { CHECK(!"an answer"); }]; } @catch (NSException *e) { thrown = YES; }
  CHECK(thrown);

  // Another way into the service.
  __block NSXPCListenerEndpoint *end = nil;
  [waiting listener:^(NSXPCListenerEndpoint *e) { end = e; }];
  CHECK(end);
  if (end) {
    NSXPCConnection *d = [[NSXPCConnection alloc] initWithListenerEndpoint:end];
    d.remoteObjectInterface = work_interface(); [d resume]; __block int also = 0;
    [[d synchronousRemoteObjectProxyWithErrorHandler:failed] process:^(int mine, int other) { also = mine; }];
    CHECK(also == there);
    [d invalidate];
  }

  // An answer that never comes.
  [far forget:^(int n) { CHECK(!"an answer"); }];
  CHECK(heard(bell) && code == NSXPCConnectionReplyInvalid);
  // The service dies while somebody waits, and the next message starts it again.
  [far hold:^(int n) { CHECK(!"an answer"); }];
  [far end];
  CHECK(heard(bell) && code == NSXPCConnectionInterrupted && heard(cut));
  int before = there;
  [waiting process:^(int mine, int other) { there = mine; }];
  CHECK(there > 0 && there != before);

  [far hold:^(int n) { CHECK(!"an answer"); }];
  [c invalidate];
  CHECK(heard(bell) && code == NSXPCConnectionInvalid && heard(over));
  code = 0;
  [far process:^(int mine, int other) { CHECK(!"an answer"); }];
  CHECK(heard(bell) && code == NSXPCConnectionInvalid);

  NSXPCConnection *none = [[NSXPCConnection alloc] initWithServiceName:@"org.example.none"];
  none.invalidationHandler = ^{ dispatch_semaphore_signal(over); };
  [none resume];
  CHECK(heard(over));
  // The service ends with the application, see below.
  printf("service %d\n", there);
}

// ---- both of them

static BOOL bundle(NSString *at, NSString *name, NSString *identifier, NSString *kind, NSString *self) {
  NSFileManager *m = NSFileManager.defaultManager; NSString *in = [at stringByAppendingPathComponent:@"Contents/MacOS"];
  NSString *program = [in stringByAppendingPathComponent:name];
  return [m createDirectoryAtPath:in withIntermediateDirectories:YES attributes:nil error:NULL] && [m copyItemAtPath:self toPath:program error:NULL] && !chmod(program.fileSystemRepresentation, 0755)
      && [@{@"CFBundleExecutable": name, @"CFBundleIdentifier": identifier, @"CFBundlePackageType": kind} writeToFile:[at stringByAppendingPathComponent:@"Contents/Info.plist"] atomically:YES];
}
int main(void) {
  setvbuf(stdout, NULL, _IOLBF, 0);
  @autoreleasepool {
    NSString *me = NSBundle.mainBundle.bundleIdentifier;
    if ([me isEqual:SERVICE]) { Server *s = [Server new]; NSXPCListener.serviceListener.delegate = s; [NSXPCListener.serviceListener resume]; return 1; }
    if ([me isEqual:@"org.example.mxe.app"]) { ask(); printf("%d of %d\n", failures, checks); return 0; }
    NSString *place = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"mxe-xpc-%d", getpid()]], *app = [place stringByAppendingPathComponent:@"Test.app"], *self = NSBundle.mainBundle.executablePath;
    CHECK(bundle(app, @"Test", @"org.example.mxe.app", @"APPL", self));
    CHECK(bundle([app stringByAppendingPathComponent:@"Contents/XPCServices/Far.xpc"], @"Far", SERVICE, @"XPC!", self));
    NSTask *t = [NSTask new]; NSPipe *out = [NSPipe pipe];
    t.launchPath = [app stringByAppendingPathComponent:@"Contents/MacOS/Test"]; t.standardOutput = out; [t launch];
    NSString *text = [[NSString alloc] initWithData:[out.fileHandleForReading readDataToEndOfFile] encoding:NSUTF8StringEncoding]; [t waitUntilExit];
    int bad = 1, all = 0, service = 0;
    for (NSString *l in [text componentsSeparatedByString:@"\n"]) if (sscanf(l.UTF8String, "%d of %d", &bad, &all) != 2 && sscanf(l.UTF8String, "service %d", &service) != 1 && l.length) printf("%s\n", l.UTF8String);
    CHECK(t.terminationStatus == 0 && all); checks += all; failures += bad;
    BOOL gone = NO; for (int i = 0; i < 100 && service && !(gone = kill(service, 0) != 0); i++) usleep(50000);
    CHECK(gone);
    [NSFileManager.defaultManager removeItemAtPath:place error:NULL];
  }
  printf("xpc: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
