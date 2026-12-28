// Encoders for films. The work is done by the host, see system/mxe/video.
#include "session.h"
typedef void (*Done)(void *, void *, OSStatus, uint32_t, CFTypeRef);
typedef void (^Handler)(OSStatus, uint32_t, CFTypeRef);
enum { NO_ENCODER = -12908, NO_STORAGE = -12909, NO_ROTATION = -12905, FAILED = -12912, LATER = 1, AT_ONCE = 8 };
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
NAMED(kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, "MaxKeyFrameIntervalDuration")
NAMED(kVTVideoEncoderSpecification_EncoderID, "EncoderID")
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


extern int32_t CVPixelBufferPoolCreate(CFAllocatorRef, CFDictionaryRef, CFDictionaryRef, CFTypeRef *);
extern const CFStringRef kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey, kCVImageBufferYCbCrMatrixKey, kCVImageBufferColorPrimariesKey, kCVImageBufferTransferFunctionKey, kCMSampleAttachmentKey_NotSync, kCMSampleAttachmentKey_DependsOnOthers;
extern OSStatus CMVideoFormatDescriptionCreate(CFAllocatorRef, uint32_t, int32_t, int32_t, CFDictionaryRef, CFTypeRef *), CMVideoFormatDescriptionCreateFromH264ParameterSets(CFAllocatorRef, size_t, const uint8_t *const *, const size_t *, int, CFTypeRef *);
extern OSStatus CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef, void *, size_t, CFAllocatorRef, const Source *, size_t, size_t, uint32_t, CFTypeRef *), CMSampleBufferCreate(CFAllocatorRef, CFTypeRef, Boolean, void *, void *, CFTypeRef, long, long, const Timing *, long, const size_t *, CFTypeRef *);
extern CFArrayRef CMSampleBufferGetSampleAttachmentsArray(CFTypeRef, Boolean); extern CFTypeRef CVBufferGetAttachment(CFTypeRef, CFStringRef, uint32_t *);

