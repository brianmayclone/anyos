// Names of the options and profiles of video, whether or not there is a processor for them.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kVTAlphaChannelMode_StraightAlpha, "StraightAlpha") NAME(kVTCompressionPropertyKey_AllowOpenGOP, "AllowOpenGOP") NAME(kVTCompressionPropertyKey_AlphaChannelMode, "AlphaChannelMode")
NAME(kVTCompressionPropertyKey_MVHEVCVideoLayerIDs, "MVHEVCVideoLayerIDs") NAME(kVTCompressionPropertyKey_MaximizePowerEfficiency, "MaximizePowerEfficiency")
NAME(kVTCompressionPropertyKey_PreserveAlphaChannel, "PreserveAlphaChannel") NAME(kVTDecompressionPropertyKey_MaximizePowerEfficiency, "MaximizePowerEfficiency")
NAME(kVTDecompressionPropertyKey_NumberOfFramesBeingDecoded, "NumberOfFramesBeingDecoded") NAME(kVTDecompressionPropertyKey_ReducedResolutionDecode, "ReducedResolutionDecode")
NAME(kVTDecompressionPropertyKey_RequestedMVHEVCVideoLayerIDs, "RequestedMVHEVCVideoLayerIDs") NAME(kVTDecompressionPropertyKey_ThreadCount, "ThreadCount")
NAME(kVTDecompressionResolutionKey_Height, "Height") NAME(kVTDecompressionResolutionKey_Width, "Width") NAME(kVTProfileLevel_H264_Baseline_1_3, "H264_Baseline_1_3")
NAME(kVTProfileLevel_H264_Baseline_3_0, "H264_Baseline_3_0") NAME(kVTProfileLevel_H264_Baseline_3_1, "H264_Baseline_3_1") NAME(kVTProfileLevel_H264_Baseline_3_2, "H264_Baseline_3_2")
NAME(kVTProfileLevel_H264_Baseline_4_0, "H264_Baseline_4_0") NAME(kVTProfileLevel_H264_Baseline_4_1, "H264_Baseline_4_1") NAME(kVTProfileLevel_H264_Baseline_4_2, "H264_Baseline_4_2")
NAME(kVTProfileLevel_H264_Baseline_5_0, "H264_Baseline_5_0") NAME(kVTProfileLevel_H264_Baseline_5_1, "H264_Baseline_5_1") NAME(kVTProfileLevel_H264_Baseline_5_2, "H264_Baseline_5_2")
NAME(kVTProfileLevel_H264_High_3_0, "H264_High_3_0") NAME(kVTProfileLevel_H264_High_3_1, "H264_High_3_1") NAME(kVTProfileLevel_H264_High_3_2, "H264_High_3_2")
NAME(kVTProfileLevel_H264_High_4_0, "H264_High_4_0") NAME(kVTProfileLevel_H264_High_4_1, "H264_High_4_1") NAME(kVTProfileLevel_H264_High_4_2, "H264_High_4_2")
NAME(kVTProfileLevel_H264_High_5_0, "H264_High_5_0") NAME(kVTProfileLevel_H264_High_5_1, "H264_High_5_1") NAME(kVTProfileLevel_H264_High_5_2, "H264_High_5_2")
NAME(kVTProfileLevel_H264_Main_3_0, "H264_Main_3_0") NAME(kVTProfileLevel_H264_Main_3_1, "H264_Main_3_1") NAME(kVTProfileLevel_H264_Main_3_2, "H264_Main_3_2")
NAME(kVTProfileLevel_H264_Main_4_0, "H264_Main_4_0") NAME(kVTProfileLevel_H264_Main_4_1, "H264_Main_4_1") NAME(kVTProfileLevel_H264_Main_4_2, "H264_Main_4_2")
NAME(kVTProfileLevel_H264_Main_5_0, "H264_Main_5_0") NAME(kVTProfileLevel_H264_Main_5_1, "H264_Main_5_1") NAME(kVTProfileLevel_H264_Main_5_2, "H264_Main_5_2")
NAME(kVTProfileLevel_HEVC_Main42210_AutoLevel, "HEVC_Main42210_AutoLevel") NAME(kVTProfileLevel_HEVC_Main_AutoLevel, "HEVC_Main_AutoLevel") NAME(kVTVideoEncoderList_CodecName, "CodecName")
NAME(kVTVideoEncoderList_CodecType, "CodecType") NAME(kVTVideoEncoderList_DisplayName, "DisplayName") NAME(kVTVideoEncoderList_EncoderID, "EncoderID")
NAME(kVTVideoEncoderList_EncoderName, "EncoderName") NAME(kVTVideoEncoderList_IsHardwareAccelerated, "IsHardwareAccelerated")
NAME(kVTVideoEncoderList_SupportedSelectionProperties, "SupportedSelectionProperties")
NAME(kVTAlphaChannelMode_PremultipliedAlpha, "PremultipliedAlpha")
// No coder of the system can be chosen from.
OSStatus VTCopyVideoEncoderList(CFDictionaryRef o, CFArrayRef *out) { if (out) *out = CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); return 0; }
Boolean VTIsStereoMVHEVCDecodeSupported(void) { return false; } Boolean VTIsStereoMVHEVCEncodeSupported(void) { return false; }
