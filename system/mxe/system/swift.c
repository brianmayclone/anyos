// What programs in Swift and the compiler's version checks take from libSystem.
#include <stdbool.h>
#include <stdint.h>

int os_system_version_get_current_version(uint32_t version[3]);

// 1 is macOS. Code for other systems does not run here.
int __isPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t patch) {
  uint32_t have[3], want[3] = {major, minor, patch};
  if (platform != 1 || os_system_version_get_current_version(have)) return 0;
  for (int i = 0; i < 3; i++) if (have[i] != want[i]) return have[i] > want[i];
  return 1;
}
// Of the second platform are programs for the iPad on a Mac.
int __isPlatformOrVariantPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t patch, uint32_t other, uint32_t major2, uint32_t minor2, uint32_t patch2) {
  return __isPlatformVersionAtLeast(platform, major, minor, patch);
}
// Text constants whose class is filled in only in the shared cache of macOS.
bool _dyld_is_objc_constant(int kind, const void *address) { return false; }
void *voucher_copy(void) { return 0; }
