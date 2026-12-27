// The one display that programs see. AppKit knows its size from the desktop.
#include <CoreGraphics/CoreGraphics.h>
#include <dlfcn.h>
typedef uint32_t CGDirectDisplayID; typedef int32_t CGError;
enum { MAIN = 1, WRONG = 1001 };
static struct { int width, height, scale; } now = {1024, 768, 100};
typedef void (*Changed)(CGDirectDisplayID d, uint32_t flags, void *info);
static struct { Changed f; void *info; } watchers[16];
CG_EXTERN void MXESetDisplay(int w, int h, int scale) { if (w <= 0 || h <= 0 || scale <= 0 || (w == now.width && h == now.height && scale == now.scale)) return; now.width = w; now.height = h; now.scale = scale; for (int i = 0; i < 16; i++) if (watchers[i].f) watchers[i].f(MAIN, 0x1009, watchers[i].info); }
CGDirectDisplayID CGMainDisplayID(void) { return MAIN; }
CGRect CGDisplayBounds(CGDirectDisplayID d) { return d == MAIN ? CGRectMake(0, 0, now.width, now.height) : CGRectNull; }
static CGError list(uint32_t most, CGDirectDisplayID *out, uint32_t *n) { if (out && most) *out = MAIN; if (n) *n = 1; return 0; }
CGError CGGetOnlineDisplayList(uint32_t most, CGDirectDisplayID *out, uint32_t *n) { return list(most, out, n); }
CGError CGGetActiveDisplayList(uint32_t most, CGDirectDisplayID *out, uint32_t *n) { return list(most, out, n); }
CGError CGGetDisplaysWithRect(CGRect r, uint32_t most, CGDirectDisplayID *out, uint32_t *n) { if (CGRectIntersectsRect(r, CGDisplayBounds(MAIN))) return list(most, out, n); if (n) *n = 0; return 0; }
CGError CGGetDisplaysWithPoint(CGPoint p, uint32_t most, CGDirectDisplayID *out, uint32_t *n) { if (CGRectContainsPoint(CGDisplayBounds(MAIN), p)) return list(most, out, n); if (n) *n = 0; return 0; }
size_t CGDisplayPixelsWide(CGDirectDisplayID d) { return (size_t)now.width; } size_t CGDisplayPixelsHigh(CGDirectDisplayID d) { return (size_t)now.height; }
// Without the size of the panel: 96 points in an inch.
CGSize CGDisplayScreenSize(CGDirectDisplayID d) { return CGSizeMake(now.width * 25.4 / 96, now.height * 25.4 / 96); } double CGDisplayRotation(CGDirectDisplayID d) { return 0; }
uint32_t CGDisplayIsMain(CGDirectDisplayID d) { return d == MAIN; } uint32_t CGDisplayIsOnline(CGDirectDisplayID d) { return d == MAIN; } uint32_t CGDisplayIsActive(CGDirectDisplayID d) { return d == MAIN; } uint32_t CGDisplayIsAsleep(CGDirectDisplayID d) { return 0; } uint32_t CGDisplayIsBuiltin(CGDirectDisplayID d) { return 0; } uint32_t CGDisplayIsInMirrorSet(CGDirectDisplayID d) { return 0; }
CGDirectDisplayID CGDisplayMirrorsDisplay(CGDirectDisplayID d) { return 0; } CGDirectDisplayID CGDisplayPrimaryDisplay(CGDirectDisplayID d) { return MAIN; } uint32_t CGDisplayVendorNumber(CGDirectDisplayID d) { return 0; } uint32_t CGDisplayModelNumber(CGDirectDisplayID d) { return 0; } uint32_t CGDisplaySerialNumber(CGDirectDisplayID d) { return 0; } uint32_t CGDisplayUnitNumber(CGDirectDisplayID d) { return 0; } uint32_t CGDisplayIDToOpenGLDisplayMask(CGDirectDisplayID d) { return d == MAIN; }
CGColorSpaceRef CGDisplayCopyColorSpace(CGDirectDisplayID d) { return CGColorSpaceCreateDeviceRGB(); } CGImageRef CGDisplayCreateImageForRect(CGDirectDisplayID d, CGRect r) { return NULL; } CGImageRef CGDisplayCreateImage(CGDirectDisplayID d) { return NULL; } // other programs' windows are private
CGError CGDisplayRegisterReconfigurationCallback(Changed f, void *info) { if (!f) return WRONG; for (int i = 0; i < 16; i++) if (!watchers[i].f) { watchers[i].info = info; watchers[i].f = f; return 0; } return WRONG; }
CGError CGDisplayRemoveReconfigurationCallback(Changed f, void *info) { for (int i = 0; i < 16; i++) if (watchers[i].f == f && watchers[i].info == info) watchers[i].f = NULL; return 0; }
// A mode is a dictionary, as only the current one exists.
typedef const struct CGDisplayMode *CGDisplayModeRef;
CGDisplayModeRef CGDisplayCopyDisplayMode(CGDirectDisplayID d) { if (d != MAIN) return NULL; int v[3] = {now.width, now.height, now.scale}; return (CGDisplayModeRef)CFDataCreate(NULL, (const UInt8 *)v, sizeof v); }
CFArrayRef CGDisplayCopyAllDisplayModes(CGDirectDisplayID d, CFDictionaryRef o) { CFTypeRef m = CGDisplayCopyDisplayMode(d); if (!m) return NULL; CFArrayRef a = CFArrayCreate(NULL, &m, 1, &kCFTypeArrayCallBacks); CFRelease(m); return a; }
static int part(CGDisplayModeRef m, int i) { return m ? ((const int *)CFDataGetBytePtr((CFDataRef)m))[i] : 0; }
size_t CGDisplayModeGetWidth(CGDisplayModeRef m) { return (size_t)part(m, 0); } size_t CGDisplayModeGetHeight(CGDisplayModeRef m) { return (size_t)part(m, 1); } size_t CGDisplayModeGetPixelWidth(CGDisplayModeRef m) { return (size_t)part(m, 0) * (size_t)part(m, 2) / 100; } size_t CGDisplayModeGetPixelHeight(CGDisplayModeRef m) { return (size_t)part(m, 1) * (size_t)part(m, 2) / 100; }
double CGDisplayModeGetRefreshRate(CGDisplayModeRef m) { return m ? 60 : 0; } bool CGDisplayModeIsUsableForDesktopGUI(CGDisplayModeRef m) { return m != NULL; } CGDisplayModeRef CGDisplayModeRetain(CGDisplayModeRef m) { return m ? CFRetain(m) : NULL; } void CGDisplayModeRelease(CGDisplayModeRef m) { if (m) CFRelease(m); }
const CFStringRef kCGDisplayShowDuplicateLowResolutionModes = CFSTR("kCGDisplayResolution");
uint32_t CGDisplayModeGetIOFlags(CGDisplayModeRef m) { return m ? 7 : 0; } // valid, safe and the default
CFStringRef CGDisplayModeCopyPixelEncoding(CGDisplayModeRef m) { return m ? CFRetain(CFSTR("--------RRRRRRRRGGGGGGGGBBBBBBBB")) : NULL; }
// The settings of anyOS change the resolution, not a program: only the current mode is taken.
CGError CGDisplaySetDisplayMode(CGDirectDisplayID d, CGDisplayModeRef m, CFDictionaryRef o) { CGDisplayModeRef own = CGDisplayCopyDisplayMode(d); const bool same = own && m && CFEqual(own, m); if (own) CFRelease(own); return same ? 0 : WRONG; }
CFTypeID CGDisplayModeGetTypeID(void) { return CFDataGetTypeID(); } uint32_t CGDisplayIsStereo(CGDirectDisplayID d) { return 0; } void CGGetLastMouseDelta(int32_t *x, int32_t *y) { if (x) *x = 0; if (y) *y = 0; }
// Every display is drawn by the one graphics device.
CFTypeRef CGDirectDisplayCopyCurrentMetalDevice(CGDirectDisplayID d) { if (d != MAIN) return NULL; void *m = dlopen("/System/Library/Frameworks/Metal.framework/Metal", RTLD_LAZY); CFTypeRef (*device)(void) = m ? (CFTypeRef (*)(void))dlsym(m, "MTLCreateSystemDefaultDevice") : NULL; return device ? device() : NULL; }
uint32_t CGDisplayIOServicePort(CGDirectDisplayID d) { return 0; }

