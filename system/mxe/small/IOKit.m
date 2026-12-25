// Devices are not shown to programs. What they ask for most is to keep the
// computer awake, which gets a number and has no effect yet.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>
const mach_port_t kIOMasterPortDefault = 0, kIOMainPortDefault = 0;
CFMutableDictionaryRef IOServiceMatching(const char *n) { return CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); }
mach_port_t IOServiceGetMatchingService(mach_port_t p, CFDictionaryRef m) { if (m) CFRelease(m); return 0; }
kern_return_t IOServiceGetMatchingServices(mach_port_t p, CFDictionaryRef m, mach_port_t *out) { if (m) CFRelease(m); if (out) *out = 0; return KERN_SUCCESS; }
mach_port_t IOIteratorNext(mach_port_t i) { return 0; }
kern_return_t IOObjectRelease(mach_port_t o) { return KERN_SUCCESS; }
CFTypeRef IORegistryEntryCreateCFProperty(mach_port_t e, CFStringRef k, CFAllocatorRef a, uint32_t o) { return NULL; }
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
mach_port_t IORegistryEntryFromPath(mach_port_t p, const char *n) { return 0; }
kern_return_t IOMasterPort(mach_port_t b, mach_port_t *out) { if (out) *out = 0; return KERN_SUCCESS; } int IOPMAssertionDeclareUserActivity(CFStringRef n, uint32_t t, uint32_t *id) { return IOPMAssertionCreateWithName(NULL, 255, n, id); }
CFMutableDictionaryRef IOBSDNameMatching(mach_port_t p, uint32_t o, const char *n) { return IOServiceMatching(n); } Boolean IOObjectConformsTo(mach_port_t o, const char *n) { return false; } kern_return_t IOObjectGetClass(mach_port_t o, char *n) { if (n) *n = 0; return NOT_FOUND; }
kern_return_t IORegistryEntryCreateCFProperties(mach_port_t e, CFMutableDictionaryRef *out, CFAllocatorRef a, uint32_t o) { if (out) *out = NULL; return NOT_FOUND; } kern_return_t IORegistryEntryGetParentIterator(mach_port_t e, const char *p, mach_port_t *out) { if (out) *out = 0; return NOT_FOUND; }
kern_return_t IOServiceOpen(mach_port_t s, mach_port_t t, uint32_t k, mach_port_t *out) { if (out) *out = 0; return NOT_FOUND; } kern_return_t IOServiceClose(mach_port_t c) { return KERN_SUCCESS; }
kern_return_t IOCreatePlugInInterfaceForService(mach_port_t s, CFTypeRef type, CFTypeRef face, void ***out, SInt32 *score) { if (out) *out = NULL; return KERN_FAILURE; }
CFTypeRef IORegistryEntrySearchCFProperty(mach_port_t e, const char *plane, CFStringRef k, CFAllocatorRef a, uint32_t o) { return NULL; }
kern_return_t IORegistryEntryGetParentEntry(mach_port_t e, const char *plane, mach_port_t *out) { if (out) *out = 0; return NOT_FOUND; }
CFDictionaryRef IODisplayCreateInfoDictionary(mach_port_t display, uint32_t o) { return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); } // nothing known
