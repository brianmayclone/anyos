// NSStream, NSInputStream and NSOutputStream.
#import "private.h"
#include <CFStreamPriv.h>
#include <CFStreamAbstract.h>
#define AUTO(o) [(id)(o) autorelease]

NSStreamPropertyKey const NSStreamDataWrittenToMemoryStreamKey = @"kCFStreamPropertyDataWritten", NSStreamFileCurrentOffsetKey = @"kCFStreamPropertyFileCurrentOffset", NSStreamSocketSecurityLevelKey = @"kCFStreamPropertySocketSecurityLevel",
    NSStreamSOCKSProxyConfigurationKey = @"kCFStreamPropertySOCKSProxy", NSStreamNetworkServiceType = @"kCFStreamNetworkServiceType";
NSString *const NSStreamSocketSecurityLevelNone = @"kCFStreamSocketSecurityLevelNone", *const NSStreamSocketSecurityLevelSSLv2 = @"kCFStreamSocketSecurityLevelSSLv2", *const NSStreamSocketSecurityLevelSSLv3 = @"kCFStreamSocketSecurityLevelSSLv3",
    *const NSStreamSocketSecurityLevelTLSv1 = @"kCFStreamSocketSecurityLevelTLSv1", *const NSStreamSocketSecurityLevelNegotiatedSSL = @"kCFStreamSocketSecurityLevelNegotiatedSSL",
    *const NSStreamSocketSSLErrorDomain = @"NSStreamSocketSSLErrorDomain", *const NSStreamSOCKSErrorDomain = @"NSStreamSOCKSErrorDomain";

@interface __NSCFInputStream : NSInputStream
@end
@interface __NSCFOutputStream : NSOutputStream
@end
@interface MXEPlaceholderInputStream : NSInputStream
@end
@interface MXEPlaceholderOutputStream : NSOutputStream
@end

@implementation NSStream
- (void)open { _MXEAbstract(self, _cmd); }
- (void)close { _MXEAbstract(self, _cmd); }
- (id<NSStreamDelegate>)delegate { return nil; }
- (void)setDelegate:(id<NSStreamDelegate>)d {}
- (id)propertyForKey:(NSString *)k { return nil; }
- (BOOL)setProperty:(id)p forKey:(NSString *)k { return NO; }
- (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m {}
- (void)removeFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m {}
- (NSStreamStatus)streamStatus { _MXEAbstract(self, _cmd); }
- (NSError *)streamError { return nil; }
- (CFStreamError)_cfStreamError { NSError *e = [self streamError]; CFStreamError r = {0, 0}; if (e) { r.domain = [[e domain] isEqualToString:NSPOSIXErrorDomain] ? kCFStreamErrorDomainPOSIX : kCFStreamErrorDomainCustom; r.error = (SInt32)[e code]; } return r; }
@end
@implementation NSInputStream
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSInputStream class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderInputStream class], 0); return p; }
- (id)initWithData:(NSData *)d { return [super init]; }
- (id)initWithURL:(NSURL *)u { return [super init]; }
- (CFTypeID)_cfTypeID { return CFReadStreamGetTypeID(); }
- (NSInteger)read:(uint8_t *)b maxLength:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (BOOL)getBuffer:(uint8_t **)b length:(NSUInteger *)n { return NO; }
- (BOOL)hasBytesAvailable { return YES; }
@end
@implementation NSOutputStream
+ (id)allocWithZone:(NSZone *)z { static id p; if (self != [NSOutputStream class]) return [super allocWithZone:z]; if (!p) p = class_createInstance([MXEPlaceholderOutputStream class], 0); return p; }
- (id)init { return [super init]; }
- (id)initToMemory { return [super init]; }
- (id)initToBuffer:(uint8_t *)b capacity:(NSUInteger)n { return [super init]; }
- (id)initWithURL:(NSURL *)u append:(BOOL)a { return [super init]; }
- (CFTypeID)_cfTypeID { return CFWriteStreamGetTypeID(); }
- (NSInteger)write:(const uint8_t *)b maxLength:(NSUInteger)n { _MXEAbstract(self, _cmd); }
- (BOOL)hasSpaceAvailable { return YES; }
@end
@implementation MXEPlaceholderInputStream
PLACEHOLDER_OBJECT
- (id)initWithData:(NSData *)d { CHECK_NIL(d); return (id)CFReadStreamCreateWithData(DEFAULT, (CFDataRef)d); }
- (id)initWithURL:(NSURL *)u { return [u isFileURL] ? (id)CFReadStreamCreateWithFile(DEFAULT, (CFURLRef)u) : nil; }
@end
@implementation MXEPlaceholderOutputStream
PLACEHOLDER_OBJECT
- (id)init { return [self initToMemory]; }
- (id)initToMemory { return (id)CFWriteStreamCreateWithAllocatedBuffers(DEFAULT, DEFAULT); }
- (id)initToBuffer:(uint8_t *)b capacity:(NSUInteger)n { return (id)CFWriteStreamCreateWithBuffer(DEFAULT, b, (CFIndex)n); }
- (id)initWithURL:(NSURL *)u append:(BOOL)a {
  CFWriteStreamRef s = [u isFileURL] ? CFWriteStreamCreateWithFile(DEFAULT, (CFURLRef)u) : NULL;
  if (s && a) CFWriteStreamSetProperty(s, kCFStreamPropertyAppendToFile, kCFBooleanTrue);
  return (id)s;
}
@end