// Programs do not see or control the windows and input of others.
const CFStringRef kCGWindowNumber = CFSTR("kCGWindowNumber"), kCGWindowLayer = CFSTR("kCGWindowLayer"), kCGWindowName = CFSTR("kCGWindowName"), kCGWindowOwnerName = CFSTR("kCGWindowOwnerName"), kCGWindowOwnerPID = CFSTR("kCGWindowOwnerPID"), kCGWindowBounds = CFSTR("kCGWindowBounds"), kCGWindowIsOnscreen = CFSTR("kCGWindowIsOnscreen"), kCGWindowAlpha = CFSTR("kCGWindowAlpha");
CFArrayRef CGWindowListCopyWindowInfo(uint32_t o, uint32_t w) { return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); }
// A program may watch its own events. Its windows get them first, so nothing arrives here.
CFMachPortRef CGEventTapCreateForPid(int p, uint32_t w, uint32_t o, uint64_t m, void *f, void *i) { if (p != getpid()) return NULL; CFMachPortContext c = {0, i}; return CFMachPortCreate(NULL, NULL, &c, NULL); }
 CFMachPortRef CGEventTapCreate(uint32_t t, uint32_t w, uint32_t o, uint64_t m, void *f, void *i) { return NULL; } void CGEventTapEnable(CFMachPortRef p, bool y) {} bool CGEventTapIsEnabled(CFMachPortRef p) { return false; }
