// Events below AppKit, and effects of the whole display, which programs here
// cannot have.
#include <CoreGraphics/CoreGraphics.h>
int CGSMainConnectionID(void) { return 0; }
int CGAcquireDisplayFadeReservation(float seconds, uint32_t *token) { if (token) *token = 0; return 1000; }
int CGReleaseDisplayFadeReservation(uint32_t token) { return 0; }
int CGDisplayFade(uint32_t token, float seconds, float from, float to, float r, float g, float b, int wait) { return 1000; }
CFTypeRef CGEventCreateCopy(CFTypeRef e) { return e ? CFRetain(e) : NULL; }
void CGEventSetIntegerValueField(CFTypeRef e, uint32_t field, int64_t v) {}
int64_t CGEventGetIntegerValueField(CFTypeRef e, uint32_t field) { return 0; }
double CGEventSourceSecondsSinceLastEventType(int source, uint32_t type) { return 0; }
uint64_t CGEventSourceFlagsState(int source) { return 0; } bool CGEventSourceKeyState(int source, uint16_t k) { return false; } bool CGEventSourceButtonState(int source, uint32_t b) { return false; }
