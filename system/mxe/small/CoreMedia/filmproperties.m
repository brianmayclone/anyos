// Names of the properties of films.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCMFormatDescriptionConformsToMPEG2VideoProfile, "ConformsToMPEG2VideoProfile") NAME(kCMFormatDescriptionExtension_FullRangeVideo, "FullRangeVideo")
NAME(kCMFormatDescriptionTransferFunction_ITU_R_2100_HLG, "ITU_R_2100_HLG") NAME(kCMFormatDescriptionTransferFunction_SMPTE_ST_2084_PQ, "SMPTE_ST_2084_PQ")
NAME(kCMFormatDescriptionTransferFunction_SMPTE_ST_428_1, "SMPTE_ST_428_1") NAME(kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding, "ResetDecoderBeforeDecoding")
