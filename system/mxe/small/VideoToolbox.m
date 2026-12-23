// No processor for video. Programs then decode by themselves.
#include <CoreFoundation/CoreFoundation.h>
enum { NO_DECODER = -12906, NO_TRANSFER = -12905 };
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kVTDecompressionPropertyKey_DeinterlaceMode, "DeinterlaceMode") KEY(kVTDecompressionPropertyKey_FieldMode, "FieldMode") KEY(kVTDecompressionProperty_DeinterlaceMode_Temporal, "Temporal") KEY(kVTDecompressionProperty_FieldMode_DeinterlaceFields, "DeinterlaceFields")
KEY(kVTDecompressionPropertyKey_RealTime, "RealTime") KEY(kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder, "EnableHardwareAcceleratedVideoDecoder") KEY(kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder, "RequireHardwareAcceleratedVideoDecoder")
Boolean VTIsHardwareDecodeSupported(uint32_t codec) { return false; }
OSStatus VTDecompressionSessionCreate(CFAllocatorRef a, CFTypeRef f, CFDictionaryRef d, CFDictionaryRef p, const void *call, CFTypeRef *out) { if (out) *out = NULL; return NO_DECODER; }
Boolean VTDecompressionSessionCanAcceptFormatDescription(CFTypeRef s, CFTypeRef f) { return false; } OSStatus VTDecompressionSessionDecodeFrame(CFTypeRef s, CFTypeRef b, uint32_t f, void *x, uint32_t *i) { return NO_DECODER; }
void VTDecompressionSessionInvalidate(CFTypeRef s) { } OSStatus VTDecompressionSessionWaitForAsynchronousFrames(CFTypeRef s) { return 0; } OSStatus VTSessionSetProperty(CFTypeRef s, CFStringRef k, CFTypeRef v) { return NO_DECODER; }
OSStatus VTPixelTransferSessionCreate(CFAllocatorRef a, CFTypeRef *out) { if (out) *out = NULL; return NO_TRANSFER; } void VTPixelTransferSessionInvalidate(CFTypeRef s) { } OSStatus VTPixelTransferSessionTransferImage(CFTypeRef s, CFTypeRef a, CFTypeRef b) { return NO_TRANSFER; }
