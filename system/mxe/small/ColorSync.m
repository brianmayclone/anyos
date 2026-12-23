// The display has the same name every time.
#include <CoreFoundation/CoreFoundation.h>
CFUUIDRef CGDisplayCreateUUIDFromDisplayID(uint32_t d) { return d == 1 ? CFUUIDCreateWithBytes(NULL, 'a', 'n', 'y', 'O', 'S', 0, 0x40, 0, 0x80, 0, 0, 0, 0, 0, 0, 1) : NULL; }
uint32_t CGDisplayGetDisplayIDFromUUID(CFUUIDRef u) { CFUUIDRef one = CGDisplayCreateUUIDFromDisplayID(1); Boolean same = u && CFEqual(u, one); CFRelease(one); return same; }
