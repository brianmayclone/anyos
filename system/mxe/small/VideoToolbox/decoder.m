// Decoders for films. The work is done by the host, see system/mxe/video.
#include "session.h"
typedef void (*Done)(void *, void *, OSStatus, uint32_t, CFTypeRef, Time, Time);
typedef struct { Done call; void *info; } Record;
typedef void (^Handler)(OSStatus, uint32_t, CFTypeRef, Time, Time);
enum { LATER = 1, NO_OUTPUT = 2, WAS_LATER = 1, DROPPED = 2, AT_ONCE = 8, ALWAYS_COPY = 2 };
extern int32_t CVPixelBufferPoolCreate(CFAllocatorRef, CFDictionaryRef, CFDictionaryRef, CFTypeRef *), CVPixelBufferPoolCreatePixelBuffer(CFAllocatorRef, CFTypeRef, CFTypeRef *); extern void CVBufferSetAttachment(CFTypeRef, CFStringRef, CFTypeRef, uint32_t);
extern const CFStringRef kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey, kCVImageBufferYCbCrMatrixKey, kCVImageBufferColorPrimariesKey, kCVImageBufferTransferFunctionKey, kCVImageBufferPixelAspectRatioKey, kCVImageBufferCleanApertureKey;
extern OSStatus CMBlockBufferCreateContiguous(CFAllocatorRef, CFTypeRef, CFAllocatorRef, const Source *, size_t, size_t, uint32_t, CFTypeRef *), CMBlockBufferGetDataPointer(CFTypeRef, size_t, size_t *, size_t *, char **), CMSampleBufferGetSampleTimingInfo(CFTypeRef, long, Timing *); extern size_t CMSampleBufferGetSampleSize(CFTypeRef, long);
extern Boolean CMFormatDescriptionEqual(CFTypeRef, CFTypeRef);

