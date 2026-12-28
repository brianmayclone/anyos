// Pictures of the screen and of other programs' windows. The desktop does not
// hand them out here, so there are none. Below them functions between Apple's
// own parts that browsers call before they lock themselves in.
#include <CoreGraphics/CoreGraphics.h>
typedef int32_t CGError;
enum { kCGErrorSuccess = 0, kCGErrorFailure = 1000 };
const CFStringRef kCGDisplayStreamShowCursor = CFSTR("kCGDisplayStreamShowCursor"), kCGDisplayStreamMinimumFrameTime = CFSTR("kCGDisplayStreamMinimumFrameTime");
CFTypeRef CGDisplayStreamCreate(uint32_t d, size_t w, size_t h, int32_t format, CFDictionaryRef p, void *handler) { return NULL; }
const CFStringRef kCGDisplayStreamQueueDepth = CFSTR("kCGDisplayStreamQueueDepth"), kCGDisplayStreamSourceRect = CFSTR("kCGDisplayStreamSourceRect");
CFTypeRef CGDisplayStreamCreateWithDispatchQueue(uint32_t d, size_t w, size_t h, int32_t format, CFDictionaryRef p, void *queue, void *handler) { return NULL; }
size_t CGDisplayStreamUpdateGetDropCount(CFTypeRef u) { return 0; }
CFRunLoopSourceRef CGDisplayStreamGetRunLoopSource(CFTypeRef s) { return NULL; }
CGError CGDisplayStreamStart(CFTypeRef s) { return kCGErrorFailure; }
CGError CGDisplayStreamStop(CFTypeRef s) { return kCGErrorFailure; }
const CGRect *CGDisplayStreamUpdateGetRects(CFTypeRef u, int32_t kind, size_t *n) { if (n) *n = 0; return NULL; }
CGImageRef CGWindowListCreateImage(CGRect r, uint32_t which, uint32_t w, uint32_t o) { return NULL; }
CGImageRef CGWindowListCreateImageFromArray(CGRect r, CFArrayRef a, uint32_t o) { return NULL; }
CFArrayRef CGWindowListCreateDescriptionFromArray(CFArrayRef a) { return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); }

int _CGSDefaultConnection(void) { return 0; }
CGError CGSSetWindowTransform(int c, uint32_t w, CGAffineTransform t) { return kCGErrorFailure; }
CGError CGSSetDenyWindowServerConnections(bool y) { return kCGErrorSuccess; }
void CGSShutdownServerConnections(void) { }
