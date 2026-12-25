// CFFileDescriptor: a run loop hears when a file can be read or written. Each notice comes once and is asked for again.
#import "private.h"
#include "filedescriptor.h"
#include <dispatch/dispatch.h>
typedef struct { CFIndex version; void *info; void *(*retain)(void *); void (*release)(void *); CFStringRef (*describe)(void *); } Context;
@interface MXEFileDescriptor : NSObject { @public int file; Boolean closes; void (*call)(id, CFOptionFlags, void *); Context with; CFRunLoopSourceRef source; dispatch_source_t watch[2]; BOOL runs[2]; CFOptionFlags wanted, ready; NSMutableArray *loops; } @end
#define EACH for (int i = 0; i < 2; i++)
static void tell(void *info) {
  MXEFileDescriptor *d = info; CFOptionFlags now; @synchronized(d) { now = d->ready & d->wanted; d->ready &= ~now; d->wanted &= ~now; } if (now && d->file >= 0 && d->call) d->call(d, now, d->with.info);
}
static void attach(void *info, CFRunLoopRef l, CFStringRef mode) { MXEFileDescriptor *d = info; @synchronized(d) { [d->loops addObject:(id)l]; } }
static void detach(void *info, CFRunLoopRef l, CFStringRef mode) { MXEFileDescriptor *d = info; @synchronized(d) { NSUInteger i = [d->loops indexOfObjectIdenticalTo:(id)l]; if (i != NSNotFound) [d->loops removeObjectAtIndex:i]; } }
@implementation MXEFileDescriptor - (void)dealloc { CFFileDescriptorInvalidate((CFFileDescriptorRef)self); [loops release]; [super dealloc]; } @end

CFTypeID CFFileDescriptorGetTypeID(void) { return CFGetTypeID([[[MXEFileDescriptor alloc] init] autorelease]); }
CFFileDescriptorRef CFFileDescriptorCreate(CFAllocatorRef a, int fd, Boolean closes, CFFileDescriptorCallBack call, const CFFileDescriptorContext *c) {
  if (fd < 0) return NULL; MXEFileDescriptor *d = [[MXEFileDescriptor alloc] init]; d->file = fd; d->closes = closes; d->call = (void *)call; d->loops = [[NSMutableArray alloc] init];
  if (c) { memcpy(&d->with, c, sizeof d->with); if (d->with.retain) d->with.info = d->with.retain(d->with.info); } return (CFFileDescriptorRef)d;
}
int CFFileDescriptorGetNativeDescriptor(CFFileDescriptorRef f) { return ((MXEFileDescriptor *)f)->file; }
Boolean CFFileDescriptorIsValid(CFFileDescriptorRef f) { return ((MXEFileDescriptor *)f)->file >= 0; }
void CFFileDescriptorGetContext(CFFileDescriptorRef f, CFFileDescriptorContext *c) { memcpy(c, &((MXEFileDescriptor *)f)->with, sizeof *c); }
void CFFileDescriptorEnableCallBacks(CFFileDescriptorRef f, CFOptionFlags kinds) {
  MXEFileDescriptor *d = (MXEFileDescriptor *)f; @synchronized(d) {
    if (d->file < 0) return; d->wanted |= kinds & 3;
    EACH if (kinds >> i & 1 && !d->runs[i]) {
      if (!d->watch[i]) {
        d->watch[i] = dispatch_source_create(i ? DISPATCH_SOURCE_TYPE_WRITE : DISPATCH_SOURCE_TYPE_READ, (uintptr_t)d->file, 0, dispatch_get_global_queue(0, 0));
        __block MXEFileDescriptor *own = d; // the source ends before the object does
        dispatch_source_set_event_handler(d->watch[i], ^{ @synchronized(own) { if (own->file < 0 || !own->runs[i]) return; dispatch_suspend(own->watch[i]); own->runs[i] = NO; own->ready |= 1u << i; if (own->source) CFRunLoopSourceSignal(own->source); for (id l in own->loops) CFRunLoopWakeUp((CFRunLoopRef)l); } });
      }
      d->runs[i] = YES; dispatch_resume(d->watch[i]);
    }
  }
}
void CFFileDescriptorDisableCallBacks(CFFileDescriptorRef f, CFOptionFlags kinds) { MXEFileDescriptor *d = (MXEFileDescriptor *)f; @synchronized(d) { d->wanted &= ~kinds; } }
void CFFileDescriptorInvalidate(CFFileDescriptorRef f) {
  MXEFileDescriptor *d = (MXEFileDescriptor *)f; int fd; CFRunLoopSourceRef s; @synchronized(d) {
    fd = d->file; d->file = -1; s = d->source; d->source = NULL; if (fd < 0) return;
    EACH if (d->watch[i]) { int file = !i && d->closes ? fd : -1; if (file >= 0) { fd = -1; dispatch_source_set_cancel_handler(d->watch[i], ^{ close(file); }); } dispatch_source_cancel(d->watch[i]); if (!d->runs[i]) dispatch_resume(d->watch[i]); dispatch_release(d->watch[i]); d->watch[i] = NULL; }
  }
  if (fd >= 0 && d->closes) close(fd); if (s) { CFRunLoopSourceInvalidate(s); CFRelease(s); } if (d->with.release) d->with.release(d->with.info); d->with.info = NULL; d->with.release = NULL;
}
CFRunLoopSourceRef CFFileDescriptorCreateRunLoopSource(CFAllocatorRef a, CFFileDescriptorRef f, CFIndex order) {
  MXEFileDescriptor *d = (MXEFileDescriptor *)f; if (d->file < 0) return NULL;
  if (!d->source) { CFRunLoopSourceContext c = {.info = d, .perform = tell, .schedule = attach, .cancel = detach}; d->source = CFRunLoopSourceCreate(a, order, &c); }
  return (CFRunLoopSourceRef)CFRetain(d->source);
}
