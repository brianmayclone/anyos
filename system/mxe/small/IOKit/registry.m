// Handles to devices, of which programs see none.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>
enum { NOT_FOUND = (int)0xe00002f0 };

kern_return_t IOObjectRetain(mach_port_t o) { return KERN_SUCCESS; }
kern_return_t IORegistryEntryCreateIterator(mach_port_t e, const char *plane, uint32_t options, mach_port_t *out) {
  if (out) *out = 0;
  return KERN_SUCCESS;
}
Boolean IOIteratorIsValid(mach_port_t i) { return true; }
Boolean IOObjectIsEqualTo(mach_port_t a, mach_port_t b) { return a == b; }
kern_return_t IOKitWaitQuiet(mach_port_t p, void *wait) { return KERN_SUCCESS; }
kern_return_t IORegistryEntryGetChildEntry(mach_port_t e, const char *plane, mach_port_t *out) { if (out) *out = 0; return NOT_FOUND; }
kern_return_t IORegistryEntryGetRegistryEntryID(mach_port_t e, uint64_t *id) { if (id) *id = 0; return NOT_FOUND; }
kern_return_t IOServiceAuthorize(mach_port_t s, uint32_t options) { return NOT_FOUND; }
