// Messages to objects of another program of the same user. macOS sends them
// through Mach ports. Here a named connection is a local socket in a folder
// that only its user can open, and each peer has to be the same user.
//
// A frame is its length, its kind, a number that the answer repeats, and the
// content. One thread per connection reads; the run loop of the connection, or
// whoever waits for an answer, handles what came.
#import "../private.h"
#import <Foundation/NSConnection.h>
#include <errno.h>
#include <fcntl.h>
#include <objc/runtime.h>
#include <poll.h>
#include <pthread.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

NSString *const NSPortDidBecomeInvalidNotification = @"NSPortDidBecomeInvalidNotification", *const NSConnectionReplyMode = @"NSConnectionReplyMode",
    *const NSConnectionDidDieNotification = @"NSConnectionDidDieNotification", *const NSConnectionDidInitializeNotification = @"NSConnectionDidInitializeNotification",
    *const NSFailedAuthenticationException = @"NSFailedAuthenticationException";

extern unsigned char *CC_SHA256(const void *, uint32_t, unsigned char *);

// ---- Ports only have a number and keep a run loop busy

@implementation NSPort
+ (NSPort *)port { return [[[self == [NSPort class] ? [NSMachPort class] : self alloc] init] autorelease]; }
- (id)init { static uint32_t last = 0x1000; if ((self = [super init])) { _number = __atomic_add_fetch(&last, 1, __ATOMIC_RELAXED) + ((uint32_t)getpid() << 16); CFRunLoopSourceContext c = {0}; _source = CFRunLoopSourceCreate(NULL, 0, &c); } return self; }
- (void)dealloc { if (_source) { CFRunLoopSourceInvalidate(_source); CFRelease(_source); } [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (uint32_t)machPort { return _invalid ? 0 : _number; }
- (BOOL)isValid { return !_invalid; }
- (void)invalidate { if (_invalid) return; [[self retain] autorelease]; _invalid = YES; CFRunLoopSourceInvalidate(_source); [[NSNotificationCenter defaultCenter] postNotificationName:NSPortDidBecomeInvalidNotification object:self]; }
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; }
- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m { CFRunLoopAddSource([l getCFRunLoop], _source, (CFStringRef)m); }
- (void)removeFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m { CFRunLoopRemoveSource([l getCFRunLoop], _source, (CFStringRef)m); }
@end
@implementation NSMachPort @end
@implementation NSRunLoop (NSPortRunLoop)
- (void)addPort:(NSPort *)p forMode:(NSString *)m { [p scheduleInRunLoop:self forMode:m]; }
- (void)removePort:(NSPort *)p forMode:(NSString *)m { [p removeFromRunLoop:self forMode:m]; }
@end

// ---- Connections

enum { REQUEST = 1, ANSWER, RELEASE, DESCRIBE, PEER, END }; // PEER and END stay in the program
enum { NOTHING, ARCHIVE, LIST, OF_SENDER, OF_RECEIVER };    // how an object travels
#define LONGEST (256u << 20)
typedef struct { uint32_t length, kind; uint64_t number; } Head;
typedef struct MXELink {
  int fd, wake[2]; BOOL listens, dead, told, threads;
  pthread_mutex_t lock, sending; pthread_cond_t came;
  CFRunLoopSourceRef source; NSMutableArray *loops, *modes;
  NSMutableArray *queue;            // frames that nobody handled yet
  NSMutableDictionary *answers;     // number of the request: frame
  NSMutableDictionary *given;       // number: object that the peer knows
  NSMutableDictionary *counts; CFMutableDictionaryRef numbers, proxies; // object: number, number: proxy (not retained)
  uint64_t last_request, last_object;
  id root, delegate; NSPort *send, *receive; NSConnection *parent; NSMutableArray *children; char *path; double request, answer;
} Link;
@interface MXEParcel : NSObject { @public Head head; NSMutableData *body; int fd; } @end
@implementation MXEParcel - (void)dealloc { if (fd > 0) close(fd); [body release]; [super dealloc]; } @end

typedef struct { NSConnection *connection; const uint8_t *at, *end; } Reader;
static void broken(void) { _MXERaise(NSInvalidArgumentException, @"A message of another program is damaged"); }
static void take(Reader *r, void *to, size_t n) { if ((size_t)(r->end - r->at) < n) broken(); memcpy(to, r->at, n); r->at += n; }
static uint64_t take_number(Reader *r) { uint64_t n; take(r, &n, 8); return n; }
static NSData *take_data(Reader *r) { uint64_t n = take_number(r); if (n > (uint64_t)(r->end - r->at)) broken(); NSData *d = [NSData dataWithBytes:r->at length:n]; r->at += n; return d; }
static const char *take_text(Reader *r) { const char *t = (const char *)r->at; size_t n = strnlen(t, (size_t)(r->end - r->at)); if (r->at + n == r->end) broken(); r->at += n + 1; return t; }
static void put_number(NSMutableData *d, uint64_t n) { [d appendBytes:&n length:8]; }
static void put_data(NSMutableData *d, NSData *x) { put_number(d, [x length]); [d appendData:x]; }
static void put_text(NSMutableData *d, const char *t) { [d appendBytes:t length:strlen(t) + 1]; }

static pthread_mutex_t all_lock = PTHREAD_MUTEX_INITIALIZER; static CFMutableSetRef all;

@interface NSConnection (MXEConnection)
- (id)_initWith:(int)fd parent:(NSConnection *)p;
- (void)_arrived;
- (void)_handle;
- (MXEParcel *)_ask:(uint32_t)kind body:(NSMutableData *)b wait:(BOOL)w;
- (BOOL)_send:(uint32_t)kind number:(uint64_t)n body:(NSData *)b;
- (void)_put:(id)o copy:(BOOL)c reference:(BOOL)r in:(NSMutableData *)d;
- (id)_take:(Reader *)r;
- (void)_forget:(uint64_t)n count:(uint64_t)c;
- (void)_gone:(NSDistantObject *)p;
@end
@interface NSMethodSignature (MXETypes) - (NSString *)_types; @end
@interface NSDistantObject (MXEProxy)
- (id)_initWith:(NSConnection *)c number:(uint64_t)n;
- (NSConnection *)_link;
@end

// The folder of the names; nil if somebody else could have made it.
static BOOL place(NSString *name, struct sockaddr_un *a) {
  char folder[64]; snprintf(folder, sizeof folder, "/tmp/.mxe-%u", geteuid()); mkdir(folder, 0700); struct stat s;
  if (lstat(folder, &s) || !S_ISDIR(s.st_mode) || s.st_uid != geteuid() || s.st_mode & 077) return NO;
  unsigned char h[32]; const char *n = [name UTF8String]; CC_SHA256(n, (uint32_t)strlen(n), h);
  memset(a, 0, sizeof *a); a->sun_family = AF_UNIX; int k = snprintf(a->sun_path, sizeof a->sun_path, "%s/", folder); for (int i = 0; i < 16; i++) k += snprintf(a->sun_path + k, sizeof a->sun_path - (size_t)k, "%02x", h[i]);
  a->sun_len = (unsigned char)sizeof *a; return YES;
}
static int own_socket(void) { int fd = socket(AF_UNIX, SOCK_STREAM, 0); if (fd >= 0) fcntl(fd, F_SETFD, FD_CLOEXEC); return fd; }
static BOOL same_user(int fd) { uid_t u; gid_t g; return !getpeereid(fd, &u, &g) && u == geteuid(); }
static BOOL whole(int fd, int wake, void *to, size_t n) {
  for (char *p = to; n;) {
    struct pollfd f[2] = {{fd, POLLIN, 0}, {wake, POLLIN, 0}}; if (poll(f, 2, -1) < 0) { if (errno == EINTR) continue; return NO; }
    if (f[1].revents) return NO; ssize_t k = recv(fd, p, n, 0); if (k < 0 && (errno == EINTR || errno == EAGAIN)) continue; if (k <= 0) return NO; p += k; n -= (size_t)k;
  }
  return YES;
}
static void queue(Link *l, NSConnection *c, MXEParcel *f) {
  pthread_mutex_lock(&l->lock);
  if (f->head.kind == ANSWER) [l->answers setObject:f forKey:[NSNumber numberWithUnsignedLongLong:f->head.number]]; else [l->queue addObject:f];
  if (f->head.kind == END) l->dead = YES;
  pthread_mutex_unlock(&l->lock); [f release]; [c _arrived];
}
static void *read_all(void *p) {
  NSConnection *c = p; Link *l = *(Link **)((char *)p + ivar_getOffset(class_getInstanceVariable([NSConnection class], "_link"))); pthread_setname_np("NSConnection");
  for (;;) @autoreleasepool {
    MXEParcel *f = [[MXEParcel alloc] init];
    if (l->listens) {
      struct pollfd w[2] = {{l->fd, POLLIN, 0}, {l->wake[0], POLLIN, 0}}; if (poll(w, 2, -1) < 0 && errno == EINTR) { [f release]; continue; }
      if (w[1].revents) { [f release]; break; }
      f->fd = accept(l->fd, NULL, NULL); if (f->fd < 0 || !same_user(f->fd)) { BOOL again = f->fd >= 0 || errno == EINTR || errno == ECONNABORTED || errno == EAGAIN; [f release]; if (again) continue; break; }
      fcntl(f->fd, F_SETFD, FD_CLOEXEC); f->head.kind = PEER;
    } else {
      if (!whole(l->fd, l->wake[0], &f->head, sizeof f->head) || f->head.length > LONGEST || f->head.kind < REQUEST || f->head.kind > DESCRIBE) { [f release]; break; }
      f->body = [[NSMutableData alloc] initWithLength:f->head.length]; if (!whole(l->fd, l->wake[0], [f->body mutableBytes], f->head.length)) { [f release]; break; }
    }
    queue(l, c, f);
  }
  @autoreleasepool { MXEParcel *f = [[MXEParcel alloc] init]; f->head.kind = END; queue(l, c, f); [c release]; }
  return NULL;
}
static void perform(void *c) { @autoreleasepool { [[(id)c retain] autorelease]; [(NSConnection *)c _handle]; } }

@implementation NSConnection
+ (NSArray *)allConnections { pthread_mutex_lock(&all_lock); NSArray *a = all ? [[(NSSet *)all allObjects] copy] : [[NSArray alloc] init]; pthread_mutex_unlock(&all_lock); return [a autorelease]; }
+ (NSConnection *)defaultConnection { NSMutableDictionary *d = [[NSThread currentThread] threadDictionary]; NSConnection *c = [d objectForKey:@"NSConnection"]; if (!c || ![c isValid]) { c = [[[self alloc] init] autorelease]; [d setObject:c forKey:@"NSConnection"]; } return c; }
+ (instancetype)connectionWithRegisteredName:(NSString *)n host:(NSString *)h {
  struct sockaddr_un a; if (![n length] || ([h length] && ![h isEqual:@"*"]) || !place(n, &a)) return nil;
  int fd = own_socket(); if (fd < 0) return nil; if (connect(fd, (struct sockaddr *)&a, sizeof a) || !same_user(fd)) { close(fd); return nil; }
  return [[[self alloc] _initWith:fd parent:nil] autorelease];
}
+ (NSDistantObject *)rootProxyForConnectionWithRegisteredName:(NSString *)n host:(NSString *)h { return [[self connectionWithRegisteredName:n host:h] rootProxy]; }
+ (instancetype)serviceConnectionWithName:(NSString *)n rootObject:(id)o { NSConnection *c = [[[self alloc] init] autorelease]; [c setRootObject:o]; return [c registerName:n] ? c : nil; }
+ (instancetype)connectionWithReceivePort:(NSPort *)r sendPort:(NSPort *)s { return [[[self alloc] initWithReceivePort:r sendPort:s] autorelease]; }
- (id)init { return [self initWithReceivePort:[NSPort port] sendPort:nil]; }
- (id)initWithReceivePort:(NSPort *)r sendPort:(NSPort *)s { if ((self = [self _initWith:-1 parent:nil]) && r) { [_link->receive release]; _link->receive = [r retain]; } return self; }
- (id)_initWith:(int)fd parent:(NSConnection *)p {
  if (!(self = [super init])) { if (fd >= 0) close(fd); return nil; }
  Link *l = _link = calloc(1, sizeof(Link)); l->fd = fd; l->wake[0] = l->wake[1] = -1; pthread_mutex_init(&l->lock, NULL); pthread_mutex_init(&l->sending, NULL); pthread_cond_init(&l->came, NULL);
  l->request = l->answer = p ? p->_link->request : 1e9; if (p) l->answer = p->_link->answer; l->parent = p; l->delegate = p ? p->_link->delegate : nil; l->root = p ? [p->_link->root retain] : nil;
  l->queue = [[NSMutableArray alloc] init]; l->answers = [[NSMutableDictionary alloc] init]; l->given = [[NSMutableDictionary alloc] init]; l->counts = [[NSMutableDictionary alloc] init]; l->children = [[NSMutableArray alloc] init];
  l->numbers = CFDictionaryCreateMutable(NULL, 0, NULL, NULL); l->proxies = CFDictionaryCreateMutable(NULL, 0, NULL, NULL);
  l->send = [[NSMachPort alloc] init]; l->receive = [[NSMachPort alloc] init];
  CFRunLoopSourceContext c = {0}; c.info = self; c.perform = perform; l->source = CFRunLoopSourceCreate(NULL, 0, &c);
  l->modes = p ? [p->_link->modes mutableCopy] : [[NSMutableArray alloc] initWithObjects:NSDefaultRunLoopMode, NSConnectionReplyMode, nil]; l->loops = [[NSMutableArray alloc] init];
  if (p && [p->_link->loops count]) for (NSRunLoop *r in p->_link->loops) [self addRunLoop:r]; else [self addRunLoop:[NSRunLoop currentRunLoop]];
  pthread_mutex_lock(&all_lock); if (!all) all = CFSetCreateMutable(NULL, 0, NULL); CFSetAddValue(all, self); pthread_mutex_unlock(&all_lock);
  if (fd >= 0) [self _read];
  return self;
}
// The thread keeps the connection as long as it is open.
- (void)_read {
  pthread_t t; pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
  if (pipe(_link->wake)) _link->wake[0] = _link->wake[1] = -1; else for (int i = 0; i < 2; i++) fcntl(_link->wake[i], F_SETFD, FD_CLOEXEC);
  if (pthread_create(&t, &a, read_all, [self retain])) { [self release]; _link->dead = YES; }
  pthread_attr_destroy(&a);
}
- (void)dealloc {
  Link *l = _link; pthread_mutex_lock(&all_lock); if (all) CFSetRemoveValue(all, self); pthread_mutex_unlock(&all_lock);
  if (l) {
    CFRunLoopSourceInvalidate(l->source); CFRelease(l->source); if (l->fd >= 0) close(l->fd); for (int i = 0; i < 2; i++) if (l->wake[i] >= 0) close(l->wake[i]);
    [l->queue release]; [l->answers release]; [l->given release]; [l->counts release]; for (NSConnection *c in l->children) c->_link->parent = nil; [l->children release]; CFRelease(l->numbers); CFRelease(l->proxies);
    [l->root release]; [l->send release]; [l->receive release]; [l->modes release]; [l->loops release]; free(l->path); pthread_mutex_destroy(&l->lock); pthread_mutex_destroy(&l->sending); pthread_cond_destroy(&l->came); free(l);
  }
  [super dealloc];
}
- (BOOL)registerName:(NSString *)n {
  Link *l = _link; struct sockaddr_un a; if (l->listens && l->path) { unlink(l->path); free(l->path); l->path = NULL; if (!n) return YES; }
  if (!n || l->dead || (l->fd >= 0 && !l->listens) || !place(n, &a)) return NO;
  if (l->listens) return NO; // one name for each connection
  int fd = own_socket(); if (fd < 0) return NO;
  if (bind(fd, (struct sockaddr *)&a, sizeof a)) {
    // Somebody has the name, or had it and is gone.
    int other = own_socket(); BOOL alive = other >= 0 && !connect(other, (struct sockaddr *)&a, sizeof a); if (other >= 0) close(other);
    if (alive || unlink(a.sun_path) || bind(fd, (struct sockaddr *)&a, sizeof a)) { close(fd); return NO; }
  }
  if (listen(fd, 16)) { close(fd); unlink(a.sun_path); return NO; }
  l->fd = fd; l->listens = YES; l->path = strdup(a.sun_path); [self _read]; return YES;
}
- (BOOL)isValid { return !_link->dead; }
- (void)invalidate {
  Link *l = _link; [[self retain] autorelease]; pthread_mutex_lock(&l->lock); BOOL was = l->dead; l->dead = YES; pthread_cond_broadcast(&l->came); pthread_mutex_unlock(&l->lock);
  if (l->path) { unlink(l->path); free(l->path); l->path = NULL; }
  if (l->fd >= 0 && !l->listens) shutdown(l->fd, SHUT_RDWR); if (l->wake[1] >= 0) (void)!write(l->wake[1], "", 1);
  if (!was || !l->told) [self _died];
}
- (void)_died {
  Link *l = _link; if (l->told) return; l->told = YES; CFRunLoopSourceInvalidate(l->source); [l->send invalidate];
  for (NSConnection *c in [[l->children copy] autorelease]) [c invalidate];
  [[NSNotificationCenter defaultCenter] postNotificationName:NSConnectionDidDieNotification object:self];
  pthread_mutex_lock(&l->lock); NSDictionary *given = l->given; l->given = [[NSMutableDictionary alloc] init]; CFDictionaryRemoveAllValues(l->numbers); [l->counts removeAllObjects]; pthread_mutex_unlock(&l->lock); [given release];
  if (l->parent) { NSConnection *p = l->parent; l->parent = nil; [p->_link->children removeObjectIdenticalTo:self]; }
}
- (id)rootObject { return _link->root; } - (void)setRootObject:(id)o { [o retain]; [_link->root release]; _link->root = o; }
- (id)delegate { return _link->delegate; } - (void)setDelegate:(id)d { _link->delegate = d; }
- (NSTimeInterval)requestTimeout { return _link->request; } - (void)setRequestTimeout:(NSTimeInterval)t { _link->request = t; }
- (NSTimeInterval)replyTimeout { return _link->answer; } - (void)setReplyTimeout:(NSTimeInterval)t { _link->answer = t; }
- (BOOL)independentConversationQueueing { return NO; } - (void)setIndependentConversationQueueing:(BOOL)y {}
- (NSPort *)sendPort { return _link->send; } - (NSPort *)receivePort { return _link->receive; }
- (NSArray *)requestModes { return [[_link->modes copy] autorelease]; }
- (NSArray *)localObjects { pthread_mutex_lock(&_link->lock); NSArray *a = [_link->given allValues]; pthread_mutex_unlock(&_link->lock); return a; }
- (NSArray *)remoteObjects { return [NSArray array]; }
- (void)addRequestMode:(NSString *)m { if ([_link->modes containsObject:m]) return; [_link->modes addObject:m]; for (NSRunLoop *r in _link->loops) CFRunLoopAddSource([r getCFRunLoop], _link->source, (CFStringRef)m); }
- (void)removeRequestMode:(NSString *)m { if ([m isEqual:NSConnectionReplyMode]) return; [_link->modes removeObject:m]; for (NSRunLoop *r in _link->loops) CFRunLoopRemoveSource([r getCFRunLoop], _link->source, (CFStringRef)m); }
- (void)addRunLoop:(NSRunLoop *)r { if ([_link->loops indexOfObjectIdenticalTo:r] != NSNotFound) return; pthread_mutex_lock(&_link->lock); [_link->loops addObject:r]; pthread_mutex_unlock(&_link->lock); for (NSString *m in _link->modes) CFRunLoopAddSource([r getCFRunLoop], _link->source, (CFStringRef)m); }
- (void)removeRunLoop:(NSRunLoop *)r { for (NSString *m in _link->modes) CFRunLoopRemoveSource([r getCFRunLoop], _link->source, (CFStringRef)m); pthread_mutex_lock(&_link->lock); [_link->loops removeObjectIdenticalTo:r]; pthread_mutex_unlock(&_link->lock); }
- (void)_run { @autoreleasepool { [self addRunLoop:[NSRunLoop currentRunLoop]]; while ([self isValid]) @autoreleasepool { [[NSRunLoop currentRunLoop] runMode:NSDefaultRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:60]]; } } }
- (void)runInNewThread { for (NSRunLoop *r in [[_link->loops copy] autorelease]) [self removeRunLoop:r]; [NSThread detachNewThreadSelector:@selector(_run) toTarget:self withObject:nil]; }
- (void)enableMultipleThreads { _link->threads = YES; } - (BOOL)multipleThreadsEnabled { return YES; }
- (NSString *)description { return [NSString stringWithFormat:@"<%s: %p%s>", object_getClassName(self), self, _link->dead ? ", invalid" : ""]; }