// A program cannot have the screen for itself. Full windows of its own work.
CGError CGDisplayCapture(CGDirectDisplayID d) { return WRONG; } CGError CGDisplayRelease(CGDirectDisplayID d) { return 0; } CGError CGCaptureAllDisplays(void) { return WRONG; } CGError CGReleaseAllDisplays(void) { return 0; } int32_t CGShieldingWindowLevel(void) { return 2147483628; }
CGError CGGetDisplayTransferByTable(CGDirectDisplayID d, uint32_t room, float *r, float *g, float *b, uint32_t *n) {
  const uint32_t k = room < 256 ? room : 256; if (!r || !g || !b || !n) return 1001; for (uint32_t i = 0; i < k; i++) r[i] = g[i] = b[i] = k > 1 ? (float)i / (float)(k - 1) : 1; *n = k; return 0; }
CGError CGSetDisplayTransferByTable(CGDirectDisplayID d, uint32_t n, const float *r, const float *g, const float *b) { return WRONG; }
bool CGPreflightScreenCaptureAccess(void) { return false; } bool CGRequestScreenCaptureAccess(void) { return false; }
// Keys that go to other programs: nobody may watch them.
bool CGPreflightListenEventAccess(void) { return false; } bool CGRequestListenEventAccess(void) { return false; }
 CFArrayRef CGWindowListCreate(uint32_t o, uint32_t w) { return CFArrayCreate(NULL, NULL, 0, NULL); }
CGError CGSGetCursorScale(int connection, float *scale) { if (scale) *scale = 1; return 0; }
void CGRestorePermanentDisplayConfiguration(void) { } CGError CGWarpMouseCursorPosition(CGPoint p) { return WRONG; } CGError CGAssociateMouseAndMouseCursorPosition(uint32_t y) { return 0; }
bool CGDisplayUsesOpenGLAcceleration(CGDirectDisplayID d) { return false; }
// Levels of windows by their number in CGWindowLevel.h, as AppKit has them.
int32_t CGWindowLevelForKey(int32_t k) { static const int32_t level[] = {-2147483648, -2147483643, -2147483623, 0, 0, 3, 3, 20, 24, 25, 8, 1000, 101, 200, 500, 0, 0, 2147483631, -2147483603, 102, 1500}; return k >= 0 && k < (int32_t)(sizeof level / sizeof *level) ? level[k] : 0; }
CGError CGDisplayMoveCursorToPoint(uint32_t d, CGPoint p) { return WRONG; }

// Programs can prepare a change of the displays. anyOS keeps the size that the user chose.
enum { NO_ARGUMENT = 1001 };
CGError CGBeginDisplayConfiguration(void **c) { static int one; if (!c) return NO_ARGUMENT; *c = &one; return 0; }
CGError CGConfigureDisplayWithDisplayMode(void *c, CGDirectDisplayID d, CGDisplayModeRef m, CFDictionaryRef o) { return c ? CGDisplaySetDisplayMode(d, m, o) : NO_ARGUMENT; }
CGError CGCompleteDisplayConfiguration(void *c, uint32_t how) { return c ? 0 : NO_ARGUMENT; }
uint32_t CGDisplayUsesForceToGray(void) { return 0; }
// What only the system's own programs should use, but browsers do: letters are always smooth, windows stay as they are.
uint32_t CGFontRenderingGetFontSmoothingDisabled(void) { return 0; }
CGError CGSSetWindowAlpha(int connection, int window, float alpha) { return 1000; } CGError CGSSetWindowWarp(int connection, int window, int w, int h, const void *mesh) { return 1000; }
CGError CGSSetWindowCaptureExcludeShape(int connection, int window, CFTypeRef region) { return 1000; } CFTypeRef CGRegionCreateWithRect(CGRect r) { return CFDataCreate(NULL, (const UInt8 *)&r, sizeof r); }
const CFStringRef kCGDisplayStreamColorSpace = CFSTR("kCGDisplayStreamColorSpace"), kCGDisplayStreamDestinationRect = CFSTR("kCGDisplayStreamDestinationRect"), kCGDisplayStreamPreserveAspectRatio = CFSTR("kCGDisplayStreamPreserveAspectRatio");
