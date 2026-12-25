// Samples of films and sounds with their times.
#include "samples.h"
#include "../../foundation/type.h"
enum { NO_MEMORY = -12730, WRONG = -12731, NO_BLOCK = -12733, INVALID = -12736, NO_ROOM = -12737, BAD_INDEX = -12738, VALID = 1 };
extern OSStatus CMAudioFormatDescriptionCreate(CFAllocatorRef, const Sound *, size_t, const void *, size_t, const void *, CFDictionaryRef, CFTypeRef *), CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef, void *, size_t, CFAllocatorRef, const Source *, size_t, size_t, uint32_t, CFTypeRef *);
extern OSStatus CMBlockBufferReplaceDataBytes(const void *, CFTypeRef, size_t, size_t), CMBlockBufferCreateContiguous(CFAllocatorRef, CFTypeRef, CFAllocatorRef, const Source *, size_t, size_t, uint32_t, CFTypeRef *), CMBlockBufferGetDataPointer(CFTypeRef, size_t, size_t *, size_t *, char **); extern size_t CMBlockBufferGetDataLength(CFTypeRef);
const Timing kCMTimingInfoInvalid = {{0}, {0}, {0}};
CF_TYPE(CMSampleBuffer)
@implementation MXESample
TYPE_ID(CMSampleBuffer)
- (void)dealloc { [format release]; [block release]; if (image) CFRelease(image); free(time); free(size); [notes release]; [super dealloc]; }
@end
static MXESample *sample(CFTypeRef b) { return [(id)b isKindOfClass:[MXESample class]] ? (MXESample *)b : nil; }
static void *copied(const void *p, size_t n) { void *m = p && n ? malloc(n) : NULL; if (m) memcpy(m, p, n); return m; }
OSStatus CMSampleBufferCreate(CFAllocatorRef a, CFTypeRef block, Boolean ready, OSStatus (*make)(CFTypeRef, void *), void *info, CFTypeRef format, long n, long times, const Timing *time, long sizes, const size_t *size, CFTypeRef *out) {
  if (!out) return WRONG; *out = NULL; if (n < 0 || times < 0 || sizes < 0 || (times > 1 && times != n) || (sizes > 1 && sizes != n) || (times && !time) || (sizes && !size)) return WRONG;
  MXESample *s = [[MXESample alloc] init]; s->block = [(id)block retain]; s->format = [(id)format retain]; s->count = n; s->times = times; s->sizes = sizes; s->time = copied(time, (size_t)times * sizeof *time); s->size = copied(size, (size_t)sizes * sizeof *size); s->ready = ready; s->valid = true; s->make = make; s->info = info; *out = (CFTypeRef)s; return 0;
}
OSStatus CMSampleBufferCreateReady(CFAllocatorRef a, CFTypeRef block, CFTypeRef format, long n, long times, const Timing *time, long sizes, const size_t *size, CFTypeRef *out) { return CMSampleBufferCreate(a, block, true, NULL, NULL, format, n, times, time, sizes, size, out); }
OSStatus CMSampleBufferCreateForImageBuffer(CFAllocatorRef a, CFTypeRef image, Boolean ready, OSStatus (*make)(CFTypeRef, void *), void *info, CFTypeRef format, const Timing *time, CFTypeRef *out) { if (!image || !format) { if (out) *out = NULL; return WRONG; } OSStatus e = CMSampleBufferCreate(a, NULL, ready, make, info, format, 1, time != NULL, time, 0, NULL, out); if (!e) sample(*out)->image = CFRetain(image); return e; }
OSStatus CMSampleBufferCreateReadyWithImageBuffer(CFAllocatorRef a, CFTypeRef image, CFTypeRef format, const Timing *time, CFTypeRef *out) { return CMSampleBufferCreateForImageBuffer(a, image, true, NULL, NULL, format, time, out); }
OSStatus CMSampleBufferCreateCopyWithNewTiming(CFAllocatorRef a, CFTypeRef from, long times, const Timing *time, CFTypeRef *out) {
  MXESample *s = sample(from); if (out) *out = NULL; if (!s) return WRONG; OSStatus e = CMSampleBufferCreate(a, (CFTypeRef)s->block, s->ready, s->make, s->info, (CFTypeRef)s->format, s->count, times, time, s->sizes, s->size, out); if (e) return e; MXESample *n = sample(*out); if (s->image) n->image = CFRetain(s->image);
  if (s->notes) { n->notes = [[NSMutableArray alloc] init]; for (id d in s->notes) [n->notes addObject:[[d mutableCopy] autorelease]]; } extern CFDictionaryRef CMCopyDictionaryOfAttachments(CFAllocatorRef, CFTypeRef, uint32_t); extern void CMSetAttachments(CFTypeRef, CFDictionaryRef, uint32_t);
  for (uint32_t mode = 0; mode < 2; mode++) { CFDictionaryRef d = CMCopyDictionaryOfAttachments(NULL, from, mode); if (d) { CMSetAttachments(*out, d, mode); CFRelease(d); } } return 0;
}
OSStatus CMSampleBufferCreateCopy(CFAllocatorRef a, CFTypeRef from, CFTypeRef *out) { MXESample *s = sample(from); if (!s) { if (out) *out = NULL; return WRONG; } return CMSampleBufferCreateCopyWithNewTiming(a, from, s->times, s->time, out); }
CFTypeRef CMSampleBufferGetImageBuffer(CFTypeRef b) { MXESample *s = sample(b); return s ? s->image : NULL; } CFTypeRef CMSampleBufferGetFormatDescription(CFTypeRef b) { MXESample *s = sample(b); return s ? (CFTypeRef)s->format : NULL; } CFTypeRef CMSampleBufferGetDataBuffer(CFTypeRef b) { MXESample *s = sample(b); return s ? (CFTypeRef)s->block : NULL; }
OSStatus CMSampleBufferSetDataBuffer(CFTypeRef b, CFTypeRef block) { MXESample *s = sample(b); if (!s || !block) return WRONG; if (s->block) return -12734; s->block = [(id)block retain]; return 0; }
long CMSampleBufferGetNumSamples(CFTypeRef b) { MXESample *s = sample(b); return s ? s->count : 0; } Boolean CMSampleBufferIsValid(CFTypeRef b) { MXESample *s = sample(b); return s && s->valid; } OSStatus CMSampleBufferInvalidate(CFTypeRef b) { MXESample *s = sample(b); if (!s) return WRONG; s->valid = false; return 0; }
Boolean CMSampleBufferDataIsReady(CFTypeRef b) { MXESample *s = sample(b); return s && s->ready; } OSStatus CMSampleBufferSetDataReady(CFTypeRef b) { MXESample *s = sample(b); if (!s) return WRONG; s->ready = true; return 0; }
OSStatus CMSampleBufferMakeDataReady(CFTypeRef b) { MXESample *s = sample(b); if (!s) return WRONG; if (s->ready) return 0; if (!s->make) return NO_BLOCK; OSStatus e = s->make(b, s->info); if (!e) s->ready = true; return e; }

