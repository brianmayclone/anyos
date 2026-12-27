// Recording sound with AVFoundation. There are no cameras yet. Films are not played
// through it either: those classes are missing, which a program sees.
#include "sound.h"
#include <dispatch/dispatch.h>
#include <objc/message.h>
#define NAME(k, v) NSString *const k = @v;
NAME(AVMediaTypeVideo, "vide") NAME(AVMediaTypeAudio, "soun") NAME(AVMediaTypeText, "text") NAME(AVMediaTypeMuxed, "muxx") NAME(AVLayerVideoGravityResizeAspect, "AVLayerVideoGravityResizeAspect") NAME(AVLayerVideoGravityResizeAspectFill, "AVLayerVideoGravityResizeAspectFill") NAME(AVLayerVideoGravityResize, "AVLayerVideoGravityResize")
NAME(AVPlayerItemDidPlayToEndTimeNotification, "AVPlayerItemDidPlayToEndTimeNotification") NAME(AVPlayerItemFailedToPlayToEndTimeNotification, "AVPlayerItemFailedToPlayToEndTimeNotification")
NAME(AVFormatIDKey, "AVFormatIDKey") NAME(AVSampleRateKey, "AVSampleRateKey") NAME(AVNumberOfChannelsKey, "AVNumberOfChannelsKey") NAME(AVLinearPCMBitDepthKey, "AVLinearPCMBitDepthKey") NAME(AVLinearPCMIsBigEndianKey, "AVLinearPCMIsBigEndianKey") NAME(AVLinearPCMIsFloatKey, "AVLinearPCMIsFloatKey") NAME(AVLinearPCMIsNonInterleaved, "AVLinearPCMIsNonInterleaved")
NAME(AVCaptureDeviceWasConnectedNotification, "AVCaptureDeviceWasConnectedNotification") NAME(AVCaptureDeviceWasDisconnectedNotification, "AVCaptureDeviceWasDisconnectedNotification") NAME(AVCaptureSessionRuntimeErrorNotification, "AVCaptureSessionRuntimeErrorNotification") NAME(AVCaptureSessionDidStartRunningNotification, "AVCaptureSessionDidStartRunningNotification") NAME(AVCaptureSessionDidStopRunningNotification, "AVCaptureSessionDidStopRunningNotification")
NAME(AVCaptureSessionErrorKey, "AVCaptureSessionErrorKey") NAME(AVCaptureSessionPresetHigh, "AVCaptureSessionPresetHigh") NAME(AVCaptureSessionPresetMedium, "AVCaptureSessionPresetMedium") NAME(AVCaptureSessionPresetLow, "AVCaptureSessionPresetLow") NAME(AVFoundationErrorDomain, "AVFoundationErrorDomain")

typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
extern Time CMTimeMake(int64_t, int32_t); extern CFTypeRef MXESampleOfSound(NSData *, const Format *, long, Time);

// anyOS asks the user when a recording begins, so a program is told that it may. Cameras are refused.
@interface AVCaptureDeviceFormat : NSObject @end
@implementation AVCaptureDeviceFormat @end
@interface AVCaptureDevice : NSObject @end
@implementation AVCaptureDevice
+ (NSArray *)devices { static AVCaptureDevice *one; static dispatch_once_t once; dispatch_once(&once, ^{ one = [[AVCaptureDevice alloc] init]; }); return microphone() ? @[one] : @[]; }
+ (NSArray *)devicesWithMediaType:(NSString *)type { return [type isEqual:AVMediaTypeAudio] ? [self devices] : @[]; }
+ (instancetype)defaultDeviceWithMediaType:(NSString *)type { return [self devicesWithMediaType:type].firstObject; }
+ (instancetype)deviceWithUniqueID:(NSString *)name { for (AVCaptureDevice *d in [self devices]) if ([d.uniqueID isEqual:name]) return d; return nil; }
+ (NSInteger)authorizationStatusForMediaType:(NSString *)type { return [type isEqual:AVMediaTypeAudio] ? 3 : 2; }
+ (void)requestAccessForMediaType:(NSString *)type completionHandler:(void (^)(BOOL))done { BOOL sound = [type isEqual:AVMediaTypeAudio]; done = [[done copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ done(sound); }); }
- (NSString *)uniqueID { return @"org.anyos.microphone"; } - (NSString *)modelID { return @"anyOS"; } - (NSString *)manufacturer { return @"anyOS"; }
- (NSString *)localizedName { UInt32 d = 0, n = 4; CFStringRef name = NULL; struct { UInt32 what, scope, element; } a = {'dIn ', 'glob', 0}; OSStatus (*get)(UInt32, const void *, UInt32, const void *, UInt32 *, void *) = dlsym(RTLD_DEFAULT, "AudioObjectGetPropertyData"); if (get && !get(1, &a, 0, NULL, &n, &d) && d) { a.what = 'lnam'; n = 8; get(d, &a, 0, NULL, &n, &name); } return name ? [(NSString *)name autorelease] : @"Microphone"; }
- (BOOL)hasMediaType:(NSString *)type { return [type isEqual:AVMediaTypeAudio]; } - (BOOL)supportsAVCaptureSessionPreset:(NSString *)p { return YES; } - (BOOL)isConnected { return microphone(); } - (BOOL)isSuspended { return NO; } - (BOOL)isInUseByAnotherApplication { return NO; }
- (NSInteger)position { return 0; } - (int32_t)transportType { return 0; } - (NSArray *)formats { return @[]; } - (id)activeFormat { return nil; } - (BOOL)lockForConfiguration:(NSError **)e { if (e) *e = nil; return YES; } - (void)unlockForConfiguration {}
@end

