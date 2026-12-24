// Services inside of applications: the side that starts them, and the listener
// that takes the connections in the process of the service.
//
// A service is a bundle in Contents/XPCServices of the application or of one of
// its frameworks. It runs as long as the application and answers all of its
// connections.
#import "xpc.h"
#import <Foundation/Foundation.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <spawn.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

#define CONTROL "MXE_SERVICE" // tells a service the number of its control socket
#define CONTROL_NUMBER 3

// ---- on the side of the application

static NSBundle *service(NSString *name) {
  NSMutableArray *places = [NSMutableArray arrayWithObject:[[NSBundle mainBundle] bundlePath]];
  for (NSBundle *b in [NSBundle allFrameworks]) [places addObject:[b bundlePath]];
  for (NSString *place in places) {
    for (NSString *folder in [NSArray arrayWithObjects:@"Contents/XPCServices", @"XPCServices", nil]) {
      NSString *in = [place stringByAppendingPathComponent:folder];
      for (NSString *file in [[NSFileManager defaultManager] contentsOfDirectoryAtPath:in error:NULL]) {
        if (![[file pathExtension] isEqual:@"xpc"]) continue;
        NSBundle *b = [NSBundle bundleWithPath:[in stringByAppendingPathComponent:file]];
        if ([[b bundleIdentifier] isEqual:name] && [b executablePath]) return b;
      }
    }
  }
  return nil;
}
BOOL _MXEServiceExists(NSString *name) { return service(name) != nil; }

@interface MXEService : NSObject { @public int _control, _process; BOOL _doubtful; }
@end
@implementation MXEService
- (void)dealloc {
  if (_control >= 0) close(_control);
  [super dealloc];
}
+ (MXEService *)start:(NSString *)name {
  NSBundle *b = service(name);
  int ends[2];
  _MXEPair(ends);
  if (!b || ends[0] < 0) return nil;
  int theirs = fcntl(ends[1], F_DUPFD_CLOEXEC, 10);
  close(ends[1]);
  posix_spawn_file_actions_t actions;
  posix_spawnattr_t attributes;
  posix_spawn_file_actions_init(&actions);
  posix_spawnattr_init(&attributes);
  posix_spawnattr_setflags(&attributes, POSIX_SPAWN_CLOEXEC_DEFAULT);
  for (int i = 0; i < 3; i++) if (fcntl(i, F_GETFD) >= 0) posix_spawn_file_actions_adddup2(&actions, i, i);
  posix_spawn_file_actions_adddup2(&actions, theirs, CONTROL_NUMBER);
  NSMutableDictionary *env = [[[[NSProcessInfo processInfo] environment] mutableCopy] autorelease];
  [env setObject:[NSString stringWithFormat:@"%d", CONTROL_NUMBER] forKey:@CONTROL];
  [env setObject:name forKey:@"XPC_SERVICE_NAME"];
  char **list = calloc([env count] + 1, sizeof *list);
  int n = 0;
  for (NSString *k in env) list[n++] = strdup([[NSString stringWithFormat:@"%@=%@", k, [env objectForKey:k]] UTF8String]);
  char *path = strdup([[b executablePath] fileSystemRepresentation]), *arguments[] = {path, NULL};
  pid_t p = 0;
  int why = posix_spawn(&p, path, &actions, &attributes, arguments, list);
  for (int i = 0; i < n; i++) free(list[i]);
  free(list);
  free(path);
  posix_spawn_file_actions_destroy(&actions);
  posix_spawnattr_destroy(&attributes);
  close(theirs);
  if (why) {
    NSLog(@"NSXPCConnection: %@ does not start: %s", name, strerror(why));
    close(ends[0]);
    return nil;
  }
  MXEService *s = [[[self alloc] init] autorelease];
  s->_control = ends[0];
  s->_process = p;
  [NSThread detachNewThreadWithBlock:^{ int status; while (waitpid(p, &status, 0) < 0 && errno == EINTR); }];
  return s;
}
@end

static NSMutableDictionary *running; // by name, with the lock of MXEService