// ---- Times
OSStatus CMSampleBufferGetSampleTimingInfo(CFTypeRef b, long i, Timing *out) {
  MXESample *s = sample(b); if (!s || !out) return WRONG; if (i < 0 || i >= s->count) return BAD_INDEX; if (!s->times) { *out = kCMTimingInfoInvalid; return -12735; } if (s->times > 1 || !i) { *out = s->time[i]; return 0; }
  *out = s->time[0]; Time on = CMTimeMultiply(out->length, (int32_t)i); if (out->shown.flags & VALID) out->shown = CMTimeAdd(out->shown, on); if (out->decoded.flags & VALID) out->decoded = CMTimeAdd(out->decoded, on); return 0;
}
OSStatus CMSampleBufferGetSampleTimingInfoArray(CFTypeRef b, long room, Timing *out, long *need) { MXESample *s = sample(b); if (!s) return WRONG; if (need) *need = s->times; if (!out) return 0; if (room < s->times) return NO_ROOM; memcpy(out, s->time, (size_t)s->times * sizeof *out); return 0; }
Time CMSampleBufferGetPresentationTimeStamp(CFTypeRef b) { MXESample *s = sample(b); if (!s || !s->times) return kCMTimeInvalid; Time t = s->time[0].shown; for (long i = 1; i < s->times; i++) if (CMTimeCompare(s->time[i].shown, t) < 0) t = s->time[i].shown; return t; }
Time CMSampleBufferGetDecodeTimeStamp(CFTypeRef b) { MXESample *s = sample(b); return s && s->times ? s->time[0].decoded : kCMTimeInvalid; }
Time CMSampleBufferGetDuration(CFTypeRef b) { MXESample *s = sample(b); if (!s || !s->times) return kCMTimeInvalid; if (s->times == 1) return CMTimeMultiply(s->time[0].length, (int32_t)s->count); Time t = kCMTimeZero; for (long i = 0; i < s->times; i++) t = CMTimeAdd(t, s->time[i].length); return t; }
Time CMSampleBufferGetOutputPresentationTimeStamp(CFTypeRef b) { return CMSampleBufferGetPresentationTimeStamp(b); } Time CMSampleBufferGetOutputDecodeTimeStamp(CFTypeRef b) { return CMSampleBufferGetDecodeTimeStamp(b); } Time CMSampleBufferGetOutputDuration(CFTypeRef b) { return CMSampleBufferGetDuration(b); }

