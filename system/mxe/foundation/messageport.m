// CFMessagePort: data for another program by name, with an answer. A message
// holds a number and the data after the header.
#include "private.h"
#include <CFMachPort.h>
#include <CFMessagePort.h>
#include <CFRuntime_Internal.h>
#include <mach/mach.h>
#include <pthread.h>

enum { MARK = 0x43464d50, NO_DATA = -1, MOST = 1 << 28, FIRST_ROOM = 4096 };
typedef struct { mach_msg_header_t head; SInt32 mark, number, size; UInt8 data[]; } Packet;
struct __CFMessagePort {
  CFRuntimeBase base;
  CFStringRef name; bool remote, valid; mach_port_t port;
  CFMachPortRef inside; CFRunLoopSourceRef source; pthread_mutex_t lock;
  CFMessagePortCallBack callout; CFMessagePortInvalidationCallBack invalidation; CFMessagePortContext context;
};
static CFStringRef description(CFTypeRef cf) { CFMessagePortRef p = (CFMessagePortRef)cf; return CFStringCreateWithFormat(NULL, NULL, CFSTR("<CFMessagePort %p>{valid = %s, remote = %s, name = %@}"), p, p->valid ? "Yes" : "No", p->remote ? "Yes" : "No", p->name); }
static void finish(CFTypeRef cf) { CFMessagePortRef p = (CFMessagePortRef)cf; CFMessagePortInvalidate(p); if (p->name) CFRelease(p->name); pthread_mutex_destroy(&p->lock); }
const CFRuntimeClass __CFMessagePortClass = {0, "CFMessagePort", NULL, NULL, finish, NULL, NULL, NULL, description};
CFTypeID CFMessagePortGetTypeID(void) { return _kCFRuntimeIDCFMessagePort; }

static CFMessagePortRef make(CFAllocatorRef a, CFStringRef name, bool remote) {
  CFMessagePortRef p = (CFMessagePortRef)_CFRuntimeCreateInstance(a, CFMessagePortGetTypeID(), sizeof *p - sizeof(CFRuntimeBase), NULL);
  if (!p) return NULL;
  p->remote = remote; p->valid = true; p->name = name ? CFStringCreateCopy(a, name) : NULL; pthread_mutex_init(&p->lock, NULL);
  return p;
}
static bool plain(CFStringRef name, char *out, CFIndex room) { return name && CFStringGetCString(name, out, room, kCFStringEncodingUTF8) && *out; }

// A message with its data. `reply`: a port that the answer goes to, once.
static mach_msg_return_t post(mach_port_t to, mach_msg_bits_t how, mach_port_t reply, SInt32 number, CFDataRef data, bool wait, mach_msg_timeout_t limit) {
  CFIndex n = data ? CFDataGetLength(data) : 0; if (n > MOST) return MACH_SEND_TOO_LARGE;
  size_t size = (sizeof(Packet) + (size_t)n + 3) & ~(size_t)3; Packet *m = calloc(1, size); if (!m) return MACH_SEND_NO_BUFFER;
  m->head = (mach_msg_header_t){.msgh_bits = MACH_MSGH_BITS(how, reply ? MACH_MSG_TYPE_MAKE_SEND_ONCE : 0), .msgh_size = (mach_msg_size_t)size, .msgh_remote_port = to, .msgh_local_port = reply};
  m->mark = MARK; m->number = number; m->size = data ? (SInt32)n : NO_DATA; if (n) memcpy(m->data, CFDataGetBytePtr(data), (size_t)n);
  mach_msg_return_t r = mach_msg(&m->head, MACH_SEND_MSG | (wait ? 0 : MACH_SEND_TIMEOUT), m->head.msgh_size, 0, 0, limit, 0);
  free(m); return r;
}
static CFDataRef contents(const Packet *m, CFIndex size) {
  if (size < (CFIndex)sizeof *m || m->mark != MARK || m->size < 0 || m->size > size - (CFIndex)sizeof *m) return NULL;
  return CFDataCreate(NULL, m->data, m->size);
}
static void arrived(CFMachPortRef inside, void *message, CFIndex size, void *info) {
  CFMessagePortRef p = info; Packet *m = message; mach_port_t reply = m->head.msgh_remote_port; CFDataRef answer = NULL;
  if (p->valid && m->head.msgh_size >= sizeof *m && m->mark == MARK) {
    CFDataRef d = contents(m, m->head.msgh_size); CFRetain(p);
    answer = p->callout ? p->callout(p, m->number, d, p->context.info) : NULL; CFRelease(p); if (d) CFRelease(d);
  }
  if (reply && post(reply, MACH_MSGH_BITS_REMOTE(m->head.msgh_bits), 0, m->number, answer, false, 1000)) mach_port_deallocate(mach_task_self(), reply);
  if (answer) CFRelease(answer);
}