// The client of the CF stream is the delegate. It is not retained.
enum { EVENTS = kCFStreamEventOpenCompleted | kCFStreamEventHasBytesAvailable | kCFStreamEventCanAcceptBytes | kCFStreamEventErrorOccurred | kCFStreamEventEndEncountered };
static void tell(id stream, CFStreamEventType e, void *info) { id d = (id)info; if ([d respondsToSelector:@selector(stream:handleEvent:)]) [d stream:stream handleEvent:(NSStreamEvent)e]; }
static void read_event(CFReadStreamRef s, CFStreamEventType e, void *info) { tell((id)s, e, info); }
static void write_event(CFWriteStreamRef s, CFStreamEventType e, void *info) { tell((id)s, e, info); }
#define STREAM(kind, Kind, ref) \
  CF_OBJECT \
  - (void)open { CF##Kind##StreamOpen(ref); } \
  - (void)close { CF##Kind##StreamClose(ref); } \
  - (id)delegate { id d = (id)_CF##Kind##StreamGetClient(ref); return d ? d : self; } \
  - (void)setDelegate:(id)d { CFStreamClientContext c = {0, d, NULL, NULL, NULL}; CF##Kind##StreamSetClient(ref, d ? EVENTS : 0, d ? kind##_event : NULL, d ? &c : NULL); } \
  - (id)propertyForKey:(NSString *)k { return AUTO(CF##Kind##StreamCopyProperty(ref, (CFStringRef)k)); } \
  - (BOOL)setProperty:(id)p forKey:(NSString *)k { return CF##Kind##StreamSetProperty(ref, (CFStringRef)k, (CFTypeRef)p); } \
  - (void)scheduleInRunLoop:(NSRunLoop *)l forMode:(NSString *)m { CF##Kind##StreamScheduleWithRunLoop(ref, [l getCFRunLoop], (CFStringRef)m); } \
  - (void)removeFromRunLoop:(NSRunLoop *)l forMode:(NSString *)m { CF##Kind##StreamUnscheduleFromRunLoop(ref, [l getCFRunLoop], (CFStringRef)m); } \
  - (NSStreamStatus)streamStatus { CFStreamStatus s = CF##Kind##StreamGetStatus(ref); return s == kCFStreamStatusError ? NSStreamStatusError : (NSStreamStatus)s; } \
  - (NSError *)streamError { return AUTO(CF##Kind##StreamCopyError(ref)); }
@implementation __NSCFInputStream
STREAM(read, Read, ((CFReadStreamRef)self))
- (NSInteger)read:(uint8_t *)b maxLength:(NSUInteger)n { return CFReadStreamRead((CFReadStreamRef)self, b, (CFIndex)n); }
- (BOOL)getBuffer:(uint8_t **)b length:(NSUInteger *)n { CFIndex got = 0; const UInt8 *p = CFReadStreamGetBuffer((CFReadStreamRef)self, 0, &got); if (!p || got <= 0) return NO; *b = (uint8_t *)p; *n = (NSUInteger)got; return YES; }
- (BOOL)hasBytesAvailable { return CFReadStreamHasBytesAvailable((CFReadStreamRef)self); }
@end
@implementation __NSCFOutputStream
STREAM(write, Write, ((CFWriteStreamRef)self))
- (NSInteger)write:(const uint8_t *)b maxLength:(NSUInteger)n { return CFWriteStreamWrite((CFWriteStreamRef)self, b, (CFIndex)n); }
- (BOOL)hasSpaceAvailable { return CFWriteStreamCanAcceptBytes((CFWriteStreamRef)self); }
@end

static void hand_out(CFReadStreamRef r, CFWriteStreamRef w, NSInputStream **i, NSOutputStream **o) {
  [(id)r autorelease]; [(id)w autorelease];
  if (i) *i = (NSInputStream *)r;
  if (o) *o = (NSOutputStream *)w;
}
@implementation NSStream (NSSocketStreamCreationExtensions)
+ (void)getStreamsToHostWithName:(NSString *)h port:(NSInteger)p inputStream:(NSInputStream **)i outputStream:(NSOutputStream **)o {
  CFReadStreamRef r = NULL; CFWriteStreamRef w = NULL; CFStreamCreatePairWithSocketToHost(DEFAULT, (CFStringRef)h, (UInt32)p, i ? &r : NULL, o ? &w : NULL); hand_out(r, w, i, o);
}
+ (void)getBoundStreamsWithBufferSize:(NSUInteger)n inputStream:(NSInputStream **)i outputStream:(NSOutputStream **)o { CFReadStreamRef r = NULL; CFWriteStreamRef w = NULL; CFStreamCreateBoundPair(DEFAULT, &r, &w, (CFIndex)n); hand_out(r, w, i, o); }
@end
@implementation NSInputStream (NSInputStreamExtensions)
- (id)initWithFileAtPath:(NSString *)p { return [self initWithURL:p ? [NSURL fileURLWithPath:p isDirectory:NO] : nil]; }
+ (id)inputStreamWithData:(NSData *)d { return [[[self alloc] initWithData:d] autorelease]; }
+ (id)inputStreamWithFileAtPath:(NSString *)p { return [[[self alloc] initWithFileAtPath:p] autorelease]; }
+ (id)inputStreamWithURL:(NSURL *)u { return [[[self alloc] initWithURL:u] autorelease]; }
@end
@implementation NSOutputStream (NSOutputStreamExtensions)
- (id)initToFileAtPath:(NSString *)p append:(BOOL)a { return [self initWithURL:p ? [NSURL fileURLWithPath:p isDirectory:NO] : nil append:a]; }
+ (id)outputStreamToMemory { return [[[self alloc] initToMemory] autorelease]; }
+ (id)outputStreamToBuffer:(uint8_t *)b capacity:(NSUInteger)n { return [[[self alloc] initToBuffer:b capacity:n] autorelease]; }
+ (id)outputStreamToFileAtPath:(NSString *)p append:(BOOL)a { return [[[self alloc] initToFileAtPath:p append:a] autorelease]; }
+ (id)outputStreamWithURL:(NSURL *)u append:(BOOL)a { return [[[self alloc] initWithURL:u append:a] autorelease]; }
@end

// ---- Two streams that belong together: one reads what the other wrote.
// The open CoreFoundation does not contain them.

#include <pthread.h>
struct Pair {
  pthread_mutex_t lock; pthread_cond_t changed; int users;
  uint8_t *bytes; CFIndex size, start, used; BOOL no_writer, no_reader;
  CFReadStreamRef reader; CFWriteStreamRef writer; // not retained
};
static void pair_free(struct Pair *p) {
  pthread_mutex_lock(&p->lock); int left = --p->users; pthread_mutex_unlock(&p->lock);
  if (left) return;
  pthread_mutex_destroy(&p->lock); pthread_cond_destroy(&p->changed); free(p->bytes); free(p);
}
// Events are sent without the lock, because a delegate may use the streams.
static void tell_reader(struct Pair *p, CFStreamEventType e) {
  pthread_mutex_lock(&p->lock); CFReadStreamRef s = p->reader ? (CFReadStreamRef)_CFTryRetain(p->reader) : NULL; pthread_mutex_unlock(&p->lock);
  if (s) { CFReadStreamSignalEvent(s, e, NULL); CFRelease(s); }
}
static void tell_writer(struct Pair *p, CFStreamEventType e) {
  pthread_mutex_lock(&p->lock); CFWriteStreamRef s = p->writer ? (CFWriteStreamRef)_CFTryRetain(p->writer) : NULL; pthread_mutex_unlock(&p->lock);
  if (s) { CFWriteStreamSignalEvent(s, e, NULL); CFRelease(s); }
}
static void *reader_create(CFReadStreamRef s, void *info) { struct Pair *p = info; p->reader = s; return p; }
static void *writer_create(CFWriteStreamRef s, void *info) { struct Pair *p = info; p->writer = s; return p; }
static Boolean reader_open(CFReadStreamRef s, CFErrorRef *e, Boolean *done, void *info) { *done = true; return true; }
static Boolean writer_open(CFWriteStreamRef s, CFErrorRef *e, Boolean *done, void *info) { *done = true; return true; }
static CFIndex reader_read(CFReadStreamRef s, UInt8 *to, CFIndex n, CFErrorRef *e, Boolean *end, void *info) {
  struct Pair *p = info; pthread_mutex_lock(&p->lock);
  while (!p->used && !p->no_writer) pthread_cond_wait(&p->changed, &p->lock);
  n = MIN(n, p->used); CFIndex first = MIN(n, p->size - p->start);
  memcpy(to, p->bytes + p->start, (size_t)first); memcpy(to + first, p->bytes, (size_t)(n - first));
  p->start = (p->start + n) % p->size; p->used -= n;
  BOOL more = p->used > 0; *end = !more && p->no_writer;
  pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock);
  if (n) tell_writer(p, kCFStreamEventCanAcceptBytes);
  if (more) tell_reader(p, kCFStreamEventHasBytesAvailable);
  return n;
}
static CFIndex writer_write(CFWriteStreamRef s, const UInt8 *from, CFIndex n, CFErrorRef *e, void *info) {
  struct Pair *p = info; pthread_mutex_lock(&p->lock);
  while (p->used == p->size && !p->no_reader) pthread_cond_wait(&p->changed, &p->lock);
  if (p->no_reader) { pthread_mutex_unlock(&p->lock); *e = CFErrorCreate(DEFAULT, kCFErrorDomainPOSIX, 32, NULL); return -1; } // EPIPE
  n = MIN(n, p->size - p->used); CFIndex at = (p->start + p->used) % p->size, first = MIN(n, p->size - at);
  memcpy(p->bytes + at, from, (size_t)first); memcpy(p->bytes, from + first, (size_t)(n - first));
  p->used += n; BOOL room = p->used < p->size;
  pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock);
  if (n) tell_reader(p, kCFStreamEventHasBytesAvailable);
  if (room) tell_writer(p, kCFStreamEventCanAcceptBytes);
  return n;
}
static Boolean reader_ready(CFReadStreamRef s, CFErrorRef *e, void *info) { struct Pair *p = info; pthread_mutex_lock(&p->lock); BOOL r = p->used || p->no_writer; pthread_mutex_unlock(&p->lock); return r; }
static Boolean writer_ready(CFWriteStreamRef s, CFErrorRef *e, void *info) { struct Pair *p = info; pthread_mutex_lock(&p->lock); BOOL r = p->used < p->size || p->no_reader; pthread_mutex_unlock(&p->lock); return r; }
static void reader_close(CFReadStreamRef s, void *info) { struct Pair *p = info; pthread_mutex_lock(&p->lock); p->no_reader = YES; pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock); tell_writer(p, kCFStreamEventCanAcceptBytes); }
static void writer_close(CFWriteStreamRef s, void *info) {
  struct Pair *p = info; pthread_mutex_lock(&p->lock); p->no_writer = YES; BOOL empty = !p->used; pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock);
  tell_reader(p, empty ? kCFStreamEventEndEncountered : kCFStreamEventHasBytesAvailable);
}
static void reader_end(CFReadStreamRef s, void *info) { struct Pair *p = info; pthread_mutex_lock(&p->lock); p->reader = NULL; p->no_reader = YES; pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock); pair_free(p); }
static void writer_end(CFWriteStreamRef s, void *info) { struct Pair *p = info; pthread_mutex_lock(&p->lock); p->writer = NULL; p->no_writer = YES; pthread_cond_broadcast(&p->changed); pthread_mutex_unlock(&p->lock); pair_free(p); }
static void reader_schedule(CFReadStreamRef s, CFRunLoopRef l, CFStringRef m, void *info) { CFErrorRef e = NULL; if (reader_ready(s, &e, info)) CFReadStreamSignalEvent(s, kCFStreamEventHasBytesAvailable, NULL); }
static void writer_schedule(CFWriteStreamRef s, CFRunLoopRef l, CFStringRef m, void *info) { CFErrorRef e = NULL; if (writer_ready(s, &e, info)) CFWriteStreamSignalEvent(s, kCFStreamEventCanAcceptBytes, NULL); }
static void reader_unschedule(CFReadStreamRef s, CFRunLoopRef l, CFStringRef m, void *info) {}
static void writer_unschedule(CFWriteStreamRef s, CFRunLoopRef l, CFStringRef m, void *info) {}

void CFStreamCreateBoundPair(CFAllocatorRef a, CFReadStreamRef *r, CFWriteStreamRef *w, CFIndex size) {
  static const CFReadStreamCallBacks reader = {.version = 2, .create = reader_create, .finalize = reader_end, .open = reader_open, .read = reader_read, .canRead = reader_ready, .close = reader_close, .schedule = reader_schedule, .unschedule = reader_unschedule};
  static const CFWriteStreamCallBacks writer = {.version = 2, .create = writer_create, .finalize = writer_end, .open = writer_open, .write = writer_write, .canWrite = writer_ready, .close = writer_close, .schedule = writer_schedule, .unschedule = writer_unschedule};
  struct Pair *p = calloc(1, sizeof *p); if (!p || !(p->bytes = malloc((size_t)(size = MAX(size, 1))))) abort();
  pthread_mutex_init(&p->lock, NULL); pthread_cond_init(&p->changed, NULL); p->size = size; p->users = 2;
  *r = CFReadStreamCreate(a, &reader, p); *w = CFWriteStreamCreate(a, &writer, p);
}