- (void)_arrived {
  Link *l = _link; pthread_mutex_lock(&l->lock); pthread_cond_broadcast(&l->came); CFRunLoopSourceSignal(l->source); for (NSRunLoop *r in l->loops) CFRunLoopWakeUp([r getCFRunLoop]); pthread_mutex_unlock(&l->lock);
}
- (MXEParcel *)_next { pthread_mutex_lock(&_link->lock); MXEParcel *f = [_link->queue count] ? [[[_link->queue objectAtIndex:0] retain] autorelease] : nil; if (f) [_link->queue removeObjectAtIndex:0]; pthread_mutex_unlock(&_link->lock); return f; }
- (void)_handle {
  pthread_mutex_lock(&_link->lock); NSUInteger n = [_link->queue count]; pthread_mutex_unlock(&_link->lock);
  // What comes meanwhile waits for the next round, so that the program gets on.
  while (n--) @autoreleasepool { MXEParcel *f = [self _next]; if (!f) break; [self _handle:f]; }
  pthread_mutex_lock(&_link->lock); if ([_link->queue count] && !_link->told) { CFRunLoopSourceSignal(_link->source); CFRunLoopWakeUp(CFRunLoopGetCurrent()); } pthread_mutex_unlock(&_link->lock);
}
- (void)_handle:(MXEParcel *)f {
  Reader r = {self, [f->body bytes], (const uint8_t *)[f->body bytes] + [f->body length]};
  switch (f->head.kind) {
  case END: [self _died]; break;
  case PEER: {
    NSConnection *c = [[NSConnection alloc] _initWith:f->fd parent:self]; f->fd = 0; id d = _link->delegate; BOOL y = YES;
    if ([d respondsToSelector:@selector(connection:shouldMakeNewConnection:)]) y = [d connection:self shouldMakeNewConnection:c]; else if ([d respondsToSelector:@selector(makeNewConnection:sender:)]) y = [d makeNewConnection:c sender:self];
    if (y) { [_link->children addObject:c]; [[NSNotificationCenter defaultCenter] postNotificationName:NSConnectionDidInitializeNotification object:c]; } else { c->_link->parent = nil; [c invalidate]; } [c release]; break;
  }
  case RELEASE: if ([f->body length] == 16) { uint64_t n = take_number(&r); [self _forget:n count:take_number(&r)]; } break;
  case DESCRIBE: case REQUEST: {
    NSMutableData *b = [NSMutableData data]; BOOL silent = NO;
    @try { if (f->head.kind == REQUEST) [self _perform:&r answer:b silent:&silent]; else { id t = [self _given:take_number(&r)]; SEL s = sel_registerName(take_text(&r)); NSMethodSignature *m = [t methodSignatureForSelector:s]; put_number(b, 0); put_text(b, m ? [[m _types] UTF8String] : ""); } }
    @catch (NSException *e) { [b setLength:0]; put_number(b, 1); put_data(b, [[e name] dataUsingEncoding:NSUTF8StringEncoding]); put_data(b, [([e reason] ? [e reason] : @"") dataUsingEncoding:NSUTF8StringEncoding]); if (silent) NSLog(@"A message of another program failed: %@", e); }
    if (!silent) [self _send:ANSWER number:f->head.number body:b]; break;
  }
  }
}
- (BOOL)_send:(uint32_t)kind number:(uint64_t)n body:(NSData *)b {
  Link *l = _link; if (l->fd < 0 || l->listens || [b length] > LONGEST) return NO; Head h = {(uint32_t)[b length], kind, n}; double until = CFAbsoluteTimeGetCurrent() + (l->request > 0 ? l->request : 1e9); BOOL ok = YES;
  pthread_mutex_lock(&l->sending);
  for (int part = 0; part < 2 && ok; part++) {
    const char *p = part ? [b bytes] : (const char *)&h; size_t left = part ? [b length] : sizeof h;
    while (left && ok) {
      ssize_t k = l->dead ? -1 : send(l->fd, p, left, MSG_DONTWAIT); if (k > 0) { p += k; left -= (size_t)k; continue; }
      if (l->dead || (k < 0 && errno != EAGAIN && errno != EINTR && errno != ENOBUFS)) { ok = NO; break; }
      struct pollfd w = {l->fd, POLLOUT, 0}; poll(&w, 1, 200);
      // Half a message cannot be taken back.
      if (CFAbsoluteTimeGetCurrent() > until) { if (part == 0 && left == sizeof h) { pthread_mutex_unlock(&l->sending); _MXERaise(NSPortTimeoutException, @"The other program does not take messages"); } ok = NO; shutdown(l->fd, SHUT_RDWR); }
    }
  }
  pthread_mutex_unlock(&l->sending); return ok;
}
- (MXEParcel *)_ask:(uint32_t)kind body:(NSMutableData *)b wait:(BOOL)w {
  Link *l = _link; [[self retain] autorelease]; pthread_mutex_lock(&l->lock); uint64_t n = ++l->last_request; pthread_mutex_unlock(&l->lock); NSNumber *key = [NSNumber numberWithUnsignedLongLong:n];
  if (l->dead || ![self _send:kind number:n body:b]) _MXERaise(NSInvalidSendPortException, @"The connection to the other program is closed");
  if (!w) return nil;
  double until = CFAbsoluteTimeGetCurrent() + (l->answer > 0 ? l->answer : 1e9); BOOL here = [l->loops indexOfObjectIdenticalTo:[NSRunLoop currentRunLoop]] != NSNotFound;
  for (;;) {
    pthread_mutex_lock(&l->lock); MXEParcel *f = [[[l->answers objectForKey:key] retain] autorelease]; if (f) [l->answers removeObjectForKey:key]; BOOL dead = l->dead;
    double left = until - CFAbsoluteTimeGetCurrent();
    if (!f && !dead && left > 0 && !here) { struct timespec t; double x = MIN(left, 1); clock_gettime(CLOCK_REALTIME, &t); t.tv_nsec += (long)(x * 1e9) % 1000000000; t.tv_sec += (time_t)x + t.tv_nsec / 1000000000; t.tv_nsec %= 1000000000; pthread_cond_timedwait(&l->came, &l->lock, &t); }
    pthread_mutex_unlock(&l->lock);
    if (f) return f;
    if (dead) _MXERaise(NSInvalidReceivePortException, @"The connection to the other program was closed before it answered");
    if (left <= 0) _MXERaise(NSPortTimeoutException, @"The other program did not answer in time");
    // The other program may ask something before it answers.
    if (here) CFRunLoopRunInMode((CFStringRef)NSConnectionReplyMode, MIN(left, 1), true);
  }
}

