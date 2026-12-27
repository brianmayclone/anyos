// Pictures from one format and size to another.
#include "session.h"
#include <CoreGraphics/CoreGraphics.h>
extern int32_t CVPixelBufferCreate(CFAllocatorRef, size_t, size_t, uint32_t, CFDictionaryRef, CFTypeRef *); extern size_t CVPixelBufferGetWidth(CFTypeRef), CVPixelBufferGetHeight(CFTypeRef); extern void CVBufferPropagateAttachments(CFTypeRef, CFTypeRef);
@interface MXEVideoTransfer : MXEVideoSession @end
@implementation MXEVideoTransfer @end
static bool move(CFTypeRef from, CFTypeRef to) {
  MXEVideoTarget a = MXEVideoPlaces(from), b = MXEVideoPlaces(to); int m = MXEVideoMatrix(from); if (m == 2) m = a.height > 576 ? 1 : 6; int n = MXEVideoMatrix(to); if (n == 2) n = m;
  CVPixelBufferLockBaseAddress(from, 1); CVPixelBufferLockBaseAddress(to, 0); bool good = _mxe_video(MXE_VIDEO_CONVERT, (uint64_t)&a, (uint64_t)&b, (uint64_t)m, (uint64_t)n); CVPixelBufferUnlockBaseAddress(to, 0); CVPixelBufferUnlockBaseAddress(from, 1); return good;
}
OSStatus VTPixelTransferSessionCreate(CFAllocatorRef a, CFTypeRef *out) { if (!out) return BAD_ARGUMENT; *out = (CFTypeRef)[[MXEVideoTransfer alloc] init]; return 0; }
void VTPixelTransferSessionInvalidate(CFTypeRef s) { if (s) ((MXEVideoSession *)s)->ended = true; }
OSStatus VTPixelTransferSessionTransferImage(CFTypeRef s, CFTypeRef from, CFTypeRef to) { if (!s || ((MXEVideoSession *)s)->ended) return NO_SESSION; if (!from || !to) return BAD_ARGUMENT; if (!move(from, to)) return NO_CONVERSION; CVBufferPropagateAttachments(from, to); return 0; }
OSStatus VTCreateCGImageFromCVPixelBuffer(CFTypeRef from, CFDictionaryRef options, CGImageRef *out) {
  if (!from || !out) return BAD_ARGUMENT; *out = NULL; size_t w = CVPixelBufferGetWidth(from), h = CVPixelBufferGetHeight(from); CFTypeRef b = NULL; if (CVPixelBufferCreate(NULL, w, h, 'BGRA', NULL, &b)) return NO_CONVERSION; OSStatus e = NO_CONVERSION;
  if (move(from, b)) { MXEVideoTarget t = MXEVideoPlaces(b); CGColorSpaceRef c = CGColorSpaceCreateDeviceRGB(); CGContextRef x = CGBitmapContextCreate(t.plane[0], w, h, 8, t.row[0], c, kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little); if (x) { *out = CGBitmapContextCreateImage(x); CGContextRelease(x); } CGColorSpaceRelease(c); if (*out) e = 0; } CFRelease(b); return e;
}
