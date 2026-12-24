// Parts of CoreFoundation that its open version leaves out.
#include "private.h"
#include <CFLogUtilities.h>
#include <CFMachPort.h>
#include <CFRuntime_Internal.h>
#include <mach/mach.h>
#include <pwd.h>
#include <unistd.h>
#include <pthread.h>

CFStringRef CFCopyUserName(void) { struct passwd *p = getpwuid(geteuid()); const char *n = p && p->pw_name ? p->pw_name : getenv("USER"); return CFStringCreateWithCString(kCFAllocatorSystemDefault, n ? n : "user", kCFStringEncodingUTF8); }
void CFLog1(CFLogLevel level, CFStringRef message) { CFLog(level, CFSTR("%@"), message ? message : CFSTR("NULL")); }
Boolean _CFGetCurrentDirectory(char *path, int room) { return getcwd(path, (size_t)room) != NULL; }
int _CFThreadSetName(pthread_t t, const char *name) { return pthread_equal(t, pthread_self()) ? pthread_setname_np(name) : EINVAL; }

// ---- CFMachPort: a port of the kernel with a function for its messages

struct __CFMachPort {
  CFRuntimeBase base; mach_port_t port; bool valid, owns; pthread_mutex_t lock;
  CFMachPortCallBack callout; CFMachPortInvalidationCallBack invalidation; CFMachPortContext context; CFRunLoopSourceRef source;
};
static pthread_mutex_t ports_lock = PTHREAD_MUTEX_INITIALIZER; static CFMutableDictionaryRef ports; // by number, not retained
static CFStringRef port_description(CFTypeRef cf) { CFMachPortRef p = (CFMachPortRef)cf; return CFStringCreateWithFormat(kCFAllocatorSystemDefault, NULL, CFSTR("<CFMachPort %p>{valid = %s, port = %x, source = %p, callout = %p}"), p, p->valid ? "Yes" : "No", p->port, p->source, p->callout); }
static void port_free(CFTypeRef cf) { CFMachPortInvalidate((CFMachPortRef)cf); pthread_mutex_destroy(&((CFMachPortRef)cf)->lock); }
const CFRuntimeClass __CFMachPortClass = {0, "CFMachPort", NULL, NULL, port_free, NULL, NULL, NULL, port_description};
CFTypeID CFMachPortGetTypeID(void) { return _kCFRuntimeIDCFMachPort; }
CFMachPortRef CFMachPortCreateWithPort(CFAllocatorRef allocator, mach_port_t port, CFMachPortCallBack callout, CFMachPortContext *context, Boolean *free_info) {
  if (free_info) *free_info = true;
  if (!port) return NULL;
  pthread_mutex_lock(&ports_lock);
  if (!ports) ports = CFDictionaryCreateMutable(kCFAllocatorSystemDefault, 0, NULL, NULL);
  CFMachPortRef p = (CFMachPortRef)CFDictionaryGetValue(ports, (void *)(uintptr_t)port);
  if (p && (p = (CFMachPortRef)_CFTryRetain(p))) { pthread_mutex_unlock(&ports_lock); return p; }
  p = (CFMachPortRef)_CFRuntimeCreateInstance(allocator, CFMachPortGetTypeID(), sizeof(struct __CFMachPort) - sizeof(CFRuntimeBase), NULL);
  if (p) {
    p->port = port; p->valid = true; p->callout = callout; pthread_mutex_init(&p->lock, NULL);
    if (context) { p->context = *context; if (context->retain) p->context.info = (void *)context->retain(context->info); }
    CFDictionarySetValue(ports, (void *)(uintptr_t)port, p); if (free_info) *free_info = false;
  }
  pthread_mutex_unlock(&ports_lock); return p;
}
CFMachPortRef CFMachPortCreate(CFAllocatorRef allocator, CFMachPortCallBack callout, CFMachPortContext *context, Boolean *free_info) {
  mach_port_t port = 0; if (free_info) *free_info = true;
  if (mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port)) return NULL;
  mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND);
  CFMachPortRef p = CFMachPortCreateWithPort(allocator, port, callout, context, free_info); if (p) p->owns = true; else mach_port_destroy(mach_task_self(), port); return p;
}
mach_port_t CFMachPortGetPort(CFMachPortRef p) { return p->port; }
void CFMachPortGetContext(CFMachPortRef p, CFMachPortContext *context) { *context = p->context; }
Boolean CFMachPortIsValid(CFMachPortRef p) { return p->valid; }
CFMachPortInvalidationCallBack CFMachPortGetInvalidationCallBack(CFMachPortRef p) { return p->invalidation; }
void CFMachPortSetInvalidationCallBack(CFMachPortRef p, CFMachPortInvalidationCallBack f) { if (p->valid) p->invalidation = f; else if (f) f(p, p->context.info); }
void CFMachPortInvalidate(CFMachPortRef p) {
  pthread_mutex_lock(&ports_lock); bool was = p->valid; p->valid = false; if (was && CFDictionaryGetValue(ports, (void *)(uintptr_t)p->port) == p) CFDictionaryRemoveValue(ports, (void *)(uintptr_t)p->port); pthread_mutex_unlock(&ports_lock);
  if (!was) return;
  pthread_mutex_lock(&p->lock); CFRunLoopSourceRef s = p->source; p->source = NULL; pthread_mutex_unlock(&p->lock);
  if (p->invalidation) p->invalidation(p, p->context.info);
  if (s) { CFRunLoopSourceInvalidate(s); CFRelease(s); }
  if (p->context.release) p->context.release(p->context.info); p->context.info = NULL;
  if (p->owns) mach_port_destroy(mach_task_self(), p->port);
}
static mach_port_t source_port(void *info) { return ((CFMachPortRef)info)->port; }
static void *source_perform(void *message, CFIndex size, CFAllocatorRef allocator, void *info) { CFMachPortRef p = info; if (p->valid && p->callout) { CFRetain(p); p->callout(p, message, size, p->context.info); CFRelease(p); } return NULL; }
CFRunLoopSourceRef CFMachPortCreateRunLoopSource(CFAllocatorRef allocator, CFMachPortRef p, CFIndex order) {
  if (!p || !p->valid) return NULL;
  pthread_mutex_lock(&p->lock);
  if (p->source && !CFRunLoopSourceIsValid(p->source)) { CFRelease(p->source); p->source = NULL; }
  if (!p->source) { CFRunLoopSourceContext1 c = {1, p, NULL, NULL, NULL, NULL, NULL, source_port, source_perform}; p->source = CFRunLoopSourceCreate(allocator, order, (CFRunLoopSourceContext *)&c); }
  CFRunLoopSourceRef s = p->source ? (CFRunLoopSourceRef)CFRetain(p->source) : NULL; pthread_mutex_unlock(&p->lock); return s;
}
void __CFMachMessageCheckForAndDestroyUnsentMessage(kern_return_t result, mach_msg_header_t *message) { if (result != KERN_SUCCESS) mach_msg_destroy(message); }

