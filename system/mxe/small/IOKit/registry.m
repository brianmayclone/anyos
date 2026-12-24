// Handles to devices, of which programs see none.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach.h>

kern_return_t IOObjectRetain(mach_port_t o) { return KERN_SUCCESS; }
kern_return_t IORegistryEntryCreateIterator(mach_port_t e, const char *plane, uint32_t options, mach_port_t *out) {
  if (out) *out = 0;
  return KERN_SUCCESS;
}
