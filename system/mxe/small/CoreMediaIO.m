// Cameras as Core Media IO shows them. There are none yet, and programs cannot add one:
// the lists are empty, and everything else is told that the object does not exist.
#import <Foundation/Foundation.h>
typedef struct { uint32_t selector, scope, element; } Address;
enum { SYSTEM = 1, DEVICES = 'dev#', PLUGINS = 'plg#', DEFAULT_IN = 'dIn ', DEFAULT_OUT = 'dOut', NO_OBJECT = '!obj', NO_PROPERTY = 'who?', NO_DEVICE = '!dev', NO_STREAM = '!str' };
static bool list(const Address *a) { return a->selector == DEVICES || a->selector == PLUGINS; }
static bool one(const Address *a) { return a->selector == DEFAULT_IN || a->selector == DEFAULT_OUT; }
Boolean CMIOObjectHasProperty(uint32_t o, const Address *a) { return o == SYSTEM && a && (list(a) || one(a)); }
OSStatus CMIOObjectIsPropertySettable(uint32_t o, const Address *a, Boolean *yes) { if (yes) *yes = false; return o != SYSTEM ? NO_OBJECT : CMIOObjectHasProperty(o, a) ? 0 : NO_PROPERTY; }
OSStatus CMIOObjectGetPropertyDataSize(uint32_t o, const Address *a, uint32_t qualifiers, const void *q, uint32_t *size) {
  if (size) *size = 0; if (o != SYSTEM) return NO_OBJECT; if (!CMIOObjectHasProperty(o, a)) return NO_PROPERTY; if (size && one(a)) *size = 4; return 0;
}
OSStatus CMIOObjectGetPropertyData(uint32_t o, const Address *a, uint32_t qualifiers, const void *q, uint32_t room, uint32_t *used, void *data) {
  if (used) *used = 0; if (o != SYSTEM) return NO_OBJECT; if (!CMIOObjectHasProperty(o, a)) return NO_PROPERTY;
  if (one(a)) { if (room < 4 || !data) return '!siz'; *(uint32_t *)data = 0; if (used) *used = 4; } return 0;
}
OSStatus CMIOObjectSetPropertyData(uint32_t o, const Address *a, uint32_t qualifiers, const void *q, uint32_t size, const void *data) { return o == SYSTEM ? NO_PROPERTY : NO_OBJECT; }
OSStatus CMIOObjectAddPropertyListener(uint32_t o, const Address *a, void *f, void *context) { return o == SYSTEM ? 0 : NO_OBJECT; }
OSStatus CMIOObjectRemovePropertyListener(uint32_t o, const Address *a, void *f, void *context) { return o == SYSTEM ? 0 : NO_OBJECT; }
OSStatus CMIOObjectAddPropertyListenerBlock(uint32_t o, const Address *a, dispatch_queue_t queue, id b) { return o == SYSTEM ? 0 : NO_OBJECT; }
OSStatus CMIOObjectRemovePropertyListenerBlock(uint32_t o, const Address *a, dispatch_queue_t queue, id b) { return o == SYSTEM ? 0 : NO_OBJECT; }
OSStatus CMIODeviceStartStream(uint32_t device, uint32_t stream) { return NO_DEVICE; }
OSStatus CMIODeviceStopStream(uint32_t device, uint32_t stream) { return NO_DEVICE; }
OSStatus CMIOStreamCopyBufferQueue(uint32_t stream, void *f, void *context, CFTypeRef *queue) { if (queue) *queue = NULL; return NO_STREAM; }
