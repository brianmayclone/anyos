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
