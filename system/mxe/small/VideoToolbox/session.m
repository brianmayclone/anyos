#include "session.h"
extern size_t CVPixelBufferGetWidth(CFTypeRef), CVPixelBufferGetHeight(CFTypeRef), CVPixelBufferGetPlaneCount(CFTypeRef), CVPixelBufferGetBytesPerRow(CFTypeRef), CVPixelBufferGetBytesPerRowOfPlane(CFTypeRef, size_t);
extern uint32_t CVPixelBufferGetPixelFormatType(CFTypeRef); extern void *CVPixelBufferGetBaseAddress(CFTypeRef), *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef, size_t); extern CFTypeRef CVBufferGetAttachment(CFTypeRef, CFStringRef, uint32_t *);
extern const CFStringRef kCVImageBufferYCbCrMatrixKey, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder;

@implementation MXEVideoSession
- (id)init { if ((self = [super init])) settings = [[NSMutableDictionary alloc] init]; return self; }
- (void)dealloc { [settings release]; [super dealloc]; }
@end
static MXEVideoSession *session(CFTypeRef s) { return [(id)s isKindOfClass:[MXEVideoSession class]] ? (MXEVideoSession *)s : nil; }
OSStatus VTSessionSetProperty(CFTypeRef of, CFStringRef k, CFTypeRef v) {
  MXEVideoSession *s = session(of); if (!s) return NO_SESSION; if (!k) return BAD_ARGUMENT; @synchronized (s) { if (v) [s->settings setObject:(id)v forKey:(id)k]; else [s->settings removeObjectForKey:(id)k]; } return 0;
}
OSStatus VTSessionSetProperties(CFTypeRef of, CFDictionaryRef all) { for (id k in (NSDictionary *)all) { OSStatus e = VTSessionSetProperty(of, (CFStringRef)k, (CFTypeRef)[(NSDictionary *)all objectForKey:k]); if (e) return e; } return session(of) ? 0 : NO_SESSION; }
OSStatus VTSessionCopyProperty(CFTypeRef of, CFStringRef k, CFAllocatorRef a, CFTypeRef *out) {
  if (out) *out = NULL; MXEVideoSession *s = session(of); if (!s) return NO_SESSION; if (!k || !out) return BAD_ARGUMENT; @synchronized (s) { *out = (CFTypeRef)[[s->settings objectForKey:(id)k] retain]; }
  if (!*out && CFEqual(k, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder)) *out = CFRetain(kCFBooleanFalse); return *out ? 0 : NOT_SUPPORTED;
}
OSStatus VTSessionCopySerializableProperties(CFTypeRef of, CFAllocatorRef a, CFDictionaryRef *out) { if (out) *out = NULL; MXEVideoSession *s = session(of); if (!s) return NO_SESSION; if (!out) return BAD_ARGUMENT; @synchronized (s) { *out = (CFDictionaryRef)[s->settings copy]; } return 0; }
OSStatus VTSessionCopySupportedPropertyDictionary(CFTypeRef of, CFDictionaryRef *out) { if (out) *out = NULL; if (!session(of)) return NO_SESSION; if (out) *out = (CFDictionaryRef)[[NSDictionary alloc] init]; return 0; }

MXEVideoTarget MXEVideoPlaces(CFTypeRef p) {
  MXEVideoTarget t = {CVPixelBufferGetPixelFormatType(p), (int32_t)CVPixelBufferGetWidth(p), (int32_t)CVPixelBufferGetHeight(p), {0}, {0}}; size_t n = CVPixelBufferGetPlaneCount(p);
  if (!n) { t.plane[0] = CVPixelBufferGetBaseAddress(p); t.row[0] = CVPixelBufferGetBytesPerRow(p); } for (size_t i = 0; i < n && i < 4; i++) { t.plane[i] = CVPixelBufferGetBaseAddressOfPlane(p, i); t.row[i] = CVPixelBufferGetBytesPerRowOfPlane(p, i); } return t;
}
int MXEVideoMatrix(CFTypeRef p) {
  NSString *s = (NSString *)CVBufferGetAttachment(p, kCVImageBufferYCbCrMatrixKey, NULL); if ([s isEqual:@"ITU_R_709_2"]) return 1; if ([s isEqual:@"ITU_R_601_4"]) return 6; if ([s isEqual:@"SMPTE_240M_1995"]) return 7; if ([s isEqual:@"ITU_R_2020"]) return 9; return 2;
}