// ---- Sizes and notes
size_t CMSampleBufferGetSampleSize(CFTypeRef b, long i) { MXESample *s = sample(b); return !s || !s->sizes || i < 0 || i >= s->count ? 0 : s->size[s->sizes > 1 ? i : 0]; }
size_t CMSampleBufferGetTotalSampleSize(CFTypeRef b) { MXESample *s = sample(b); if (!s) return 0; if (!s->sizes) return CMBlockBufferGetDataLength((CFTypeRef)s->block); if (s->sizes == 1) return s->size[0] * (size_t)s->count; size_t n = 0; for (long i = 0; i < s->sizes; i++) n += s->size[i]; return n; }
CFArrayRef CMSampleBufferGetSampleAttachmentsArray(CFTypeRef b, Boolean create) { MXESample *s = sample(b); if (!s) return NULL; @synchronized (s) { if (!s->notes && create && s->count) { s->notes = [[NSMutableArray alloc] init]; for (long i = 0; i < s->count; i++) [s->notes addObject:[NSMutableDictionary dictionary]]; } return (CFArrayRef)s->notes; } }

// ---- Sound
OSStatus CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(CFTypeRef b, size_t *need, SoundBuffers *out, size_t room, CFAllocatorRef x, CFAllocatorRef y, uint32_t flags, CFTypeRef *block) {
  MXESample *s = sample(b); if (block) *block = NULL; if (!s || !s->format || s->format->kind != 'soun') return WRONG; const Sound *f = &s->format->sound; bool apart = f->kind == 'lpcm' && f->flags & 32; UInt32 n = apart ? f->channels : 1; size_t size = offsetof(SoundBuffers, buffers) + n * sizeof(SoundBuffer); if (need) *need = size; if (!out) return 0; if (room < size) return NO_ROOM; if (!s->block) return NO_BLOCK;
  CFTypeRef whole; OSStatus e = CMBlockBufferCreateContiguous(NULL, (CFTypeRef)s->block, NULL, NULL, 0, 0, 0, &whole); if (e) return e; char *data = NULL; size_t all = CMBlockBufferGetDataLength(whole); if (all) CMBlockBufferGetDataPointer(whole, 0, NULL, NULL, &data);
  out->count = n; UInt32 each = (UInt32)(all / n); for (UInt32 k = 0; k < n; k++) out->buffers[k] = (SoundBuffer){apart ? 1 : f->channels, each, data + k * each}; if (block) *block = whole; else CFRelease(whole); return 0;
}
OSStatus CMAudioSampleBufferCreateReadyWithPacketDescriptions(CFAllocatorRef a, CFTypeRef block, CFTypeRef format, long n, Time at, const void *packets, CFTypeRef *out) {
  extern const Sound *CMAudioFormatDescriptionGetStreamBasicDescription(CFTypeRef); const Sound *f = CMAudioFormatDescriptionGetStreamBasicDescription(format); if (!f || !f->rate) return WRONG; Timing t = {CMTimeMake(f->packet_frames ? f->packet_frames : 1, (int32_t)f->rate), at, kCMTimeInvalid}; size_t each = f->packet_bytes; const struct { int64_t at; UInt32 frames, bytes; } *p = packets;
  size_t *sizes = p ? malloc((size_t)n * sizeof *sizes) : NULL; for (long i = 0; sizes && i < n; i++) sizes[i] = p[i].bytes; OSStatus e = CMSampleBufferCreateReady(a, block, format, n, 1, &t, sizes ? n : each ? 1 : 0, sizes ? sizes : &each, out); free(sizes); return e;
}
CFTypeRef MXESampleOfSound(NSData *data, const Sound *f, long count, Time time) {
  CFTypeRef block = NULL, format = NULL, out = NULL; CMBlockBufferCreateWithMemoryBlock(NULL, NULL, data.length, NULL, NULL, 0, data.length, 1, &block); if (block && data.length) CMBlockBufferReplaceDataBytes(data.bytes, block, 0, data.length); CMAudioFormatDescriptionCreate(NULL, f, 0, NULL, 0, NULL, NULL, &format);
  Timing t = {CMTimeMake(1, (int32_t)f->rate), time, kCMTimeInvalid}; size_t each = f->frame_bytes; CMSampleBufferCreate(NULL, block, true, NULL, NULL, format, count, 1, &t, 1, &each, &out); if (block) CFRelease(block); if (format) CFRelease(format); return out;
}
