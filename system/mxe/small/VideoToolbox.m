// Names of the properties of decoders. The decoders are in VideoToolbox/decoder.m.
#include <CoreFoundation/CoreFoundation.h>
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kVTDecompressionPropertyKey_DeinterlaceMode, "DeinterlaceMode") KEY(kVTDecompressionPropertyKey_FieldMode, "FieldMode") KEY(kVTDecompressionProperty_DeinterlaceMode_Temporal, "Temporal") KEY(kVTDecompressionProperty_FieldMode_DeinterlaceFields, "DeinterlaceFields")
KEY(kVTDecompressionPropertyKey_RealTime, "RealTime") KEY(kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder, "EnableHardwareAcceleratedVideoDecoder") KEY(kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder, "RequireHardwareAcceleratedVideoDecoder")
/// Decoders run on the processor, so none is named as one of the graphics card.
Boolean VTIsHardwareDecodeSupported(uint32_t codec) { return false; }

#define KEY(k) const CFStringRef k = CFSTR(#k);
KEY(kVTCompressionPropertyKey_MoreFramesAfterEnd) KEY(kVTCompressionPropertyKey_MoreFramesBeforeStart) KEY(kVTPixelRotationPropertyKey_FlipVerticalOrientation) KEY(kVTPixelTransferPropertyKey_DestinationColorPrimaries) KEY(kVTPixelTransferPropertyKey_DestinationTransferFunction) KEY(kVTPixelTransferPropertyKey_DestinationYCbCrMatrix)
void VTRegisterProfessionalVideoWorkflowVideoEncoders(void) { }
