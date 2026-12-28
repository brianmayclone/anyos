// Notices about devices and their elements. There are no devices, so none of
// these ever has anything to tell.
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
#include <mach/mach.h>
enum { NOT_FOUND = (int)0xe00002f0 };
static void nothing(void *info) {}
struct notices { CFRunLoopSourceRef source; mach_port_t port; };
struct notices *IONotificationPortCreate(mach_port_t p) { struct notices *n = calloc(1, sizeof *n); CFRunLoopSourceContext c = {.perform = nothing}; n->source = CFRunLoopSourceCreate(NULL, 0, &c); return n; }
CFRunLoopSourceRef IONotificationPortGetRunLoopSource(struct notices *n) { return n ? n->source : NULL; }
void IONotificationPortSetDispatchQueue(struct notices *n, void *q) {}
void IONotificationPortDestroy(struct notices *n) { if (n) { CFRunLoopSourceInvalidate(n->source); CFRelease(n->source); if (n->port) mach_port_mod_refs(mach_task_self(), n->port, MACH_PORT_RIGHT_RECEIVE, -1); free(n); } }
kern_return_t IOServiceAddMatchingNotification(struct notices *n, const char *what, CFDictionaryRef m, void *call, void *x, mach_port_t *out) { if (m) CFRelease(m); if (out) *out = 0; return KERN_SUCCESS; }
// The computer does not tell yet that it goes to sleep. Programs use the port
// without a look at the result.
enum { POWER = 0x504f5700, POWER_NOTICE };
mach_port_t IORegisterForSystemPower(void *x, struct notices **port, void *call, mach_port_t *n) { if (!port || !n) return 0; *port = IONotificationPortCreate(0); *n = POWER_NOTICE; return POWER; }
kern_return_t IODeregisterForSystemPower(mach_port_t *n) { return KERN_SUCCESS; }

kern_return_t IOConnectCallMethod(mach_port_t c, uint32_t s, const uint64_t *in, uint32_t n, const void *b, size_t m, uint64_t *out, uint32_t *k, void *d, size_t *l) { return NOT_FOUND; }
kern_return_t IOConnectCallStructMethod(mach_port_t c, uint32_t s, const void *in, size_t n, void *out, size_t *m) { return NOT_FOUND; }

CFArrayRef IOHIDDeviceCopyMatchingElements(CFTypeRef d, CFDictionaryRef m, uint32_t o) { return NULL; }
void IOHIDDeviceRegisterInputReportCallback(CFTypeRef d, uint8_t *b, CFIndex n, void *f, void *x) {}
void IOHIDManagerRegisterInputReportCallback(CFTypeRef m, void *f, void *x) {}
void IOHIDManagerRegisterInputValueCallback(CFTypeRef m, void *f, void *x) {}
CFTypeRef IOHIDElementGetDevice(CFTypeRef e) { return NULL; }
CFIndex IOHIDElementGetLogicalMin(CFTypeRef e) { return 0; }
CFIndex IOHIDElementGetLogicalMax(CFTypeRef e) { return 0; }
uint32_t IOHIDElementGetType(CFTypeRef e) { return 0; }
uint32_t IOHIDElementGetUsage(CFTypeRef e) { return 0; }
uint32_t IOHIDElementGetUsagePage(CFTypeRef e) { return 0; }
CFTypeRef IOHIDValueGetElement(CFTypeRef v) { return NULL; }
CFIndex IOHIDValueGetIntegerValue(CFTypeRef v) { return 0; }
CFIndex IOHIDValueGetLength(CFTypeRef v) { return 0; }
uint32_t IOHIDElementGetCookie(CFTypeRef e) { return 0; }
CFArrayRef IOHIDElementGetChildren(CFTypeRef e) { return NULL; }
// No object is an element, and none has the type 0.
CFTypeID IOHIDElementGetTypeID(void) { return 0; }
CFTypeRef IOHIDDeviceCreate(CFAllocatorRef a, mach_port_t service) { return NULL; }
mach_port_t IOHIDDeviceGetService(CFTypeRef d) { return 0; }
int IOHIDDeviceGetValue(CFTypeRef d, CFTypeRef e, CFTypeRef *out) { if (out) *out = NULL; return NOT_FOUND; }
void IOHIDDeviceRegisterRemovalCallback(CFTypeRef d, void *f, void *x) {}
void IOHIDDeviceScheduleWithRunLoop(CFTypeRef d, CFRunLoopRef r, CFStringRef m) {}
void IOHIDDeviceUnscheduleFromRunLoop(CFTypeRef d, CFRunLoopRef r, CFStringRef m) {}
// The port exists so that a program can wait for it. No notice is ever sent.
mach_port_t IONotificationPortGetMachPort(struct notices *n) {
  if (!n) return 0;
  if (!n->port) mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &n->port);
  return n->port;
}
void IODispatchCalloutFromMessage(void *unused, mach_msg_header_t *m, void *port) {}
kern_return_t IOServiceAddInterestNotification(struct notices *n, mach_port_t service, const char *what, void *call, void *x, mach_port_t *out) { if (out) *out = 0; return KERN_SUCCESS; }
// 0: a program may listen to the devices, as there are none.
int IOHIDCheckAccess(int what) { return 0; }
CFTypeRef IOHIDElementGetParent(CFTypeRef e) { return NULL; } uint32_t IOHIDElementGetReportID(CFTypeRef e) { return 0; } uint32_t IOHIDElementGetReportSize(CFTypeRef e) { return 0; } const uint8_t *IOHIDValueGetBytePtr(CFTypeRef v) { return NULL; }
