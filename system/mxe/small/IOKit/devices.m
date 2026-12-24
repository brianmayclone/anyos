// Notices about devices and their elements. There are no devices, so none of
// these ever has anything to tell.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>
enum { NOT_FOUND = (int)0xe00002f0 };
static void nothing(void *info) {}
struct notices { CFRunLoopSourceRef source; };
struct notices *IONotificationPortCreate(mach_port_t p) { struct notices *n = calloc(1, sizeof *n); CFRunLoopSourceContext c = {.perform = nothing}; n->source = CFRunLoopSourceCreate(NULL, 0, &c); return n; }
CFRunLoopSourceRef IONotificationPortGetRunLoopSource(struct notices *n) { return n ? n->source : NULL; }
void IONotificationPortSetDispatchQueue(struct notices *n, void *q) {}
void IONotificationPortDestroy(struct notices *n) { if (n) { CFRunLoopSourceInvalidate(n->source); CFRelease(n->source); free(n); } }
kern_return_t IOServiceAddMatchingNotification(struct notices *n, const char *what, CFDictionaryRef m, void *call, void *x, mach_port_t *out) { if (m) CFRelease(m); if (out) *out = 0; return KERN_SUCCESS; }
kern_return_t IODeregisterForSystemPower(mach_port_t *n) { return KERN_SUCCESS; }
void IOIteratorReset(mach_port_t i) {}
CFMutableDictionaryRef IORegistryEntryIDMatching(uint64_t id) { return CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); }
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