@interface MXEVideoEncoder : MXEVideoSession { @public uint32_t codec; int32_t width, height; uint64_t coder; CFTypeRef format, pool; Done done; void *info; NSDictionary *source; dispatch_queue_t order; dispatch_semaphore_t room; OSStatus broken; } @end
@implementation MXEVideoEncoder
- (void)dealloc { if (coder) _mxe_video(MXE_VIDEO_END, coder, 0, 0, 0); if (format) CFRelease(format); if (pool) CFRelease(pool); [source release]; if (order) dispatch_release(order); if (room) dispatch_release(room); [super dealloc]; }
- (id)setting:(CFStringRef)k { @synchronized (self) { return [[[settings objectForKey:(id)k] retain] autorelease]; } }
/// What the program set, or else what the first picture says about its colours.
- (NSString *)color:(CFStringRef)k or:(CFStringRef)note of:(CFTypeRef)picture { id v = [self setting:k]; if (!v && picture) v = (id)CVBufferGetAttachment(picture, note, NULL); return [v isKindOfClass:[NSString class]] ? v : nil; }
static int number(NSString *s, const char *const *names, const int *numbers) { if (s) for (int i = 0; names[i]; i++) if ([s isEqual:@(names[i])]) return numbers[i]; return 2; }
/// Starts with the settings of this moment. Only on `order`.
- (OSStatus)begin:(CFTypeRef)picture {
  if (coder || broken) return broken; NSString *matrix = [self color:kVTCompressionPropertyKey_YCbCrMatrix or:kCVImageBufferYCbCrMatrixKey of:picture], *colors = [self color:kVTCompressionPropertyKey_ColorPrimaries or:kCVImageBufferColorPrimariesKey of:picture], *curve = [self color:kVTCompressionPropertyKey_TransferFunction or:kCVImageBufferTransferFunctionKey of:picture], *profile = [self setting:kVTCompressionPropertyKey_ProfileLevel];
  double rate = [[self setting:kVTCompressionPropertyKey_ExpectedFrameRate] doubleValue]; id quality = [self setting:kVTCompressionPropertyKey_Quality], bits = [self setting:kVTCompressionPropertyKey_AverageBitRate], limits = [self setting:kVTCompressionPropertyKey_DataRateLimits]; if (!(rate > 0 && rate < 1000)) rate = 25; double size = (double)width * height * rate, most = [bits doubleValue];
  if (most <= 0 && [limits isKindOfClass:[NSArray class]] && [limits count] >= 2 && [limits[1] doubleValue] > 0) most = [limits[0] doubleValue] * 8 / [limits[1] doubleValue]; if (most <= 0 && quality) { double q = MIN(1, MAX(0, [quality doubleValue])); most = size * (0.02 + 0.48 * q * q); }
  static const char *const m[] = {"ITU_R_709_2", "ITU_R_601_4", "SMPTE_240M_1995", "ITU_R_2020", 0}, *const c[] = {"ITU_R_709_2", "EBU_3213", "SMPTE_C", "ITU_R_2020", "DCI_P3", "P3_D65", 0}, *const t[] = {"ITU_R_709_2", "SMPTE_240M_1995", "IEC_sRGB", "ITU_R_2020", "SMPTE_ST_2084_PQ", "ITU_R_2100_HLG", 0}; static const int mn[] = {1, 6, 7, 9}, cn[] = {1, 5, 6, 9, 11, 12}, tn[] = {1, 7, 13, 14, 16, 18};
  MXEVideoEncoding e = {codec, width, height, (uint32_t)(rate * 1000 + 0.5), 1000, [[self setting:kVTCompressionPropertyKey_MaxKeyFrameInterval] unsignedIntValue], [profile hasPrefix:@"H264_Baseline"] || [profile hasPrefix:@"H264_Constrained"] ? 66 : [profile hasPrefix:@"H264_Main"] ? 77 : 100, (uint64_t)most, number(colors, c, cn), number(curve, t, tn), number(matrix, m, mn)};
  id between = [self setting:kVTCompressionPropertyKey_AllowTemporalCompression]; if (between && ![between boolValue]) e.distance = 1; MXEVideoBytes sets = {0}; coder = _mxe_video(MXE_VIDEO_BEGIN, (uint64_t)&e, (uint64_t)&sets, 0, 0); if (!coder) { NSLog(@"MXE: the encoder does not take films of %d x %d", width, height); return broken = NO_ENCODER; }
  NSMutableDictionary *notes = [NSMutableDictionary dictionary]; if (matrix) notes[(id)kCVImageBufferYCbCrMatrixKey] = matrix; if (colors) notes[(id)kCVImageBufferColorPrimariesKey] = colors; if (curve) notes[(id)kCVImageBufferTransferFunctionKey] = curve;
  if (codec == 'avc1') {
    const uint8_t *part[8]; size_t length[8], n = 0; for (uint64_t at = 0; at + 4 <= sets.length && n < 8;) { size_t l = (size_t)sets.data[at] << 24 | (size_t)sets.data[at + 1] << 16 | (size_t)sets.data[at + 2] << 8 | sets.data[at + 3]; part[n] = sets.data + at + 4; length[n++] = l; at += 4 + l; }
    CFTypeRef plain = NULL; if (CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, n, part, length, 4, &plain) || !plain) return broken = FAILED; [notes addEntriesFromDictionary:((MXEMediaFormat *)plain)->notes]; CFRelease(plain);
  }
  return broken = CMVideoFormatDescriptionCreate(NULL, codec, width, height, (CFDictionaryRef)notes, &format);
}
- (void)encode:(CFTypeRef)picture shown:(Time)shown length:(Time)length key:(bool)key told:(uint32_t)told for:(void *)own handler:(Handler)handler {
  OSStatus status = ended ? NO_SESSION : [self begin:picture]; CFTypeRef block = NULL, sample = NULL;
  if (!status) {
    MXEVideoTarget from = MXEVideoPlaces(picture); MXEVideoBytes out; void *copy = _mxe_video(MXE_VIDEO_WRITE, coder, (uint64_t)&from, key, (uint64_t)&out) ? malloc(out.length) : NULL; size_t n = copy ? out.length : 0; status = FAILED;
    if (copy) { memcpy(copy, out.data, n); if (CMBlockBufferCreateWithMemoryBlock(NULL, copy, n, kCFAllocatorMalloc, NULL, 0, n, 0, &block)) free(copy); } Timing t = {length, shown, kCMTimeInvalid}; if (block) status = CMSampleBufferCreate(NULL, block, true, NULL, NULL, format, 1, 1, &t, 1, &n, &sample);
    if (sample) { NSMutableDictionary *notes = [(NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, true) firstObject]; if (!out.key) notes[(id)kCMSampleAttachmentKey_NotSync] = @YES; notes[(id)kCMSampleAttachmentKey_DependsOnOthers] = @(!out.key); } else NSLog(@"MXE: a picture of a film was not encoded, its format is %x", from.format);
  }
  if (handler) handler(status, told, sample); else if (done) done(info, own, status, told, sample); if (sample) CFRelease(sample); if (block) CFRelease(block);
}
@end
static MXEVideoEncoder *encoder(CFTypeRef s) { return [(id)s isKindOfClass:[MXEVideoEncoder class]] ? (MXEVideoEncoder *)s : nil; }
/// The settings that change something here.
static NSDictionary *known(uint32_t codec) {
  NSMutableDictionary *d = [NSMutableDictionary dictionary]; CFStringRef all[] = {kVTCompressionPropertyKey_ColorPrimaries, kVTCompressionPropertyKey_TransferFunction, kVTCompressionPropertyKey_YCbCrMatrix, kVTCompressionPropertyKey_ExpectedFrameRate, kVTCompressionPropertyKey_RealTime, kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_DataRateLimits, kVTCompressionPropertyKey_Quality, kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_AllowTemporalCompression, kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_ProfileLevel};
  for (int i = 0; i < (codec == 'avc1' ? 12 : 5); i++) d[(id)all[i]] = @{}; return d;
}
static const uint32_t codecs[] = {'avc1', 'apco', 'apcs', 'apcn', 'apch', 'ap4h', 'ap4x'}; static NSString *const names[] = {@"H.264", @"Apple ProRes 422 Proxy", @"Apple ProRes 422 LT", @"Apple ProRes 422", @"Apple ProRes 422 HQ", @"Apple ProRes 4444", @"Apple ProRes 4444 XQ"};
static NSString *identity(uint32_t c) { return [NSString stringWithFormat:@"org.anyos.mxe.encoder.%c%c%c%c", c >> 24, c >> 16 & 255, c >> 8 & 255, c & 255]; }
OSStatus VTCopyVideoEncoderList(CFDictionaryRef o, CFArrayRef *out) {
  if (!out) return BAD_ARGUMENT; extern const CFStringRef kVTVideoEncoderList_CodecName, kVTVideoEncoderList_CodecType, kVTVideoEncoderList_DisplayName, kVTVideoEncoderList_EncoderID, kVTVideoEncoderList_EncoderName, kVTVideoEncoderList_IsHardwareAccelerated; NSMutableArray *a = [[NSMutableArray alloc] init];
  for (int i = 0; i < 7; i++) if (_mxe_video(MXE_VIDEO_WRITES, codecs[i], 0, 0, 0)) [a addObject:@{(id)kVTVideoEncoderList_CodecName: names[i], (id)kVTVideoEncoderList_CodecType: @(codecs[i]), (id)kVTVideoEncoderList_DisplayName: names[i], (id)kVTVideoEncoderList_EncoderID: identity(codecs[i]), (id)kVTVideoEncoderList_EncoderName: names[i], (id)kVTVideoEncoderList_IsHardwareAccelerated: @NO}]; *out = (CFArrayRef)a; return 0;
}
static bool possible(uint32_t codec, CFDictionaryRef want) { return _mxe_video(MXE_VIDEO_WRITES, codec, 0, 0, 0) && ![[(NSDictionary *)want objectForKey:(id)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder] boolValue]; }
OSStatus VTCopySupportedPropertyDictionaryForEncoder(int32_t w, int32_t h, uint32_t codec, CFDictionaryRef want, CFStringRef *name, CFDictionaryRef *all) {
  if (name) *name = NULL; if (all) *all = NULL; if (!possible(codec, want)) return NO_ENCODER; if (name) *name = (CFStringRef)[identity(codec) copy]; if (all) *all = (CFDictionaryRef)[known(codec) copy]; return 0;
}
OSStatus VTCompressionSessionCreate(CFAllocatorRef a, int32_t w, int32_t h, uint32_t codec, CFDictionaryRef want, CFDictionaryRef from, CFAllocatorRef data, Done done, void *info, CFTypeRef *out) {
  if (!out || w <= 0 || h <= 0) return BAD_ARGUMENT; *out = NULL; if (!possible(codec, want)) { NSLog(@"MXE: no encoder for films with '%c%c%c%c'%s", codec >> 24, codec >> 16 & 255, codec >> 8 & 255, codec & 255, _mxe_video(MXE_VIDEO_WRITES, codec, 0, 0, 0) ? " in hardware" : ""); return NO_ENCODER; }
  MXEVideoEncoder *e = [[MXEVideoEncoder alloc] init]; e->codec = codec; e->width = w; e->height = h; e->done = done; e->info = info; e->source = [(NSDictionary *)from copy]; e->order = dispatch_queue_create("org.anyos.mxe.film", NULL); e->room = dispatch_semaphore_create(AT_ONCE); *out = (CFTypeRef)e; return 0;
}
NSDictionary *MXEVideoSettings(CFTypeRef s) { MXEVideoEncoder *e = encoder(s); return e ? known(e->codec) : @{}; }
CFTypeRef VTCompressionSessionGetPixelBufferPool(CFTypeRef s) {
  MXEVideoEncoder *e = encoder(s); if (!e) return NULL; @synchronized (e) {
    if (!e->pool) { NSMutableDictionary *d = e->source ? [[e->source mutableCopy] autorelease] : [NSMutableDictionary dictionary]; id k = d[(id)kCVPixelBufferPixelFormatTypeKey]; if ([k isKindOfClass:[NSArray class]]) k = [k firstObject]; d[(id)kCVPixelBufferPixelFormatTypeKey] = k ? k : @(e->codec == 'avc1' ? '420v' : 'x422'); d[(id)kCVPixelBufferWidthKey] = @(e->width); d[(id)kCVPixelBufferHeightKey] = @(e->height); CVPixelBufferPoolCreate(NULL, NULL, (CFDictionaryRef)d, &e->pool); }
    return e->pool; }
}
OSStatus VTCompressionSessionPrepareToEncodeFrames(CFTypeRef s) { return encoder(s) ? 0 : NO_SESSION; }
static OSStatus start(CFTypeRef to, CFTypeRef picture, Time shown, Time length, CFDictionaryRef how, void *own, uint32_t *info, Handler handler) {
  MXEVideoEncoder *e = encoder(to); if (info) *info = 0; if (!e || e->ended) return NO_SESSION; if (!picture) return BAD_ARGUMENT; bool key = [[(NSDictionary *)how objectForKey:(id)kVTEncodeFrameOptionKey_ForceKeyFrame] boolValue]; 
  dispatch_semaphore_wait(e->room, DISPATCH_TIME_FOREVER); if (e->broken) { dispatch_semaphore_signal(e->room); return e->broken; } CFRetain(picture); if (info) *info = LATER; dispatch_semaphore_t room = e->room;
  dispatch_async(e->order, ^{ @autoreleasepool { [e encode:picture shown:shown length:length key:key told:LATER for:own handler:handler]; CFRelease(picture); dispatch_semaphore_signal(room); } }); return 0;
}
OSStatus VTCompressionSessionEncodeFrame(CFTypeRef s, CFTypeRef picture, Time shown, Time length, CFDictionaryRef how, void *own, uint32_t *info) { return start(s, picture, shown, length, how, own, info, nil); }
OSStatus VTCompressionSessionEncodeFrameWithOutputHandler(CFTypeRef s, CFTypeRef picture, Time shown, Time length, CFDictionaryRef how, uint32_t *info, Handler handler) { return start(s, picture, shown, length, how, NULL, info, handler); }
OSStatus VTCompressionSessionCompleteFrames(CFTypeRef s, Time until) { MXEVideoEncoder *e = encoder(s); if (!e) return NO_SESSION; dispatch_sync(e->order, ^{}); return e->broken; }
void VTCompressionSessionInvalidate(CFTypeRef s) { MXEVideoEncoder *e = encoder(s); if (!e) return; dispatch_sync(e->order, ^{}); e->ended = true; }
// One pass is enough here.
OSStatus VTCompressionSessionBeginPass(CFTypeRef s, uint32_t flags, uint32_t *reserved) { return encoder(s) ? 0 : NO_SESSION; }
OSStatus VTCompressionSessionEndPass(CFTypeRef s, Boolean *more, uint32_t *reserved) { if (more) *more = false; return encoder(s) ? 0 : NO_SESSION; }
OSStatus VTCompressionSessionGetTimeRangesForNextPass(CFTypeRef s, CFIndex *count, const void **ranges) { if (count) *count = 0; if (ranges) *ranges = NULL; return encoder(s) ? 0 : NO_SESSION; }

static OSStatus none(CFTypeRef *out, OSStatus status) { if (out) *out = NULL; return status; }
OSStatus VTMultiPassStorageCreate(CFAllocatorRef a, CFURLRef file, const void *range, CFDictionaryRef options, CFTypeRef *out) { return none(out, NO_STORAGE); }
OSStatus VTMultiPassStorageClose(CFTypeRef s) { return NO_STORAGE; }

OSStatus VTPixelRotationSessionCreate(CFAllocatorRef a, CFTypeRef *out) { return none(out, NO_ROTATION); }
void VTPixelRotationSessionInvalidate(CFTypeRef s) {}
OSStatus VTPixelRotationSessionRotateImage(CFTypeRef s, CFTypeRef from, CFTypeRef to) { return NO_ROTATION; }