CFMessagePortRef CFMessagePortCreateLocal(CFAllocatorRef a, CFStringRef name, CFMessagePortCallBack callout, CFMessagePortContext *context, Boolean *free_info) {
  char text[256]; mach_port_t port = 0; if (free_info) *free_info = true;
  if (name && (!plain(name, text, sizeof text) || bootstrap_check_in(bootstrap_port, text, &port))) return NULL; // the name is taken
  if (!name && mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port)) return NULL;
  CFMessagePortRef p = make(a, name, false);
  p->port = port; p->callout = callout; if (context) { p->context = *context; if (context->retain) p->context.info = (void *)context->retain(context->info); }
  CFMachPortContext inner = {.info = p}; p->inside = CFMachPortCreateWithPort(a, port, arrived, &inner, NULL);
  if (free_info) *free_info = false;
  return p;
}
CFMessagePortRef CFMessagePortCreateRemote(CFAllocatorRef a, CFStringRef name) {
  char text[256]; mach_port_t port = 0; if (!plain(name, text, sizeof text) || bootstrap_look_up(bootstrap_port, text, &port)) return NULL;
  CFMessagePortRef p = make(a, name, true); p->port = port; return p;
}
Boolean CFMessagePortIsRemote(CFMessagePortRef p) { return p->remote; }
CFStringRef CFMessagePortGetName(CFMessagePortRef p) { return p->name; }
Boolean CFMessagePortSetName(CFMessagePortRef p, CFStringRef name) {
  char text[256]; if (p->remote || !p->valid || p->name || !plain(name, text, sizeof text) || bootstrap_register(bootstrap_port, text, p->port)) return false;
  p->name = CFStringCreateCopy(NULL, name); return true;
}
void CFMessagePortGetContext(CFMessagePortRef p, CFMessagePortContext *c) { *c = p->context; }
Boolean CFMessagePortIsValid(CFMessagePortRef p) {
  // Nobody answers there any more if the port has become a dead name.
  mach_port_type_t kind = 0; if (p->valid && p->remote && (mach_port_type(mach_task_self(), p->port, &kind) || kind & MACH_PORT_TYPE_DEAD_NAME)) CFMessagePortInvalidate(p);
  return p->valid;
}
CFMessagePortInvalidationCallBack CFMessagePortGetInvalidationCallBack(CFMessagePortRef p) { return p->invalidation; }
void CFMessagePortSetInvalidationCallBack(CFMessagePortRef p, CFMessagePortInvalidationCallBack f) { if (p->valid) p->invalidation = f; else if (f) f(p, p->context.info); }
void CFMessagePortInvalidate(CFMessagePortRef p) {
  pthread_mutex_lock(&p->lock); bool was = p->valid; p->valid = false; CFMachPortRef inside = p->inside; CFRunLoopSourceRef s = p->source; p->inside = NULL; p->source = NULL; pthread_mutex_unlock(&p->lock);
  if (!was) return;
  if (p->invalidation) p->invalidation(p, p->context.info);
  if (s) { CFRunLoopSourceInvalidate(s); CFRelease(s); }
  if (inside) { CFMachPortInvalidate(inside); CFRelease(inside); }
  if (p->context.release) p->context.release(p->context.info);
  p->context.info = NULL;
  if (p->remote) mach_port_deallocate(mach_task_self(), p->port); else mach_port_mod_refs(mach_task_self(), p->port, MACH_PORT_RIGHT_RECEIVE, -1);
}
CFRunLoopSourceRef CFMessagePortCreateRunLoopSource(CFAllocatorRef a, CFMessagePortRef p, CFIndex order) {
  if (p->remote) return NULL;
  pthread_mutex_lock(&p->lock);
  if (!p->source && p->inside) p->source = CFMachPortCreateRunLoopSource(a, p->inside, order);
  CFRunLoopSourceRef s = p->source ? (CFRunLoopSourceRef)CFRetain(p->source) : NULL; pthread_mutex_unlock(&p->lock); return s;
}
void CFMessagePortSetDispatchQueue(CFMessagePortRef p, dispatch_queue_t q) {
  if (p->remote || !p->inside || !q) return;
  CFMachPortRef inside = (CFMachPortRef)CFRetain(p->inside); mach_port_t port = p->port; CFRetain(p);
  dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_MACH_RECV, port, 0, q);
  dispatch_source_set_event_handler(s, ^{
    if (!p->valid) { dispatch_source_cancel(s); return; }
    mach_msg_size_t room = FIRST_ROOM; mach_msg_header_t *m = malloc(room); mach_msg_return_t r;
    while ((r = mach_msg(m, MACH_RCV_MSG | MACH_RCV_LARGE | MACH_RCV_TIMEOUT, 0, room, port, 0, 0)) == MACH_RCV_TOO_LARGE) { room = m->msgh_size + MAX_TRAILER_SIZE; m = reallocf(m, room); }
    if (!r) arrived(inside, m, m->msgh_size, p);
    free(m);
  });
  dispatch_source_set_cancel_handler(s, ^{ CFRelease(inside); CFRelease(p); dispatch_release(s); });
  dispatch_resume(s);
}

