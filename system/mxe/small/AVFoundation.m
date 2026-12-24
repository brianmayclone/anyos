// Names of AVFoundation. Films are not played through it yet: its classes are missing, which a program sees.
#import <Foundation/Foundation.h>
#define NAME(k, v) NSString *const k = @v;
NAME(AVMediaTypeVideo, "vide") NAME(AVMediaTypeAudio, "soun") NAME(AVMediaTypeText, "text") NAME(AVLayerVideoGravityResizeAspect, "AVLayerVideoGravityResizeAspect") NAME(AVLayerVideoGravityResizeAspectFill, "AVLayerVideoGravityResizeAspectFill") NAME(AVLayerVideoGravityResize, "AVLayerVideoGravityResize")
NAME(AVPlayerItemDidPlayToEndTimeNotification, "AVPlayerItemDidPlayToEndTimeNotification") NAME(AVPlayerItemFailedToPlayToEndTimeNotification, "AVPlayerItemFailedToPlayToEndTimeNotification")
