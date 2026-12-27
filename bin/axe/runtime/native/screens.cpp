// The screen as Android's renderer (libhwui) looks for it: one built-in screen
// with ordinary colors. Without one the renderer ends the app.
#include <android/data_space.h>
#include <android/hardware_buffer.h>

#define SHOWN __attribute__((visibility("default")))

namespace android {
struct ADisplay {};
static ADisplay screen;
static ADisplay* screens[] = {&screen};

SHOWN int ADisplay_acquirePhysicalDisplays(ADisplay*** out) {
  *out = screens;
  return 1;
}
SHOWN void ADisplay_release(ADisplay**) {}
enum ADisplayType : int { INTERNAL = 0 };
SHOWN ADisplayType ADisplay_getDisplayType(ADisplay*) { return INTERNAL; }
SHOWN void ADisplay_getPreferredWideColorFormat(ADisplay*, ADataSpace* space, AHardwareBuffer_Format* format) {
  *space = ADATASPACE_SRGB;
  *format = AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM;
}
}  // namespace android