// ---- Objects

- (id)_given:(uint64_t)n { if (!n) return _link->root; pthread_mutex_lock(&_link->lock); id o = [[[_link->given objectForKey:[NSNumber numberWithUnsignedLongLong:n]] retain] autorelease]; pthread_mutex_unlock(&_link->lock); if (!o) _MXERaise(NSObjectInaccessibleException, @"The object is gone"); return o; }
- (void)_forget:(uint64_t)n count:(uint64_t)c {
  NSNumber *k = [NSNumber numberWithUnsignedLongLong:n]; pthread_mutex_lock(&_link->lock); id o = [[_link->given objectForKey:k] retain]; uint64_t left = [[_link->counts objectForKey:k] unsignedLongLongValue];
  if (o) { if (left > c) [_link->counts setObject:[NSNumber numberWithUnsignedLongLong:left - c] forKey:k]; else { CFDictionaryRemoveValue(_link->numbers, o); [_link->given removeObjectForKey:k]; [_link->counts removeObjectForKey:k]; } }
  pthread_mutex_unlock(&_link->lock); [o release];
}
static BOOL is_value(id o) { if ([o isProxy]) return NO; static Class c[8]; if (!c[7]) { c[0] = [NSString class]; c[1] = [NSValue class]; c[2] = [NSData class]; c[3] = [NSDate class]; c[4] = [NSNull class]; c[5] = [NSURL class]; c[6] = [NSError class]; c[7] = [NSAttributedString class]; } for (int i = 0; i < 8; i++) if ([o isKindOfClass:c[i]]) return YES; return NO; }
- (void)_put:(id)o copy:(BOOL)copy reference:(BOOL)reference in:(NSMutableData *)d {
  uint8_t how = NOTHING; Class c = object_getClass(o); BOOL remote = NO; for (Class k = c; k; k = class_getSuperclass(k)) remote |= k == [NSDistantObject class];
  if (!o) { [d appendBytes:&how length:1]; return; }
  if (remote && [(NSDistantObject *)o _link] == self) { how = OF_RECEIVER; [d appendBytes:&how length:1]; put_number(d, ((NSDistantObject *)o)->_number); return; }
  if (!remote && !reference && (copy || is_value(o)) && ![o isProxy]) {
    NSData *x = CFPropertyListIsValid((CFPropertyListRef)o, kCFPropertyListBinaryFormat_v1_0) ? [(id)CFPropertyListCreateData(NULL, (CFPropertyListRef)o, kCFPropertyListBinaryFormat_v1_0, 0, NULL) autorelease] : nil;
    how = x ? LIST : ARCHIVE; if (!x) x = [NSKeyedArchiver archivedDataWithRootObject:o]; if (!x) _MXERaise(NSInvalidArgumentException, @"%s cannot be copied to another program", object_getClassName(o));
    [d appendBytes:&how length:1]; put_data(d, x); return;
  }
  how = OF_SENDER; pthread_mutex_lock(&_link->lock); uint64_t n = (uint64_t)CFDictionaryGetValue(_link->numbers, o); NSNumber *k; if (!n) { n = ++_link->last_object; k = [NSNumber numberWithUnsignedLongLong:n]; CFDictionarySetValue(_link->numbers, o, (void *)n); [_link->given setObject:o forKey:k]; } else k = [NSNumber numberWithUnsignedLongLong:n];
  [_link->counts setObject:[NSNumber numberWithUnsignedLongLong:[[_link->counts objectForKey:k] unsignedLongLongValue] + 1] forKey:k]; pthread_mutex_unlock(&_link->lock); [d appendBytes:&how length:1]; put_number(d, n);
}
- (NSDistantObject *)_proxy:(uint64_t)n received:(NSUInteger)c {
  pthread_mutex_lock(&_link->lock); NSDistantObject *p = (id)CFDictionaryGetValue(_link->proxies, (void *)n); if (p && ![p retainWeakReference]) p = nil;
  if (!p) { p = [[NSDistantObject alloc] _initWith:self number:n]; CFDictionarySetValue(_link->proxies, (void *)n, p); }
  p->_received += c; pthread_mutex_unlock(&_link->lock); return [p autorelease];
}
- (void)_gone:(NSDistantObject *)p {
  pthread_mutex_lock(&_link->lock); if (CFDictionaryGetValue(_link->proxies, (void *)p->_number) == p) CFDictionaryRemoveValue(_link->proxies, (void *)p->_number); pthread_mutex_unlock(&_link->lock);
  if (p->_number && !_link->dead) { NSMutableData *d = [[NSMutableData alloc] init]; put_number(d, p->_number); put_number(d, p->_received); @try { [self _send:RELEASE number:0 body:d]; } @catch (NSException *e) {} [d release]; }
}
- (NSDistantObject *)rootProxy { return [self _proxy:0 received:0]; }
- (id)_take:(Reader *)r {
  uint8_t how; take(r, &how, 1);
  switch (how) {
  case NOTHING: return nil;
  case LIST: { id o = [(id)CFPropertyListCreateWithData(NULL, (CFDataRef)take_data(r), kCFPropertyListImmutable, NULL, NULL) autorelease]; if (!o) broken(); return o; }
  case ARCHIVE: return [NSKeyedUnarchiver unarchiveObjectWithData:take_data(r)];
  case OF_SENDER: { uint64_t n = take_number(r); if (!n) broken(); return [self _proxy:n received:1]; }
  case OF_RECEIVER: return [self _given:take_number(r)];
  }
  broken(); return nil;
}

