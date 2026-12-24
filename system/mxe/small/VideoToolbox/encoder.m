// Encoders of the video processor. There are none, so programs use their own.
#include <CoreFoundation/CoreFoundation.h>

enum { NO_ENCODER = -12908, NO_STORAGE = -12909, NO_ROTATION = -12905 };
#define KEY(name) const CFStringRef kVTCompressionPropertyKey_##name = CFSTR(#name);
#define NAMED(name, text) const CFStringRef name = CFSTR(text);

KEY(AllowFrameReordering) KEY(AllowTemporalCompression) KEY(AverageBitRate) KEY(ColorPrimaries)
KEY(ContentLightLevelInfo) KEY(DataRateLimits) KEY(EncoderID) KEY(ExpectedFrameRate) KEY(FieldCount)
KEY(FieldDetail) KEY(H264EntropyMode) KEY(HDRMetadataInsertionMode) KEY(MasteringDisplayColorVolume)
KEY(MaxAllowedFrameQP) KEY(MaxFrameDelayCount) KEY(MaxH264SliceBytes) KEY(MaxKeyFrameInterval)
KEY(MinAllowedFrameQP) KEY(MultiPassStorage) KEY(PixelAspectRatio) KEY(PreserveDynamicHDRMetadata)
KEY(PrioritizeEncodingSpeedOverQuality) KEY(ProfileLevel) KEY(Quality) KEY(RealTime)
KEY(ReferenceBufferCount) KEY(SpatialAdaptiveQPLevel) KEY(SuggestedLookAheadFrameCount)
KEY(TransferFunction) KEY(YCbCrMatrix)

NAMED(kVTEncodeFrameOptionKey_ForceKeyFrame, "ForceKeyFrame")
NAMED(kVTH264EntropyMode_CABAC, "CABAC")
NAMED(kVTH264EntropyMode_CAVLC, "CAVLC")
NAMED(kVTHDRMetadataInsertionMode_None, "None")
NAMED(kVTProfileLevel_HEVC_Main10_AutoLevel, "HEVC_Main10_AutoLevel")
NAMED(kVTPropertySupportedValueListKey, "SupportedValueList")
NAMED(kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder, "RequireHardwareAcceleratedVideoEncoder")
NAMED(kVTVideoEncoderSpecification_RequiredEncoderGPURegistryID, "RequiredEncoderGPURegistryID")

NAMED(kVTDownsamplingMode_Average, "Average")
NAMED(kVTPixelTransferPropertyKey_DestinationCleanAperture, "DestinationCleanAperture")
NAMED(kVTPixelTransferPropertyKey_DownsamplingMode, "DownsamplingMode")
NAMED(kVTPixelTransferPropertyKey_ScalingMode, "ScalingMode")
NAMED(kVTScalingMode_CropSourceToCleanAperture, "CropSourceToCleanAperture")
NAMED(kVTPixelRotationPropertyKey_FlipHorizontalOrientation, "FlipHorizontalOrientation")
NAMED(kVTPixelRotationPropertyKey_Rotation, "Rotation")
NAMED(kVTRotation_0, "0")
NAMED(kVTRotation_180, "180")
NAMED(kVTRotation_CCW90, "CCW90")
NAMED(kVTRotation_CW90, "CW90")

static OSStatus none(CFTypeRef *out, OSStatus status) {
  if (out) *out = NULL;
  return status;
}

OSStatus VTCopySupportedPropertyDictionaryForEncoder(int32_t w, int32_t h, uint32_t codec, CFDictionaryRef want, CFStringRef *name, CFDictionaryRef *all) {
  if (name) *name = NULL;
  return none((CFTypeRef *)all, NO_ENCODER);
}
OSStatus VTCompressionSessionCreate(CFAllocatorRef a, int32_t w, int32_t h, uint32_t codec, CFDictionaryRef want, CFDictionaryRef from,
                                    CFAllocatorRef data, void *call, void *context, CFTypeRef *out) {
  return none(out, NO_ENCODER);
}
void VTCompressionSessionInvalidate(CFTypeRef s) {}
OSStatus VTCompressionSessionPrepareToEncodeFrames(CFTypeRef s) { return NO_ENCODER; }
OSStatus VTCompressionSessionBeginPass(CFTypeRef s, uint32_t flags, uint32_t *reserved) { return NO_ENCODER; }
OSStatus VTCompressionSessionEndPass(CFTypeRef s, Boolean *more, uint32_t *reserved) {
  if (more) *more = false;
  return NO_ENCODER;
}
OSStatus VTCompressionSessionGetTimeRangesForNextPass(CFTypeRef s, CFIndex *count, const void **ranges) {
  if (count) *count = 0;
  if (ranges) *ranges = NULL;
  return NO_ENCODER;
}
CFTypeRef VTCompressionSessionGetPixelBufferPool(CFTypeRef s) { return NULL; }
OSStatus VTSessionCopyProperty(CFTypeRef s, CFStringRef key, CFAllocatorRef a, CFTypeRef *out) { return none(out, NO_ENCODER); }

OSStatus VTMultiPassStorageCreate(CFAllocatorRef a, CFURLRef file, const void *range, CFDictionaryRef options, CFTypeRef *out) { return none(out, NO_STORAGE); }
OSStatus VTMultiPassStorageClose(CFTypeRef s) { return NO_STORAGE; }

OSStatus VTPixelRotationSessionCreate(CFAllocatorRef a, CFTypeRef *out) { return none(out, NO_ROTATION); }
void VTPixelRotationSessionInvalidate(CFTypeRef s) {}
OSStatus VTPixelRotationSessionRotateImage(CFTypeRef s, CFTypeRef from, CFTypeRef to) { return NO_ROTATION; }

void VTRegisterProfessionalVideoWorkflowVideoDecoders(void) {}
void VTRegisterSupplementalVideoDecoderIfAvailable(uint32_t codec) {}

// Sessions never exist, so what else is passed does not matter.
OSStatus VTCompressionSessionEncodeFrame(CFTypeRef s) { return NO_ENCODER; }
OSStatus VTCompressionSessionCompleteFrames(CFTypeRef s) { return NO_ENCODER; }
