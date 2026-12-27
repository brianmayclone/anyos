// Frameworks that programs ask first and that have little behind them: services in
// other processes, connections of Network, the player for sound files.
#import <Foundation/Foundation.h>
#include <arpa/inet.h>
#include <dlfcn.h>
#include <sys/socket.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; printf("FAIL %d: %s\n", __LINE__, #__VA_ARGS__); } } while (0)
#define SYSTEM "/System/Library/Frameworks/"
@protocol Far <NSObject>
- (void)fetch:(NSString *)s reply:(void (^)(NSString *))b;
@end
@interface NSObject (Later)
+ (id)interfaceWithProtocol:(Protocol *)p; - (id)initWithServiceName:(NSString *)n; - (void)setRemoteObjectInterface:(id)i; - (void)setInvalidationHandler:(void (^)(void))b; - (void)resume; - (id)remoteObjectProxyWithErrorHandler:(void (^)(NSError *))b;
- (id)initWithData:(NSData *)d error:(NSError **)e; - (BOOL)play; - (NSTimeInterval)duration; - (BOOL)isPlaying; - (void)stop; + (id)mainAppService; - (NSInteger)status; - (BOOL)registerAndReturnError:(NSError **)e;
@end
static BOOL heard(dispatch_semaphore_t s) { return !dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, 5000000000)); }

static void away(void) {
  dispatch_semaphore_t ended = dispatch_semaphore_create(0), failed = dispatch_semaphore_create(0); __block NSInteger code = 0;
  NSObject *c = [[NSClassFromString(@"NSXPCConnection") alloc] initWithServiceName:@"org.example.far"]; [c setRemoteObjectInterface:[NSClassFromString(@"NSXPCInterface") interfaceWithProtocol:@protocol(Far)]]; [c setInvalidationHandler:^{ dispatch_semaphore_signal(ended); }]; [c resume];
  id<Far> far = [c remoteObjectProxyWithErrorHandler:^(NSError *e) { code = e.code; dispatch_semaphore_signal(failed); }]; [far fetch:@"x" reply:^(NSString *s) { CHECK(!"an answer"); }];
  CHECK(heard(ended)); CHECK(heard(failed) && code == 4099);
}
static int last(int port, int wanted) {
  void *n = dlopen(SYSTEM "Network.framework/Network", RTLD_NOW); CHECK(n); if (!n) return -1; void *plain = *(void **)dlsym(n, "_nw_parameters_configure_protocol_disable"), *usual = *(void **)dlsym(n, "_nw_parameters_configure_protocol_default_configuration"); CHECK(plain && usual);
#define F(type, name, ...) ((type (*)(__VA_ARGS__))dlsym(n, #name))
  void *e = F(void *, nw_endpoint_create_host, const char *, const char *)("127.0.0.1", [NSString stringWithFormat:@"%d", port].UTF8String), *p = F(void *, nw_parameters_create_secure_tcp, void *, void *)(plain, usual), *c = F(void *, nw_connection_create, void *, void *)(e, p);
  __block int state = 0; dispatch_semaphore_t done = dispatch_semaphore_create(0), over = dispatch_semaphore_create(0); F(void, nw_connection_set_queue, void *, dispatch_queue_t)(c, dispatch_queue_create("test", NULL));
  F(void, nw_connection_set_state_changed_handler, void *, void (^)(int, void *))(c, ^(int s, void *error) { if (s == 5) dispatch_semaphore_signal(over); else if (s != 2) { state = s; CHECK((s == 3) == !error); dispatch_semaphore_signal(done); } });
  F(void, nw_connection_start, void *)(c); CHECK(heard(done)); CHECK(state == wanted); F(void, nw_connection_cancel, void *)(c); CHECK(heard(over)); return state;
}
static void sound(void) {
  CHECK(dlopen(SYSTEM "AVFAudio.framework/AVFAudio", RTLD_NOW)); Class k = NSClassFromString(@"AVAudioPlayer"); NSError *e = nil; CHECK(![[k alloc] initWithData:[NSData dataWithBytes:"RIFFxxxxWAVEfmt " length:16] error:&e] && e);
  struct __attribute__((packed)) { char riff[4]; uint32_t size; char wave[8]; uint32_t head; uint16_t kind, channels; uint32_t rate, bytes; uint16_t frame, bits; char data[4]; uint32_t len; int16_t s[8000]; } w = {"RIFF", 0, "WAVEfmt ", 16, 1, 1, 16000, 32000, 2, 16, "data", 16000, {0}};
  memcpy(w.riff, "RIFF", 4); memcpy(w.data, "data", 4); w.size = sizeof w - 8; NSObject *p = [[k alloc] initWithData:[NSData dataWithBytes:&w length:sizeof w] error:&e]; CHECK(p && [p duration] == .5);
  w.len = 0xffffffff; p = [[k alloc] initWithData:[NSData dataWithBytes:&w length:sizeof w] error:&e]; CHECK([p duration] == .5); w.frame = 0; CHECK(![[k alloc] initWithData:[NSData dataWithBytes:&w length:sizeof w] error:&e]);
  if ([p play]) { for (int i = 0; i < 300 && [p isPlaying]; i++) { [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]]; } CHECK(![p isPlaying]); }
}
int main(void) { @autoreleasepool {
  away(); int s = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t n = sizeof a; CHECK(!bind(s, (void *)&a, n) && !listen(s, 4) && !getsockname(s, (void *)&a, &n));
  last(ntohs(a.sin_port), 3); close(s); last(ntohs(a.sin_port), 1); sound();
  // Electron adds this source to its loop without a look at it.
  { void *io = dlopen(SYSTEM "IOKit.framework/IOKit", RTLD_NOW), *port = NULL; uint32_t notice = 0, (*wants)(void *, void **, void *, uint32_t *) = dlsym(io, "IORegisterForSystemPower"); CFRunLoopSourceRef (*source)(void *) = dlsym(io, "IONotificationPortGetRunLoopSource"); int (*no_more)(uint32_t *) = dlsym(io, "IODeregisterForSystemPower"); void (*destroy)(void *) = dlsym(io, "IONotificationPortDestroy");
    CHECK(wants(NULL, &port, NULL, &notice) && port && notice); CFRunLoopSourceRef power = source(port); CHECK(power); if (power) { CFRunLoopAddSource(CFRunLoopGetCurrent(), power, kCFRunLoopCommonModes); CHECK(CFRunLoopContainsSource(CFRunLoopGetCurrent(), power, kCFRunLoopDefaultMode)); CFRunLoopRemoveSource(CFRunLoopGetCurrent(), power, kCFRunLoopCommonModes); } CHECK(no_more(&notice) == 0); if (port) destroy(port); }
  CHECK(dlopen(SYSTEM "ServiceManagement.framework/ServiceManagement", RTLD_NOW)); NSObject *m = [NSClassFromString(@"SMAppService") mainAppService]; NSError *e = nil; CHECK([m status] == 0 && ![m registerAndReturnError:&e] && e);
  printf("service: %d checks, %d failures\n", checks, failures); } return failures != 0; }