// ---- Values of arguments and results

static const char *plain(const char *t) { while (*t && strchr("rnNoORV", *t)) t++; return t; }
static BOOL has(const char *t, char q) { for (; *t && strchr("rnNoORV", *t); t++) if (*t == q) return YES; return NO; }
// Whether two types describe the same bytes.
static BOOL same(const char *a, const char *b) { a = plain(a); b = plain(b); if (*a == '^' && *b == '^') return same(a + 1, b + 1); if (*a == '@' || *b == '@') return *a == *b && (a[1] == '?') == (b[1] == '?'); return !strcmp(a, b); }
static void refuse(const char *t) { _MXERaise(NSInvalidArgumentException, @"A value of the type '%s' cannot be sent to another program", t); }
- (void)_put:(const void *)v type:(const char *)t in:(NSMutableData *)d {
  const char *p = plain(t); uint8_t set;
  switch (*p) {
  case 'v': return;
  case '@': if (p[1] == '?') refuse(p); [self _put:*(id *)v copy:has(t, 'O') reference:has(t, 'R') in:d]; return;
  case ':': set = *(SEL *)v != NULL; [d appendBytes:&set length:1]; if (set) put_text(d, sel_getName(*(SEL *)v)); return;
  case '#': set = *(Class *)v != Nil; [d appendBytes:&set length:1]; if (set) put_text(d, class_getName(*(Class *)v)); return;
  case '*': set = *(char **)v != NULL; [d appendBytes:&set length:1]; if (set) put_text(d, *(char **)v); return;
  default: { if (strpbrk(p, "@*:#^")) refuse(p); NSUInteger n; NSGetSizeAndAlignment(p, &n, NULL); [d appendBytes:v length:n]; }
  }
}
- (void)_take:(void *)v type:(const char *)t from:(Reader *)r {
  const char *p = plain(t); uint8_t set;
  switch (*p) {
  case 'v': return;
  case '@': if (p[1] == '?') refuse(p); *(id *)v = [self _take:r]; return;
  case ':': take(r, &set, 1); *(SEL *)v = set ? sel_registerName(take_text(r)) : NULL; return;
  case '#': take(r, &set, 1); *(Class *)v = set ? objc_lookUpClass(take_text(r)) : Nil; return;
  case '*': take(r, &set, 1); if (set) { const char *s = take_text(r); *(const char **)v = [[NSData dataWithBytes:s length:strlen(s) + 1] bytes]; } else *(char **)v = NULL; return;
  default: { if (strpbrk(p, "@*:#^")) refuse(p); NSUInteger n; NSGetSizeAndAlignment(p, &n, NULL); take(r, v, n); }
  }
}
// An argument that points to a value: what it points to goes there, back or both.
static BOOL goes(const char *t) { return !has(t, 'o'); }
static BOOL returns(const char *t) { return !has(t, 'n') && !has(t, 'r') && !has(plain(t) + 1, 'r'); }
static const char *pointee(const char *t, char *to, size_t n) { // the qualifiers of the pointer belong to its value
  const char *p = plain(t); snprintf(to, n, "%s%s%s", has(t, 'O') ? "O" : "", has(t, 'R') ? "R" : "", p + 1); if (*plain(to) == 'v' || *plain(to) == '^' || !*plain(to)) refuse(p); return to;
}
- (void)_send:(NSInvocation *)i to:(uint64_t)number {
  NSMethodSignature *m = [i methodSignature]; NSUInteger n = [m numberOfArguments]; NSMutableData *d = [NSMutableData data], *types = [NSMutableData data]; char inner[512]; put_number(d, number); put_text(d, sel_getName([i selector]));
  [types appendBytes:[m methodReturnType] length:strlen([m methodReturnType])]; for (NSUInteger k = 0; k < n; k++) { const char *t = [m getArgumentTypeAtIndex:k]; [types appendBytes:t length:strlen(t)]; } [types appendBytes:"" length:1]; [d appendData:types];
  uint8_t v[1024];
  for (NSUInteger k = 2; k < n; k++) {
    const char *t = [m getArgumentTypeAtIndex:k]; NSUInteger size; NSGetSizeAndAlignment(plain(t), &size, NULL); if (size > sizeof v) refuse(t); [i getArgument:v atIndex:(NSInteger)k];
    if (*plain(t) != '^') { [self _put:v type:t in:d]; continue; }
    void *to = *(void **)v; uint8_t set = to != NULL; [d appendBytes:&set length:1]; if (set && goes(t)) [self _put:to type:pointee(t, inner, sizeof inner) in:d];
  }
  MXEParcel *f = [self _ask:REQUEST body:d wait:![m isOneway]]; if (!f) return;
  Reader r = {self, [f->body bytes], (const uint8_t *)[f->body bytes] + [f->body length]};
  if (take_number(&r)) { NSString *name = [[[NSString alloc] initWithData:take_data(&r) encoding:NSUTF8StringEncoding] autorelease], *why = [[[NSString alloc] initWithData:take_data(&r) encoding:NSUTF8StringEncoding] autorelease]; _MXERaise([name length] ? name : NSGenericException, @"%@", why); }
  if ([m methodReturnLength] > sizeof v) refuse([m methodReturnType]); memset(v, 0, sizeof v); if (*plain([m methodReturnType]) == '^') refuse([m methodReturnType]); [self _take:v type:[m methodReturnType] from:&r]; if ([m methodReturnLength]) [i setReturnValue:v];
  for (NSUInteger k = 2; k < n; k++) { const char *t = [m getArgumentTypeAtIndex:k]; if (*plain(t) != '^' || !returns(t)) continue; void *to; [i getArgument:&to atIndex:(NSInteger)k]; if (to) [self _take:to type:pointee(t, inner, sizeof inner) from:&r]; }
}
- (void)_perform:(Reader *)r answer:(NSMutableData *)b silent:(BOOL *)silent {
  id target = [self _given:take_number(r)]; SEL s = sel_registerName(take_text(r)); NSMethodSignature *m = [NSMethodSignature signatureWithObjCTypes:take_text(r)]; if (!m || !target) broken(); *silent = [m isOneway];
  // The other program says how it sent the values. The bytes have to be those that the method expects.
  if (s == @selector(retain) || s == @selector(release) || s == @selector(autorelease) || s == @selector(dealloc)) _MXERaise(NSInvalidArgumentException, @"%s is not for other programs", sel_getName(s));
  NSMethodSignature *own = [target methodSignatureForSelector:s]; if (!own) _MXERaise(NSInvalidArgumentException, @"-[%s %s]: unrecognized selector sent by another program", object_getClassName(target), sel_getName(s));
  NSUInteger n = [m numberOfArguments]; BOOL fits = n == [own numberOfArguments] && n >= 2 && same([m methodReturnType], [own methodReturnType]); for (NSUInteger k = 0; fits && k < n; k++) fits = same([m getArgumentTypeAtIndex:k], [own getArgumentTypeAtIndex:k]);
  if (!fits) _MXERaise(NSInvalidArgumentException, @"-[%s %s]: the other program sends other types", object_getClassName(target), sel_getName(s));
  NSInvocation *i = [NSInvocation invocationWithMethodSignature:m]; [i setTarget:target]; [i setSelector:s]; uint8_t v[1024]; char inner[512];
  for (NSUInteger k = 2; k < n; k++) {
    const char *t = [m getArgumentTypeAtIndex:k]; NSUInteger size; NSGetSizeAndAlignment(plain(t), &size, NULL); if (size > sizeof v) refuse(t); memset(v, 0, 16);
    if (*plain(t) != '^') [self _take:v type:t from:r];
    else { uint8_t set; take(r, &set, 1); void *to = NULL; if (set) { pointee(t, inner, sizeof inner); NSGetSizeAndAlignment(plain(inner), &size, NULL); to = [[NSMutableData dataWithLength:MAX(size, 16ul)] mutableBytes]; if (goes(t)) [self _take:to type:inner from:r]; } memcpy(v, &to, 8); }
    [i setArgument:v atIndex:(NSInteger)k];
  }
  if ([m methodReturnLength] > sizeof v || *plain([m methodReturnType]) == '^') refuse([m methodReturnType]);
  [i invoke]; if (*silent) return;
  put_number(b, 0); [i getReturnValue:v]; [self _put:v type:[m methodReturnType] in:b];
  for (NSUInteger k = 2; k < n; k++) { const char *t = [m getArgumentTypeAtIndex:k]; if (*plain(t) != '^' || !returns(t)) continue; void *to; [i getArgument:&to atIndex:(NSInteger)k]; if (to) [self _put:to type:pointee(t, inner, sizeof inner) in:b]; }
}
@end

