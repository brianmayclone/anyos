// Names of kinds of files, coders and events.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(AVCaptureDeviceTypeBuiltInMicrophone, "AVCaptureDeviceTypeBuiltInMicrophone") NAME(AVCaptureDeviceTypeContinuityCamera, "AVCaptureDeviceTypeContinuityCamera")
NAME(AVCaptureSessionInterruptionEndedNotification, "AVCaptureSessionInterruptionEndedNotification") NAME(AVCaptureSessionWasInterruptedNotification, "AVCaptureSessionWasInterruptedNotification")
NAME(AVFileTypeAppleM4V, "com.apple.m4v-video") NAME(AVFileTypeMPEG4, "public.mpeg-4") NAME(AVFileTypeQuickTimeMovie, "com.apple.quicktime-movie") NAME(AVVideoCodecH264, "avc1")
NAME(AVVideoCodecJPEG, "jpeg") NAME(AVVideoCodecKey, "AVVideoCodecKey") NAME(AVVideoCodecTypeHEVC, "hvc1") NAME(AVVideoHeightKey, "AVVideoHeightKey") NAME(AVVideoWidthKey, "AVVideoWidthKey")
