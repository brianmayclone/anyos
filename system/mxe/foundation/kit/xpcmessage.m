// Messages between processes: their form on the socket and their arguments.
#import "xpc.h"
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>

// ---- objects that cannot be archived: numbers stand for them

@interface MXEToken : NSObject <NSSecureCoding> { @public NSInteger _number; int _what; } // a file, an endpoint, an exported object
@end
enum { TOKEN_FILE, TOKEN_ENDPOINT, TOKEN_OBJECT };
@implementation MXEToken
+ (BOOL)supportsSecureCoding { return YES; }
+ (id)token:(int)what number:(NSInteger)n {
  MXEToken *t = [[[self alloc] init] autorelease];
  t->_what = what;
  t->_number = n;
  return t;
}
- (void)encodeWithCoder:(NSCoder *)c {
  [c encodeInteger:_number forKey:@"n"];
  [c encodeInt:_what forKey:@"w"];
}
- (id)initWithCoder:(NSCoder *)c {
  if ((self = [super init])) {
    _number = [c decodeIntegerForKey:@"n"];
    _what = [c decodeIntForKey:@"w"];
  }
  return self;
}
@end

@implementation MXEXPCParcel
- (id)init {
  if ((self = [super init])) _handles = [[NSMutableArray alloc] init];
  return self;
}
- (void)dealloc {
  [_handles release];
  [super dealloc];
}
- (id)archiver:(NSKeyedArchiver *)a willEncodeObject:(id)o {
  int file = -1, what = TOKEN_FILE;
  if ([o isKindOfClass:[NSFileHandle class]]) file = [o fileDescriptor];
  else if ([o isKindOfClass:[NSXPCListenerEndpoint class]]) file = [o _control], what = TOKEN_ENDPOINT;
  else return o;
  int copy = fcntl(file, F_DUPFD_CLOEXEC, 3);
  if (copy < 0) return nil;
  [_handles addObject:[[[NSFileHandle alloc] initWithFileDescriptor:copy closeOnDealloc:YES] autorelease]];
  return [MXEToken token:what number:(NSInteger)[_handles count] - 1];
}
- (id)unarchiver:(NSKeyedUnarchiver *)u didDecodeObject:(id)o {
  if (![o isKindOfClass:[MXEToken class]]) return [o retain];
  MXEToken *t = o;
  if (t->_what == TOKEN_OBJECT) return [o retain];
  if (t->_number < 0 || t->_number >= (NSInteger)[_handles count]) return nil;
  NSFileHandle *h = [_handles objectAtIndex:(NSUInteger)t->_number];
  if (t->_what == TOKEN_FILE) return [h retain];
  return [[NSXPCListenerEndpoint alloc] _initWithControl:fcntl([h fileDescriptor], F_DUPFD_CLOEXEC, 3)];
}
@end

// ---- the socket

typedef struct { uint32_t magic, length, files; } Head;
#define MAGIC 0x4350584d
#define LARGEST (256u << 20)

void _MXEPair(int ends[2]) {
  if (socketpair(AF_UNIX, SOCK_STREAM, 0, ends)) {
    ends[0] = ends[1] = -1;
    return;
  }
  for (int i = 0; i < 2; i++) fcntl(ends[i], F_SETFD, FD_CLOEXEC);
}
static BOOL put(int s, const void *data, size_t n) {
  const char *p = data;
  while (n) {
    ssize_t r = send(s, p, n, MSG_NOSIGNAL);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return NO;
    p += r;
    n -= (size_t)r;
  }
  return YES;
}
static BOOL get(int s, void *data, size_t n) {
  char *p = data;
  while (n) {
    ssize_t r = recv(s, p, n, 0);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return NO;
    p += r;
    n -= (size_t)r;
  }
  return YES;
}
typedef union { struct cmsghdr head; char room[CMSG_SPACE(sizeof(int))]; } Control;
BOOL _MXESendDescriptor(int control, int descriptor, int number) {
  Control c;
  memset(&c, 0, sizeof c);
  c.head.cmsg_len = CMSG_LEN(sizeof(int));
  c.head.cmsg_level = SOL_SOCKET;
  c.head.cmsg_type = SCM_RIGHTS;
  memcpy(CMSG_DATA(&c.head), &descriptor, sizeof(int));
  struct iovec part = {&number, sizeof number};
  struct msghdr m = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = CMSG_SPACE(sizeof(int))};
  ssize_t r;
  while ((r = sendmsg(control, &m, MSG_NOSIGNAL)) < 0 && errno == EINTR);
  return r == sizeof number;
}
int _MXEReceiveDescriptor(int control, int *number) {
  Control c;
  memset(&c, 0, sizeof c);
  int n = 0, d = -1;
  struct iovec part = {&n, sizeof n};
  struct msghdr m = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = &c, .msg_controllen = sizeof c};
  ssize_t r;
  while ((r = recvmsg(control, &m, 0)) < 0 && errno == EINTR);
  if (r <= 0) return -1;
  if (m.msg_controllen >= CMSG_LEN(sizeof(int)) && c.head.cmsg_type == SCM_RIGHTS) memcpy(&d, CMSG_DATA(&c.head), sizeof d);
  if (d < 0) return -1;
  fcntl(d, F_SETFD, FD_CLOEXEC);
  if (number) *number = n;
  return d;
}

