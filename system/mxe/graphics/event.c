// The input below AppKit, and effects of the whole display, which programs here
// cannot have.
#include <CoreGraphics/CoreGraphics.h>
int CGSMainConnectionID(void) { return 0; }
int CGSDefaultConnectionForThread(void) { return 0; }
// There is one space with all windows. Terminals ask for it to find their window again.
uint64_t CGSGetActiveSpace(int c) { return 1; }
CFArrayRef CGSCopySpacesForWindows(int c, int which, CFArrayRef windows) {
  const uint64_t space = 1; CFNumberRef n = CFNumberCreate(NULL, kCFNumberSInt64Type, &space);
  CFArrayRef a = CFArrayCreate(NULL, (const void **)&n, windows && CFArrayGetCount(windows) ? 1 : 0, &kCFTypeArrayCallBacks); CFRelease(n); return a;
}
void CGSAddWindowsToSpaces(int c, CFArrayRef windows, CFArrayRef spaces) { }
int CGSSetWindowBackgroundBlurRadius(int c, uint32_t w, int r) { return 0; } // no blur behind windows of others
// The desktop takes the name of a program from its bundle.
int CPSSetProcessName(const void *process, const char *name) { return 0; }
int CGAcquireDisplayFadeReservation(float seconds, uint32_t *token) { if (token) *token = 0; return 1000; }
int CGReleaseDisplayFadeReservation(uint32_t token) { return 0; }
int CGDisplayFade(uint32_t token, float seconds, float from, float to, float r, float g, float b, int wait) { return 1000; }
double CGEventSourceSecondsSinceLastEventType(int source, uint32_t type) { return 0; }
// Keys that are held while a window of this program has the keyboard, a bit for each, and the modifiers. AppKit tells them.
static _Atomic uint8_t held[16]; static _Atomic uint64_t modifiers;
void MXEHoldKey(unsigned key, bool down) { if (key >= 128) return; const uint8_t bit = (uint8_t)(1u << (key & 7)); if (down) held[key >> 3] |= bit; else held[key >> 3] &= (uint8_t)~bit; }
void MXEHoldModifiers(uint64_t flags) {
  modifiers = flags; static const struct { uint8_t key, bit; } keys[] = {{55, 20}, {56, 17}, {57, 16}, {58, 19}, {59, 18}};
  for (int i = 0; i < 5; i++) MXEHoldKey(keys[i].key, flags >> keys[i].bit & 1);
}
void MXEReleaseKeys(void) { for (int i = 0; i < 16; i++) held[i] = 0; modifiers = 0; }
void MXEKeysHeld(uint8_t out[16]) { for (int i = 0; i < 16; i++) out[i] = held[i]; }
uint64_t CGEventSourceFlagsState(int source) { return modifiers; } bool CGEventSourceKeyState(int source, uint16_t k) { return k < 128 && held[k >> 3] >> (k & 7) & 1; } bool CGEventSourceButtonState(int source, uint32_t b) { return false; }