// A process that ends closes its sockets one after the other. After the loss of
// a connection the control socket may still take a new one that nobody will
// answer, so the next connection waits for its greeting.
void _MXEServiceDoubt(int process) {
  @synchronized ([MXEService class]) {
    for (MXEService *s in [running objectEnumerator]) if (s->_process == process) s->_doubtful = YES;
  }
}
static BOOL greeted(int socket) {
  enum { LONGEST = 5000 };
  struct pollfd p = {.fd = socket, .events = POLLIN};
  int n;
  while ((n = poll(&p, 1, LONGEST)) < 0 && errno == EINTR);
  char c;
  return n == 0 || recv(socket, &c, 1, MSG_PEEK) == 1; // a service that is only slow is not gone
}
int _MXEServiceConnect(NSString *name, int *process) {
  int mine = -1;
  @synchronized ([MXEService class]) {
    if (!running) running = [[NSMutableDictionary alloc] init];
    // One that has ended does not take the socket: once more with a new one.
    for (int i = 0; i < 2 && mine < 0; i++) {
      MXEService *s = [running objectForKey:name];
      if (!s && !(s = [MXEService start:name])) break;
      [running setObject:s forKey:name];
      int ends[2];
      _MXEPair(ends);
      if (ends[0] < 0) break;
      BOOL taken = _MXESendDescriptor(s->_control, ends[1], getpid());
      close(ends[1]);
      if (taken && (!s->_doubtful || greeted(ends[0]))) {
        s->_doubtful = NO;
        mine = ends[0];
        *process = s->_process;
      } else {
        close(ends[0]);
        [running removeObjectForKey:name];
      }
    }
  }
  return mine;
}

// ---- endpoints: whoever has one can connect to its listener

@implementation NSXPCListenerEndpoint { int _socket; }
+ (BOOL)supportsSecureCoding { return YES; }
- (id)_initWithControl:(int)c {
  if ((self = [super init])) _socket = c;
  return self;
}
- (int)_control { return _socket; }
- (void)dealloc {
  if (_socket >= 0) close(_socket);
  [super dealloc];
}
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)encodeWithCoder:(NSCoder *)c { [NSException raise:NSInvalidArgumentException format:@"An NSXPCListenerEndpoint can only travel through an NSXPCConnection."]; }
- (id)initWithCoder:(NSCoder *)c {
  [self release];
  return nil;
}
@end

// ---- listeners

@implementation NSXPCListener {
  id _delegate;
  NSXPCListenerEndpoint *_endpoint;
  int _control;
  BOOL _begun, _ofProcess;
}
+ (NSXPCListener *)serviceListener {
  static NSXPCListener *only;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    only = [[self alloc] init];
    only->_ofProcess = YES;
    const char *n = getenv(CONTROL);
    if (n) {
      only->_control = atoi(n);
      fcntl(only->_control, F_SETFD, FD_CLOEXEC);
      unsetenv(CONTROL); // not for programs that the service starts
    }
  });
  return only;
}
+ (NSXPCListener *)anonymousListener {
  NSXPCListener *l = [[[self alloc] init] autorelease];
  int ends[2];
  _MXEPair(ends);
  l->_control = ends[0];
  l->_endpoint = [[NSXPCListenerEndpoint alloc] _initWithControl:ends[1]];
  return l;
}
- (id)init {
  if ((self = [super init])) _control = -1;
  return self;
}
// Services of the system cannot be offered.
- (id)initWithMachServiceName:(NSString *)n { return [self init]; }
- (void)dealloc {
  if (!_begun && _control >= 0) close(_control);
  [_endpoint release];
  [super dealloc];
}
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (NSXPCListenerEndpoint *)endpoint { return _endpoint; }
- (void)setConnectionCodeSigningRequirement:(NSString *)s { }
- (void)_serve {
  for (;;) {
    @autoreleasepool {
      int process = 0, s = _MXEReceiveDescriptor(_control, &process);
      if (s < 0) break;
      if (_ofProcess) send(s, "", XPC_GREETING, MSG_NOSIGNAL);
      NSXPCConnection *c = [[[NSXPCConnection alloc] _initWithSocket:s process:process] autorelease];
      if (![_delegate respondsToSelector:@selector(listener:shouldAcceptNewConnection:)] || ![_delegate listener:self shouldAcceptNewConnection:c]) [c invalidate];
    }
  }
}
- (void)activate { [self resume]; }
- (void)suspend { }
// For a service this is its whole life.
- (void)resume {
  if (_begun || _control < 0) return;
  _begun = YES;
  [self retain];
  BOOL all = _ofProcess;
  [NSThread detachNewThreadWithBlock:^{
    [self _serve];
    if (all) exit(0); // the application is gone
    close(_control);
    [self release];
  }];
  if (!all) return;
  if ([NSThread isMainThread]) dispatch_main();
  for (;;) pause();
}
- (void)invalidate {
  if (_control >= 0 && !_ofProcess) shutdown(_control, SHUT_RDWR);
}
@end