@interface MXEVideoDecoder : MXEVideoSession { @public uint64_t coder; MXEMediaFormat *format; NSDictionary *wanted; Record done; dispatch_queue_t order; dispatch_semaphore_t room; CFTypeRef pool; uint32_t kind; int32_t width, height; } @end
@implementation MXEVideoDecoder
- (void)dealloc { if (coder) _mxe_video(MXE_VIDEO_CLOSE, coder, 0, 0, 0); [format release]; [wanted release]; if (pool) CFRelease(pool); if (order) dispatch_release(order); if (room) dispatch_release(room); [super dealloc]; }
/// A picture in a format that the program takes, best in that of the film.
- (CFTypeRef)picture:(const MXEVideoPicture *)p {
  uint32_t deep = p->bits > 10 ? 2 : p->bits > 8, shape = p->across == 2 ? p->down == 2 ? 0 : 1 : 2; static const uint32_t own[3][3][2] = {{{'420v', '420f'}, {'422v', '422f'}, {'444v', '444f'}}, {{'x420', 'xf20'}, {'x422', 'xf22'}, {'x444', 'xf44'}}, {{'x422', 'xf22'}, {'sv22', 'xf22'}, {'sv44', 'xf44'}}};
  uint32_t natural = own[deep][shape][p->full != 0]; id want = [wanted objectForKey:(id)kCVPixelBufferPixelFormatTypeKey]; NSMutableArray *list = [NSMutableArray array];
  if ([want isKindOfClass:[NSArray class]]) { if ([want containsObject:@(natural)]) [list addObject:@(natural)]; [list addObjectsFromArray:want]; } else if (want) [list addObject:want]; else { [list addObject:@(natural)]; [list addObject:@(p->bits > 8 ? 'x420' : '420v')]; }
  int32_t w = [[wanted objectForKey:(id)kCVPixelBufferWidthKey] intValue], h = [[wanted objectForKey:(id)kCVPixelBufferHeightKey] intValue]; if (w <= 0 || h <= 0) { w = p->width; h = p->height; }
  if (pool && width == w && height == h) { CFTypeRef b = [self fill:kind]; if (b) return b; }
  for (id k in list) {
    if (pool) { CFRelease(pool); pool = NULL; } kind = [k unsignedIntValue]; width = w; height = h; NSMutableDictionary *d = wanted ? [[wanted mutableCopy] autorelease] : [NSMutableDictionary dictionary]; [d setObject:@(kind) forKey:(id)kCVPixelBufferPixelFormatTypeKey]; [d setObject:@(w) forKey:(id)kCVPixelBufferWidthKey]; [d setObject:@(h) forKey:(id)kCVPixelBufferHeightKey];
    CVPixelBufferPoolCreate(NULL, NULL, (CFDictionaryRef)d, &pool); CFTypeRef b = pool ? [self fill:kind] : NULL; if (b) return b;
  }
  NSLog(@"MXE: the program wants pictures of a film in a format that is not available yet: %@", want); return NULL;
}
- (CFTypeRef)fill:(uint32_t)k { CFTypeRef b = NULL; if (CVPixelBufferPoolCreatePixelBuffer(NULL, pool, &b) || !b) return NULL; CVPixelBufferLockBaseAddress(b, 0); MXEVideoTarget t = MXEVideoPlaces(b); bool good = _mxe_video(MXE_VIDEO_COPY, coder, (uint64_t)&t, 0, 0); CVPixelBufferUnlockBaseAddress(b, 0); if (good) return b; CFRelease(b); return NULL; }
- (void)note:(CFTypeRef)b from:(const MXEVideoPicture *)p {
  NSString *m = p->matrix == 1 ? @"ITU_R_709_2" : p->matrix == 5 || p->matrix == 6 ? @"ITU_R_601_4" : p->matrix == 7 ? @"SMPTE_240M_1995" : p->matrix == 9 ? @"ITU_R_2020" : nil; NSString *c = p->primaries == 1 ? @"ITU_R_709_2" : p->primaries == 5 ? @"EBU_3213" : p->primaries == 6 ? @"SMPTE_C" : p->primaries == 9 ? @"ITU_R_2020" : p->primaries == 11 ? @"DCI_P3" : p->primaries == 12 ? @"P3_D65" : nil;
  NSString *f = p->transfer == 1 || p->transfer == 6 ? @"ITU_R_709_2" : p->transfer == 7 ? @"SMPTE_240M_1995" : p->transfer == 13 ? @"IEC_sRGB" : p->transfer == 14 || p->transfer == 15 ? @"ITU_R_2020" : p->transfer == 16 ? @"SMPTE_ST_2084_PQ" : p->transfer == 18 ? @"ITU_R_2100_HLG" : nil;
  struct { CFStringRef key; NSString *value; } all[] = {{kCVImageBufferYCbCrMatrixKey, m}, {kCVImageBufferColorPrimariesKey, c}, {kCVImageBufferTransferFunctionKey, f}, {kCVImageBufferPixelAspectRatioKey, nil}, {kCVImageBufferCleanApertureKey, nil}};
  for (int i = 0; i < 5; i++) { id v = [format->notes objectForKey:(id)all[i].key]; if (!v) v = all[i].value; if (v) CVBufferSetAttachment(b, all[i].key, (CFTypeRef)v, 1); }
}
- (void)decode:(CFTypeRef)sample bytes:(CFTypeRef)bytes flags:(uint32_t)flags told:(uint32_t)told for:(void *)own handler:(Handler)handler {
  MXESample *s = (MXESample *)sample; CFTypeRef block = NULL; char *data = NULL; size_t all = 0, at = 0; if (bytes) block = CFRetain(bytes); else if (s->block) CMBlockBufferCreateContiguous(NULL, (CFTypeRef)s->block, NULL, NULL, 0, 0, 0, &block); if (block) CMBlockBufferGetDataPointer(block, 0, NULL, &all, &data);
  for (long i = 0; i < (s->count > 1 ? s->count : 1); i++) {
    size_t n = s->count > 1 ? CMSampleBufferGetSampleSize(sample, i) : all; Timing t = {0}; CMSampleBufferGetSampleTimingInfo(sample, i, &t); OSStatus status = BAD_PICTURE; uint32_t info = told; CFTypeRef b = NULL;
    if (ended) status = NO_SESSION; else if (data && n && n <= all - at) {
      MXEVideoPicture p; uint64_t e = _mxe_video(MXE_VIDEO_DECODE, coder, (uint64_t)(data + at), n, (uint64_t)&p); if (e != 2) status = 0; if (e != 1 || flags & NO_OUTPUT) info |= DROPPED;
      else if ((b = [self picture:&p])) [self note:b from:&p]; else status = NO_CONVERSION;
    }
    at += n; if (handler) handler(status, info, b, t.shown, t.length); else if (done.call) done.call(done.info, own, status, info, b, t.shown, t.length); if (b) CFRelease(b);
  }
  if (block) CFRelease(block);
}
@end
static MXEVideoDecoder *decoder(CFTypeRef s) { return [(id)s isKindOfClass:[MXEVideoDecoder class]] ? (MXEVideoDecoder *)s : nil; }
OSStatus VTDecompressionSessionCreate(CFAllocatorRef a, CFTypeRef format, CFDictionaryRef which, CFDictionaryRef wanted, const Record *done, CFTypeRef *out) {
  if (!out) return BAD_ARGUMENT; *out = NULL; MXEMediaFormat *f = (MXEMediaFormat *)format; if (![f isKindOfClass:[MXEMediaFormat class]] || f->kind != 'vide') return BAD_ARGUMENT;
  id boxes = [f->notes objectForKey:(id)kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms]; NSData *setup = nil; for (NSString *n in @[@"avcC", @"hvcC", @"esds"]) { id d = [boxes isKindOfClass:[NSDictionary class]] ? [boxes objectForKey:n] : nil; if ([d isKindOfClass:[NSArray class]]) d = [d firstObject]; if ([d isKindOfClass:[NSData class]]) setup = d; }
  MXEVideoFormat v = {f->codec, f->width, f->height, (uint32_t)[setup length], [setup bytes], 0}; uint64_t coder = _mxe_video(MXE_VIDEO_OPEN, (uint64_t)&v, 0, 0, 0);
  if (!coder) { uint32_t c = f->codec; NSLog(@"MXE: no decoder for films with '%c%c%c%c'", c >> 24, c >> 16 & 255, c >> 8 & 255, c & 255); return NO_DECODER; }
  MXEVideoDecoder *d = [[MXEVideoDecoder alloc] init]; d->coder = coder; d->format = [f retain]; d->wanted = [(id)wanted copy]; if (done) d->done = *done; d->order = dispatch_queue_create("org.anyos.mxe.film", NULL); d->room = dispatch_semaphore_create(AT_ONCE); *out = (CFTypeRef)d; return 0;
}
static OSStatus start(CFTypeRef to, CFTypeRef sample, uint32_t flags, uint32_t *info, void *own, Handler handler) {
  MXEVideoDecoder *d = decoder(to); if (info) *info = 0; if (!d || d->ended) return NO_SESSION; if (!sample) return BAD_ARGUMENT;
  if (!(flags & LATER)) { dispatch_sync(d->order, ^{ @autoreleasepool { [d decode:sample bytes:NULL flags:flags told:0 for:own handler:handler]; } }); return 0; }
  // The bytes of the program are only there until this returns. VLC frees them then.
  CFTypeRef block = (CFTypeRef)((MXESample *)sample)->block, bytes = NULL; if (block) { OSStatus e = CMBlockBufferCreateContiguous(NULL, block, NULL, NULL, 0, 0, ALWAYS_COPY, &bytes); if (e) return e; }
  dispatch_semaphore_wait(d->room, DISPATCH_TIME_FOREVER); CFRetain(sample); if (info) *info = WAS_LATER; dispatch_semaphore_t room = d->room; dispatch_async(d->order, ^{ @autoreleasepool { [d decode:sample bytes:bytes flags:flags told:WAS_LATER for:own handler:handler]; if (bytes) CFRelease(bytes); CFRelease(sample); dispatch_semaphore_signal(room); } }); return 0;
}
OSStatus VTDecompressionSessionDecodeFrame(CFTypeRef s, CFTypeRef sample, uint32_t flags, void *own, uint32_t *info) { return start(s, sample, flags, info, own, nil); }
OSStatus VTDecompressionSessionDecodeFrameWithOutputHandler(CFTypeRef s, CFTypeRef sample, uint32_t flags, uint32_t *info, Handler handler) { return start(s, sample, flags, info, NULL, handler); }
OSStatus VTDecompressionSessionWaitForAsynchronousFrames(CFTypeRef s) { MXEVideoDecoder *d = decoder(s); if (!d) return NO_SESSION; dispatch_sync(d->order, ^{}); return 0; } OSStatus VTDecompressionSessionFinishDelayedFrames(CFTypeRef s) { return decoder(s) ? 0 : NO_SESSION; }
void VTDecompressionSessionInvalidate(CFTypeRef s) { MXEVideoDecoder *d = decoder(s); if (!d) return; d->ended = true; VTDecompressionSessionWaitForAsynchronousFrames(s); }
Boolean VTDecompressionSessionCanAcceptFormatDescription(CFTypeRef s, CFTypeRef f) { MXEVideoDecoder *d = decoder(s); return d && f && CMFormatDescriptionEqual((CFTypeRef)d->format, f); }
void VTRegisterProfessionalVideoWorkflowVideoDecoders(void) {} void VTRegisterSupplementalVideoDecoderIfAvailable(uint32_t codec) {}
