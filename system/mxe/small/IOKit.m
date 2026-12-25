// Power and input devices. What programs ask for most is to keep the computer awake, which gets a number and has no effect yet.
// The devices that they see are in registry.m.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>
const mach_port_t kIOMasterPortDefault = 0, kIOMainPortDefault = 0;
int IOPMAssertionCreateWithName(CFStringRef t, uint32_t l, CFStringRef n, uint32_t *id) { static uint32_t next; if (id) *id = __atomic_add_fetch(&next, 1, __ATOMIC_RELAXED); return 0; }
int IOPMAssertionRelease(uint32_t id) { return 0; }
mach_port_t IORegisterForSystemPower(void *x, void **port, void *callback, mach_port_t *n) { if (port) *port = NULL; if (n) *n = 0; return 0; }
int IOAllowPowerChange(mach_port_t p, long n) { return 0; }
int IOCancelPowerChange(mach_port_t p, long n) { return 0; }
// Input devices and keys: an empty list.
#include <stddef.h>
enum { NOT_FOUND = (int)0xe00002f0 };
CFTypeRef IOHIDManagerCreate(CFAllocatorRef a, uint32_t o) { return CFArrayCreateMutable(a, 0, &kCFTypeArrayCallBacks); } CFTypeID IOHIDManagerGetTypeID(void) { return CFArrayGetTypeID(); }
int IOHIDManagerOpen(CFTypeRef m, uint32_t o) { return 0; } int IOHIDManagerClose(CFTypeRef m, uint32_t o) { return 0; } CFSetRef IOHIDManagerCopyDevices(CFTypeRef m) { return NULL; }
void IOHIDManagerSetDeviceMatching(CFTypeRef m, CFDictionaryRef d) {} void IOHIDManagerSetDeviceMatchingMultiple(CFTypeRef m, CFArrayRef a) {} void IOHIDManagerRegisterDeviceMatchingCallback(CFTypeRef m, void *f, void *x) {} void IOHIDManagerRegisterDeviceRemovalCallback(CFTypeRef m, void *f, void *x) {} void IOHIDManagerScheduleWithRunLoop(CFTypeRef m, CFRunLoopRef l, CFStringRef s) {} void IOHIDManagerUnscheduleFromRunLoop(CFTypeRef m, CFRunLoopRef l, CFStringRef s) {}
int IOHIDDeviceOpen(CFTypeRef d, uint32_t o) { return NOT_FOUND; } int IOHIDDeviceClose(CFTypeRef d, uint32_t o) { return NOT_FOUND; } CFTypeRef IOHIDDeviceGetProperty(CFTypeRef d, CFStringRef k) { return NULL; } int IOHIDDeviceGetReport(CFTypeRef d, int t, CFIndex i, uint8_t *r, CFIndex *n) { return NOT_FOUND; } int IOHIDDeviceSetReport(CFTypeRef d, int t, CFIndex i, const uint8_t *r, CFIndex n) { return NOT_FOUND; }
kern_return_t IOMasterPort(mach_port_t b, mach_port_t *out) { if (out) *out = 0; return KERN_SUCCESS; } int IOPMAssertionDeclareUserActivity(CFStringRef n, uint32_t t, uint32_t *id) { return IOPMAssertionCreateWithName(NULL, 255, n, id); }
kern_return_t IOServiceOpen(mach_port_t s, mach_port_t t, uint32_t k, mach_port_t *out) { if (out) *out = 0; return NOT_FOUND; } kern_return_t IOServiceClose(mach_port_t c) { return KERN_SUCCESS; }
kern_return_t IOCreatePlugInInterfaceForService(mach_port_t s, CFTypeRef type, CFTypeRef face, void ***out, SInt32 *score) { if (out) *out = NULL; return KERN_FAILURE; }
CFDictionaryRef IODisplayCreateInfoDictionary(mach_port_t display, uint32_t o) { return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); } // nothing known