BOOL _MXESend(int s, NSDictionary *message, MXEXPCParcel *parcel) {
  NSKeyedArchiver *a = [[[NSKeyedArchiver alloc] initRequiringSecureCoding:NO] autorelease];
  [a setDelegate:(id)parcel];
  [a encodeObject:message forKey:@"m"];
  [a finishEncoding];
  NSData *d = [a encodedData];
  if ([d length] > LARGEST) return NO;
  Head h = {MAGIC, (uint32_t)[d length], (uint32_t)[parcel->_handles count]};
  if (!put(s, &h, sizeof h) || !put(s, [d bytes], [d length])) return NO;
  for (NSFileHandle *f in parcel->_handles)
    if (!_MXESendDescriptor(s, [f fileDescriptor], 0)) return NO;
  return YES;
}
NSDictionary *_MXEReceive(int s, MXEXPCParcel *parcel) {
  Head h;
  if (!get(s, &h, sizeof h) || h.magic != MAGIC || h.length > LARGEST || h.files > 1024) return nil;
  NSMutableData *d = [NSMutableData dataWithLength:h.length];
  if (!get(s, [d mutableBytes], h.length)) return nil;
  for (uint32_t i = 0; i < h.files; i++) {
    int f = _MXEReceiveDescriptor(s, NULL);
    if (f < 0) return nil;
    [parcel->_handles addObject:[[[NSFileHandle alloc] initWithFileDescriptor:f closeOnDealloc:YES] autorelease]];
  }
  NSKeyedUnarchiver *u = [[[NSKeyedUnarchiver alloc] initForReadingFromData:d error:NULL] autorelease];
  [u setRequiresSecureCoding:NO];
  [u setDelegate:(id)parcel];
  id m = [u decodeObjectForKey:@"m"];
  [u finishDecoding];
  return [m isKindOfClass:[NSDictionary class]] ? m : nil;
}

// ---- arguments

static char kind_of(const char **type) {
  const char *t = *type;
  while (strchr("rnNoORV", *t) && *t) t++;
  *type = t;
  return *t;
}
static NSString *name(NSUInteger n) { return [NSString stringWithFormat:@"%lu", (unsigned long)n]; }

NSDictionary *_MXEPack(NSInvocation *i, NSUInteger first, NSXPCInterface *kind, SEL s, BOOL ofReply, NSXPCConnection *c, id *reply) {
  NSMethodSignature *m = [i methodSignature];
  NSMutableDictionary *all = [NSMutableDictionary dictionary];
  for (NSUInteger n = first; n < [m numberOfArguments]; n++) {
    const char *t = [m getArgumentTypeAtIndex:n];
    char k = kind_of(&t);
    id v = nil;
    if (k == '@') {
      [i getArgument:&v atIndex:(NSInteger)n];
      if (t[1] == '?') {
        if (reply) *reply = v;
        continue;
      }
      NSXPCInterface *other = [kind interfaceForSelector:s argumentIndex:n - first ofReply:ofReply];
      if (v && other) v = [MXEToken token:TOKEN_OBJECT number:(NSInteger)[c _export:v as:other]];
    } else if (k == '#') {
      Class x = Nil;
      [i getArgument:&x atIndex:(NSInteger)n];
      v = NSStringFromClass(x);
    } else if (k == ':') {
      SEL x = NULL;
      [i getArgument:&x atIndex:(NSInteger)n];
      v = NSStringFromSelector(x);
    } else if (k == '*') {
      char *x = NULL;
      [i getArgument:&x atIndex:(NSInteger)n];
      v = x ? [NSData dataWithBytes:x length:strlen(x) + 1] : nil;
    } else if (k == '^') {
      continue; // an address means nothing on the other side
    } else {
      NSUInteger size = 0;
      NSGetSizeAndAlignment(t, &size, NULL);
      NSMutableData *d = [NSMutableData dataWithLength:size];
      [i getArgument:[d mutableBytes] atIndex:(NSInteger)n];
      v = d;
    }
    if (v) [all setObject:v forKey:name(n - first)];
  }
  return all;
}

void _MXEUnpack(NSDictionary *all, NSInvocation *i, NSUInteger first, NSXPCInterface *kind, SEL s, BOOL ofReply, NSXPCConnection *c) {
  NSMethodSignature *m = [i methodSignature];
  for (NSUInteger n = first; n < [m numberOfArguments]; n++) {
    const char *t = [m getArgumentTypeAtIndex:n];
    char k = kind_of(&t);
    id v = [all objectForKey:name(n - first)];
    if (!v) continue; // the invocation starts with zeros
    if (k == '@') {
      if (t[1] == '?') continue;
      if ([v isKindOfClass:[MXEToken class]]) {
        NSXPCInterface *other = [kind interfaceForSelector:s argumentIndex:n - first ofReply:ofReply];
        v = other ? [c _remote:(NSUInteger)((MXEToken *)v)->_number as:other] : nil;
      }
      [i setArgument:&v atIndex:(NSInteger)n];
    } else if (k == '#' && [v isKindOfClass:[NSString class]]) {
      Class x = NSClassFromString(v);
      [i setArgument:&x atIndex:(NSInteger)n];
    } else if (k == ':' && [v isKindOfClass:[NSString class]]) {
      SEL x = NSSelectorFromString(v);
      [i setArgument:&x atIndex:(NSInteger)n];
    } else if ([v isKindOfClass:[NSData class]]) {
      NSUInteger size = 0;
      NSGetSizeAndAlignment(t, &size, NULL);
      const char *bytes = [v bytes];
      if (k == '*' && [v length] && !bytes[[v length] - 1]) [i setArgument:&bytes atIndex:(NSInteger)n];
      else if (k != '*' && k != '^' && [v length] == size) [i setArgument:(void *)bytes atIndex:(NSInteger)n];
    }
  }
}
