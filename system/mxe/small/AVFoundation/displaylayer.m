// A layer that shows compressed pictures. Nothing here decodes for it: it says
// so at once, and programs then draw their pictures themselves.
#import <QuartzCore/QuartzCore.h>
@interface AVSampleBufferDisplayLayer : CALayer
@end
@implementation AVSampleBufferDisplayLayer
- (NSInteger)status { return 2; } // failed
- (NSError *)error { return [NSError errorWithDomain:@"AVFoundationErrorDomain" code:-11833 userInfo:nil]; } // no decoder
- (BOOL)isReadyForMoreMediaData { return NO; }
- (BOOL)requiresFlushToResumeDecoding { return NO; }
- (void)enqueueSampleBuffer:(CFTypeRef)b { }
- (void)flush { }
- (void)flushAndRemoveImage { }
- (void)requestMediaDataWhenReadyOnQueue:(dispatch_queue_t)q usingBlock:(void (^)(void))b { }
- (void)stopRequestingMediaData { }
- (NSString *)videoGravity { return @"AVLayerVideoGravityResizeAspect"; }
- (void)setVideoGravity:(NSString *)g { }
- (CFTypeRef)controlTimebase { return NULL; }
- (void)setControlTimebase:(CFTypeRef)t { }
@end