// ---- Objects of the other program

static NSMethodSignature *of_protocol(Protocol *p, SEL s) {
  if (!p) return nil; for (int i = 0; i < 2; i++) { struct objc_method_description d = protocol_getMethodDescription(p, s, !i, YES); if (d.types) return [NSMethodSignature signatureWithObjCTypes:d.types]; } return nil;
}
@implementation NSDistantObject
- (id)_initWith:(NSConnection *)c number:(uint64_t)n { _connection = [c retain]; _number = n; return self; }
- (void)dealloc { [_connection _gone:self]; [_connection release]; [super dealloc]; }
- (NSConnection *)_link { return _connection; }
- (NSConnection *)connectionForProxy { return _connection; }
- (void)setProtocolForProxy:(Protocol *)p { _protocol = p; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s {
  NSMethodSignature *m = of_protocol(_protocol, s); if (!m) m = [NSObject instanceMethodSignatureForSelector:s]; if (m) return m;
  NSMutableData *d = [NSMutableData data]; put_number(d, _number); put_text(d, sel_getName(s)); MXEParcel *f = [_connection _ask:DESCRIBE body:d wait:YES]; Reader r = {_connection, [f->body bytes], (const uint8_t *)[f->body bytes] + [f->body length]};
  if (take_number(&r)) return nil; const char *t = take_text(&r); return *t ? [NSMethodSignature signatureWithObjCTypes:t] : nil;
}
- (void)forwardInvocation:(NSInvocation *)i { [_connection _send:i to:_number]; }
- (void)doesNotRecognizeSelector:(SEL)s { _MXERaise(NSInvalidArgumentException, @"-[NSDistantObject %s]: the other program does not know this message", sel_getName(s)); }
- (NSString *)description { return [NSString stringWithFormat:@"<NSDistantObject: %p>", self]; }
@end

@implementation NSProtocolChecker
+ (instancetype)protocolCheckerWithTarget:(NSObject *)t protocol:(Protocol *)p { return [[[self alloc] initWithTarget:t protocol:p] autorelease]; }
- (id)initWithTarget:(NSObject *)t protocol:(Protocol *)p { _target = [t retain]; _protocol = p; return self; }
- (void)dealloc { [_target release]; [super dealloc]; }
- (Protocol *)protocol { return _protocol; } - (NSObject *)target { return _target; }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { NSMethodSignature *m = of_protocol(_protocol, s); return m ? m : [NSObject instanceMethodSignatureForSelector:s]; }
- (void)forwardInvocation:(NSInvocation *)i {
  if (!of_protocol(_protocol, [i selector]) && ![NSObject instancesRespondToSelector:[i selector]]) _MXERaise(NSInvalidArgumentException, @"*** -[NSProtocolChecker forwardInvocation:]: %s is not in the protocol", sel_getName([i selector]));
  [i invokeWithTarget:_target]; if (*plain([[i methodSignature] methodReturnType]) == '@') { id r; [i getReturnValue:&r]; if (r == _target) { r = self; [i setReturnValue:&r]; } }
}
- (void)doesNotRecognizeSelector:(SEL)s { _MXERaise(NSInvalidArgumentException, @"*** %s is not in the protocol of this object", sel_getName(s)); }
@end