static mach_msg_timeout_t limit(CFTimeInterval t) { return t <= 0 ? 0 : t >= 4e6 ? 4000000000u : (mach_msg_timeout_t)(t * 1000); }
SInt32 CFMessagePortSendRequest(CFMessagePortRef p, SInt32 number, CFDataRef data, CFTimeInterval send, CFTimeInterval receive, CFStringRef mode, CFDataRef *out) {
  if (out) *out = NULL;
  if (!p->remote || !p->valid) return kCFMessagePortIsInvalid;
  mach_port_t reply = 0; if (mode && mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &reply)) return kCFMessagePortTransportError;
  CFRetain(p); mach_msg_return_t r = post(p->port, MACH_MSG_TYPE_COPY_SEND, reply, number, data, false, limit(send)); SInt32 result = kCFMessagePortSuccess;
  if (r) { result = r == MACH_SEND_TIMED_OUT ? kCFMessagePortSendTimeout : r == MACH_SEND_INVALID_DEST ? kCFMessagePortIsInvalid : kCFMessagePortTransportError; if (r == MACH_SEND_INVALID_DEST) CFMessagePortInvalidate(p); }
  else if (reply) {
    // Sources of the run loop in this mode go on while the answer is on its way.
    CFAbsoluteTime end = CFAbsoluteTimeGetCurrent() + receive; mach_msg_size_t room = FIRST_ROOM; Packet *m = malloc(room); result = kCFMessagePortReceiveTimeout;
    for (;;) {
      CFTimeInterval left = end - CFAbsoluteTimeGetCurrent(); CFTimeInterval step = MAX(0, MIN(left, 0.01));
      r = mach_msg(&m->head, MACH_RCV_MSG | MACH_RCV_LARGE | MACH_RCV_TIMEOUT, 0, room, reply, limit(step), 0);
      if (r == MACH_RCV_TOO_LARGE) { room = m->head.msgh_size + MAX_TRAILER_SIZE; m = reallocf(m, room); continue; }
      if (!r) { if (m->head.msgh_id >= MACH_NOTIFY_FIRST && m->head.msgh_id <= MACH_NOTIFY_LAST && m->head.msgh_size < sizeof *m) { result = kCFMessagePortBecameInvalidError; CFMessagePortInvalidate(p); } else { result = kCFMessagePortSuccess; if (out) *out = contents(m, m->head.msgh_size); } break; }
      if (r != MACH_RCV_TIMED_OUT) { result = kCFMessagePortTransportError; break; }
      if (left <= 0) break;
      CFRunLoopRunInMode(mode, 0, true);
    }
    free(m);
  }
  if (reply) mach_port_mod_refs(mach_task_self(), reply, MACH_PORT_RIGHT_RECEIVE, -1);
  CFRelease(p); return result;
}