// ---- CFCharacterSet: the same objects as NSCharacterSet

const CFRuntimeClass __CFCharacterSetClass = {0, "CFCharacterSet"};
CFTypeID CFCharacterSetGetTypeID(void) { return _kCFRuntimeIDCFCharacterSet; }
#define SET(s) ((NSCharacterSet *)(s))
#define CHANGE(s) ((NSMutableCharacterSet *)(s))
CFCharacterSetRef CFCharacterSetGetPredefined(CFCharacterSetPredefinedSet which) {
  static CFCharacterSetRef known[16]; static dispatch_once_t once;
  dispatch_once(&once, ^{
    NSCharacterSet *l[16] = {nil, [NSCharacterSet controlCharacterSet], [NSCharacterSet whitespaceCharacterSet], [NSCharacterSet whitespaceAndNewlineCharacterSet], [NSCharacterSet decimalDigitCharacterSet], [NSCharacterSet letterCharacterSet],
      [NSCharacterSet lowercaseLetterCharacterSet], [NSCharacterSet uppercaseLetterCharacterSet], [NSCharacterSet nonBaseCharacterSet], [NSCharacterSet decomposableCharacterSet], [NSCharacterSet alphanumericCharacterSet],
      [NSCharacterSet punctuationCharacterSet], [NSCharacterSet illegalCharacterSet], [NSCharacterSet capitalizedLetterCharacterSet], [NSCharacterSet symbolCharacterSet], [NSCharacterSet newlineCharacterSet]};
    for (int i = 1; i < 16; i++) known[i] = (CFCharacterSetRef)[l[i] retain];
  });
  return which > 0 && which < 16 ? known[which] : NULL;
}
CFCharacterSetRef CFCharacterSetCreateWithCharactersInRange(CFAllocatorRef a, CFRange r) { return (CFCharacterSetRef)[[NSCharacterSet characterSetWithRange:ns_range(r)] retain]; }
CFCharacterSetRef CFCharacterSetCreateWithCharactersInString(CFAllocatorRef a, CFStringRef s) { return (CFCharacterSetRef)[[NSCharacterSet characterSetWithCharactersInString:(NSString *)s] retain]; }
CFCharacterSetRef CFCharacterSetCreateWithBitmapRepresentation(CFAllocatorRef a, CFDataRef d) { return (CFCharacterSetRef)[[NSCharacterSet characterSetWithBitmapRepresentation:(NSData *)d] retain]; }
CFCharacterSetRef CFCharacterSetCreateInvertedSet(CFAllocatorRef a, CFCharacterSetRef s) { return (CFCharacterSetRef)[[SET(s) invertedSet] retain]; }
CFCharacterSetRef CFCharacterSetCreateCopy(CFAllocatorRef a, CFCharacterSetRef s) { return (CFCharacterSetRef)[SET(s) copy]; }
CFMutableCharacterSetRef CFCharacterSetCreateMutable(CFAllocatorRef a) { return (CFMutableCharacterSetRef)[[NSMutableCharacterSet alloc] init]; }
CFMutableCharacterSetRef CFCharacterSetCreateMutableCopy(CFAllocatorRef a, CFCharacterSetRef s) { return (CFMutableCharacterSetRef)[SET(s) mutableCopy]; }
Boolean CFCharacterSetIsSupersetOfSet(CFCharacterSetRef s, CFCharacterSetRef o) { return [SET(s) isSupersetOfSet:SET(o)]; }
Boolean CFCharacterSetHasMemberInPlane(CFCharacterSetRef s, CFIndex plane) { return plane >= 0 && plane < 17 && [SET(s) hasMemberInPlane:(uint8_t)plane]; }
Boolean CFCharacterSetIsCharacterMember(CFCharacterSetRef s, UniChar c) { return [SET(s) longCharacterIsMember:c]; }
Boolean CFCharacterSetIsLongCharacterMember(CFCharacterSetRef s, UTF32Char c) { return [SET(s) longCharacterIsMember:c]; }
CFDataRef CFCharacterSetCreateBitmapRepresentation(CFAllocatorRef a, CFCharacterSetRef s) { return (CFDataRef)[[SET(s) bitmapRepresentation] retain]; }
void CFCharacterSetAddCharactersInRange(CFMutableCharacterSetRef s, CFRange r) { [CHANGE(s) addCharactersInRange:ns_range(r)]; }
void CFCharacterSetRemoveCharactersInRange(CFMutableCharacterSetRef s, CFRange r) { [CHANGE(s) removeCharactersInRange:ns_range(r)]; }
void CFCharacterSetAddCharactersInString(CFMutableCharacterSetRef s, CFStringRef t) { [CHANGE(s) addCharactersInString:(NSString *)t]; }
void CFCharacterSetRemoveCharactersInString(CFMutableCharacterSetRef s, CFStringRef t) { [CHANGE(s) removeCharactersInString:(NSString *)t]; }
void CFCharacterSetUnion(CFMutableCharacterSetRef s, CFCharacterSetRef o) { [CHANGE(s) formUnionWithCharacterSet:SET(o)]; }
void CFCharacterSetIntersect(CFMutableCharacterSetRef s, CFCharacterSetRef o) { [CHANGE(s) formIntersectionWithCharacterSet:SET(o)]; }
void CFCharacterSetInvert(CFMutableCharacterSetRef s) { [CHANGE(s) invert]; }
Boolean CFStringFindCharacterFromSet(CFStringRef s, CFCharacterSetRef set, CFRange r, CFStringCompareFlags o, CFRange *found) {
  NSRange x = [(NSString *)s rangeOfCharacterFromSet:SET(set) options:o & (kCFCompareBackwards | kCFCompareAnchored) range:ns_range(r)];
  if (x.length && found) *found = cf_range(x);
  return x.length != 0;
}

// This process runs programs of one kind of processor.
Boolean CFBundleIsArchitectureLoadable(cpu_type_t type) { return type ==
#if __arm64__
    0x0100000c;
#else
    0x01000007;
#endif
}