@interface AVCaptureInput : NSObject @end @implementation AVCaptureInput - (NSArray *)ports { return @[]; } @end
@interface AVCaptureDeviceInput : AVCaptureInput @property(readonly) AVCaptureDevice *device; @end
@implementation AVCaptureDeviceInput
+ (instancetype)deviceInputWithDevice:(AVCaptureDevice *)d error:(NSError **)e { return [[[self alloc] initWithDevice:d error:e] autorelease]; }
- (instancetype)initWithDevice:(AVCaptureDevice *)d error:(NSError **)e { if (!d) { if (e) *e = [NSError errorWithDomain:AVFoundationErrorDomain code:-11814 userInfo:nil]; [self release]; return nil; } if (e) *e = nil; if ((self = [super init])) _device = [d retain]; return self; }
- (void)dealloc { [_device release]; [super dealloc]; }
@end

@interface AVCaptureConnection : NSObject @property(getter=isEnabled) BOOL enabled; @end @implementation AVCaptureConnection - (BOOL)isActive { return YES; } - (NSArray *)inputPorts { return @[]; } - (NSArray *)audioChannels { return @[]; } @end
@interface AVCaptureOutput : NSObject { @public AVCaptureConnection *_connection; } @end
@implementation AVCaptureOutput
- (instancetype)init { if ((self = [super init])) { _connection = [[AVCaptureConnection alloc] init]; _connection.enabled = YES; } return self; } - (void)dealloc { [_connection release]; [super dealloc]; }
- (NSArray *)connections { return @[_connection]; } - (AVCaptureConnection *)connectionWithMediaType:(NSString *)type { return _connection; }
@end
// Nothing comes from this one, as no session has a camera.
@interface AVCaptureVideoDataOutput : AVCaptureOutput @property(copy) NSDictionary *videoSettings; @property BOOL alwaysDiscardsLateVideoFrames; @property(readonly, assign) id sampleBufferDelegate; @property(readonly, assign) dispatch_queue_t sampleBufferCallbackQueue; @end
@implementation AVCaptureVideoDataOutput - (void)setSampleBufferDelegate:(id)d queue:(dispatch_queue_t)q { _sampleBufferDelegate = d; _sampleBufferCallbackQueue = q; } - (NSArray *)availableVideoCVPixelFormatTypes { return @[]; } - (NSArray *)availableVideoCodecTypes { return @[]; } - (void)dealloc { [_videoSettings release]; [super dealloc]; } @end

@interface AVCaptureAudioDataOutput : AVCaptureOutput { @public Format _format; _Atomic int _late; dispatch_queue_t _queue; id _delegate; } @property(copy, nonatomic) NSDictionary *audioSettings; @end
@implementation AVCaptureAudioDataOutput
- (instancetype)init { if ((self = [super init])) _format = floats(RATE, 2, false); return self; }
- (void)dealloc { if (_queue) dispatch_release(_queue); [_audioSettings release]; [super dealloc]; }
- (void)setSampleBufferDelegate:(id)d queue:(dispatch_queue_t)q { @synchronized (self) { if (d && !q) [NSException raise:NSInvalidArgumentException format:@"A delegate needs a queue"]; if (q) dispatch_retain(q); if (_queue) dispatch_release(_queue); _queue = q; _delegate = d; } }
- (id)sampleBufferDelegate { return _delegate; } - (dispatch_queue_t)sampleBufferCallbackQueue { return _queue; }
- (void)setAudioSettings:(NSDictionary *)s {
  NSNumber *(^of)(NSString *) = ^NSNumber *(NSString *k) { id v = s[k]; return [v isKindOfClass:[NSNumber class]] ? v : nil; }; NSNumber *kind = of(AVFormatIDKey), *rate = of(AVSampleRateKey), *count = of(AVNumberOfChannelsKey), *bits = of(AVLinearPCMBitDepthKey), *real = of(AVLinearPCMIsFloatKey);
  Format f = {rate ? rate.doubleValue : RATE, 'lpcm', PACKED, 0, 1, 0, count ? count.unsignedIntValue : 2, bits ? bits.unsignedIntValue : real && !real.boolValue ? 16 : 32, 0}; bool floating = real ? real.boolValue : !bits || f.bits == 32; f.flags |= floating ? FLOATS : SIGNED; if (of(AVLinearPCMIsBigEndianKey).boolValue) f.flags |= BIG; if (of(AVLinearPCMIsNonInterleaved).boolValue) f.flags |= SEPARATE;
  f.frame_bytes = f.packet_bytes = f.bits / 8 * (f.flags & SEPARATE ? 1 : f.channels); if ((kind && kind.unsignedIntValue != 'lpcm') || !usable(&f)) [NSException raise:NSInvalidArgumentException format:@"These audio settings are not supported"];
  @synchronized (self) { [_audioSettings autorelease]; _audioSettings = [s copy]; _format = f; }
}
- (NSDictionary *)recommendedAudioSettingsForAssetWriterWithOutputFileType:(NSString *)t { return nil; }
- (void)hear:(const Stamp *)when frames:(UInt32)n sides:(float *const *)side {
  @synchronized (self) {
    if (!_delegate || !_queue || !_connection.enabled) return; if (atomic_load(&_late) > 100) return; // The program is a second behind.
    const Format *f = &_format; UInt32 parts = f->flags & SEPARATE ? f->channels : 1; size_t bytes = (size_t)n * f->frame_bytes; NSMutableData *data = [NSMutableData dataWithLength:bytes * parts]; struct { UInt32 count; Buffer buffers[MOST_CHANNELS]; } b = {.count = parts}; for (UInt32 k = 0; k < parts; k++) b.buffers[k] = (Buffer){f->flags & SEPARATE ? 1 : f->channels, (UInt32)bytes, (UInt8 *)data.mutableBytes + k * bytes};
    heard(f, (Buffers *)&b, 0, n, side); CFTypeRef s = MXESampleOfSound(data, f, n, CMTimeMake((int64_t)when->host, 1000000000)); id to = [_delegate retain]; atomic_fetch_add(&_late, 1);
    dispatch_async(_queue, ^{ if ([to respondsToSelector:@selector(captureOutput:didOutputSampleBuffer:fromConnection:)]) ((void (*)(id, SEL, id, CFTypeRef, id))objc_msgSend)(to, @selector(captureOutput:didOutputSampleBuffer:fromConnection:), self, s, _connection); atomic_fetch_sub(&_late, 1); CFRelease(s); [to release]; });
  }
}
@end

@interface AVCaptureSession : NSObject { NSMutableArray *_inputs, *_outputs; Recorder _recorder; } @property(copy) NSString *sessionPreset; @end
@implementation AVCaptureSession
- (instancetype)init { if ((self = [super init])) { _inputs = [[NSMutableArray alloc] init]; _outputs = [[NSMutableArray alloc] init]; _sessionPreset = [AVCaptureSessionPresetHigh retain]; } return self; }
- (void)dealloc { listener_stop(&_recorder); if (_recorder.hear) Block_release(_recorder.hear); [_inputs release]; [_outputs release]; [_sessionPreset release]; [super dealloc]; }
- (NSArray *)inputs { @synchronized (self) { return [[_inputs copy] autorelease]; } } - (NSArray *)outputs { @synchronized (self) { return [[_outputs copy] autorelease]; } }
- (BOOL)canAddInput:(id)i { return i && ![self.inputs containsObject:i]; } - (BOOL)canAddOutput:(id)o { return o && ![self.outputs containsObject:o]; } - (BOOL)canSetSessionPreset:(NSString *)p { return YES; } - (void)beginConfiguration {} - (void)commitConfiguration {}
- (void)addInput:(id)i { if ([self canAddInput:i]) @synchronized (self) { [_inputs addObject:i]; } } - (void)addOutput:(id)o { if ([self canAddOutput:o]) @synchronized (self) { [_outputs addObject:o]; } }
- (void)removeInput:(id)i { @synchronized (self) { [_inputs removeObject:i]; } } - (void)removeOutput:(id)o { @synchronized (self) { [_outputs removeObject:o]; } }
- (BOOL)isRunning { return atomic_load(&_recorder.running); }
- (void)tell:(NSString *)name with:(NSDictionary *)info { dispatch_async(dispatch_get_main_queue(), ^{ [[NSNotificationCenter defaultCenter] postNotificationName:name object:self userInfo:info]; }); }
- (void)startRunning {
  if (self.isRunning || !self.inputs.count) return; Recorder *r = &_recorder; r->rate = RATE; for (AVCaptureAudioDataOutput *o in self.outputs) if ([o isKindOfClass:[AVCaptureAudioDataOutput class]]) { r->rate = o->_format.rate; break; } r->frames = (UInt32)(r->rate / 100);
  if (!r->hear) { __block AVCaptureSession *me = self; r->hear = Block_copy(^OSStatus(const Stamp *when, UInt32 n, float *const side[2]) { for (AVCaptureAudioDataOutput *o in me.outputs) if ([o isKindOfClass:[AVCaptureAudioDataOutput class]]) [o hear:when frames:n sides:side]; return 0; }); }
  if (listener_start(r)) [self tell:AVCaptureSessionRuntimeErrorNotification with:@{AVCaptureSessionErrorKey: [NSError errorWithDomain:AVFoundationErrorDomain code:-11800 userInfo:nil]}]; else [self tell:AVCaptureSessionDidStartRunningNotification with:nil];
}
- (void)stopRunning { if (!self.isRunning) return; listener_stop(&_recorder); [self tell:AVCaptureSessionDidStopRunningNotification with:nil]; }
@end
