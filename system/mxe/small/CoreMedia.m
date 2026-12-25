// Times and samples of sound. Formats of films exist only for decoders, of which there are none.
#import <Foundation/Foundation.h>
#include <math.h>
typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
enum { VALID = 1, ROUNDED = 2, POSITIVE = 4, NEGATIVE = 8, INDEFINITE = 16, NONE = -12718 };
const Time kCMTimeZero = {0, 1, VALID, 0}, kCMTimeInvalid = {0, 0, 0, 0}, kCMTimePositiveInfinity = {0, 0, VALID | POSITIVE, 0}, kCMTimeNegativeInfinity = {0, 0, VALID | NEGATIVE, 0}, kCMTimeIndefinite = {0, 0, VALID | INDEFINITE, 0};
const CFStringRef kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms = CFSTR("SampleDescriptionExtensionAtoms");
static bool number(Time t) { return (t.flags & (VALID | POSITIVE | NEGATIVE | INDEFINITE)) == VALID && t.scale > 0; }
Time CMTimeMake(int64_t v, int32_t s) { return (Time){v, s, s > 0 ? VALID : 0, 0}; }
double CMTimeGetSeconds(Time t) { return number(t) ? (double)t.value / t.scale : t.flags & POSITIVE ? INFINITY : t.flags & NEGATIVE ? -INFINITY : NAN; }
Time CMTimeMakeWithSeconds(double s, int32_t scale) { if (scale <= 0 || !isfinite(s)) return kCMTimeInvalid; double v = s * scale, r = trunc(v); return (Time){(int64_t)r, scale, VALID | (r != v ? ROUNDED : 0), 0}; }
// Method 1: halves away from zero, 2: towards zero, 3: away from zero, 5: up, 6: down.
Time CMTimeConvertScale(Time t, int32_t scale, uint32_t method) {
  if (!number(t) || scale <= 0) return t; __int128 n = (__int128)t.value * scale; __int128 q = n / t.scale, r = n % t.scale; int sign = n < 0 ? -1 : 1; __int128 left = r < 0 ? -r : r;
  if (r && (method == 3 || ((method == 1 || method == 0 || method == 4) && left * 2 >= t.scale) || (method == 5 && sign > 0) || (method == 6 && sign < 0))) q += sign;
  return (Time){(int64_t)q, scale, t.flags | (r ? ROUNDED : 0), t.epoch};
}
int32_t CMTimeCompare(Time a, Time b) { if (number(a) && number(b)) { __int128 x = (__int128)a.value * b.scale, y = (__int128)b.value * a.scale; return x < y ? -1 : x > y; } double x = CMTimeGetSeconds(a), y = CMTimeGetSeconds(b); return x < y ? -1 : x > y; }
static Time sum(Time a, Time b, int sign) { if (!number(a)) return a; if (!number(b)) return b; int32_t s = a.scale == b.scale ? a.scale : a.scale > b.scale ? a.scale : b.scale; Time x = CMTimeConvertScale(a, s, 1), y = CMTimeConvertScale(b, s, 1); x.value += sign * y.value; x.flags |= y.flags; return x; }
Time CMTimeAdd(Time a, Time b) { return sum(a, b, 1); } Time CMTimeSubtract(Time a, Time b) { return sum(a, b, -1); }
Time CMTimeMultiply(Time t, int32_t n) { if (number(t)) t.value *= n; return t; }
Time CMTimeMultiplyByFloat64(Time t, double n) { return number(t) ? CMTimeMakeWithSeconds((double)t.value * n / t.scale, t.scale < 600 ? 600 * t.scale : t.scale) : t; }
typedef struct { Time start, length; } Range;
Range CMTimeRangeMake(Time start, Time length) { return (Range){start, length}; } Time CMTimeRangeGetEnd(Range r) { return CMTimeAdd(r.start, r.length); }
OSStatus CMVideoFormatDescriptionCreate(CFAllocatorRef a, uint32_t codec, int32_t w, int32_t h, CFDictionaryRef x, CFTypeRef *out) { if (out) *out = NULL; return NONE; }
int64_t CMVideoFormatDescriptionGetDimensions(CFTypeRef f) { return 0; }
OSStatus CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef a, void *p, size_t n, CFAllocatorRef b, const void *c, size_t o, size_t l, uint32_t f, CFTypeRef *out) { if (out) *out = NULL; return NONE; }
OSStatus CMSampleBufferCreate(CFAllocatorRef a, CFTypeRef d, Boolean ready, void *call, void *x, CFTypeRef f, long n, long t, const void *times, long s, const size_t *sizes, CFTypeRef *out) { if (out) *out = NULL; return NONE; }

// ---- Samples of sound. One object is the sample, its memory and its format; it does not change.
typedef struct { Float64 rate; UInt32 kind, flags, packet_bytes, packet_frames, frame_bytes, channels, bits, reserved; } Format;
typedef struct { UInt32 channels, bytes; void *data; } Buffer; typedef struct { UInt32 count; Buffer buffers[1]; } Buffers;
@interface MXESample : NSObject { @public NSData *data; Format format; long count; Time time; } @end
@implementation MXESample - (void)dealloc { [data release]; [super dealloc]; } @end
static MXESample *sample(CFTypeRef b) { return [(id)b isKindOfClass:[MXESample class]] ? (MXESample *)b : nil; }
/// For AVFoundation. With separate channels, one lies behind the other. The caller releases it.
CFTypeRef MXESampleOfSound(NSData *data, const Format *f, long count, Time time) { MXESample *s = [[MXESample alloc] init]; s->data = [data retain]; s->format = *f; s->count = count; s->time = time; return s; }
CFTypeRef CMSampleBufferGetImageBuffer(CFTypeRef b) { return NULL; } CFTypeRef CMSampleBufferGetFormatDescription(CFTypeRef b) { return sample(b); } CFTypeRef CMSampleBufferGetDataBuffer(CFTypeRef b) { return sample(b); }
long CMSampleBufferGetNumSamples(CFTypeRef b) { MXESample *s = sample(b); return s ? s->count : 0; } Time CMSampleBufferGetPresentationTimeStamp(CFTypeRef b) { MXESample *s = sample(b); return s ? s->time : kCMTimeInvalid; }
Time CMSampleBufferGetDuration(CFTypeRef b) { MXESample *s = sample(b); return s ? CMTimeMake(s->count, (int32_t)s->format.rate) : kCMTimeInvalid; } Boolean CMSampleBufferIsValid(CFTypeRef b) { return sample(b) != nil; } Boolean CMSampleBufferDataIsReady(CFTypeRef b) { return sample(b) != nil; }
// How long one sample lasts, when it is shown and when it is decoded.
typedef struct { Time length, shown, decoded; } Timing;
OSStatus CMSampleBufferGetSampleTimingInfo(CFTypeRef b, long i, Timing *out) {
  MXESample *s = sample(b); if (!s || !out || i < 0 || i >= s->count) return -12731;
  *out = (Timing){CMTimeMake(1, (int32_t)s->format.rate), s->time, kCMTimeInvalid}; out->shown = CMTimeAdd(s->time, CMTimeMake(i, (int32_t)s->format.rate)); return 0;
}
Time CMSampleBufferGetOutputPresentationTimeStamp(CFTypeRef b) { return CMSampleBufferGetPresentationTimeStamp(b); } Time CMSampleBufferGetOutputDecodeTimeStamp(CFTypeRef b) { return kCMTimeInvalid; }
uint32_t CMFormatDescriptionGetMediaType(CFTypeRef b) { return sample(b) ? 'soun' : 0; } uint32_t CMFormatDescriptionGetMediaSubType(CFTypeRef b) { return sample(b) ? 'lpcm' : 0; } const Format *CMAudioFormatDescriptionGetStreamBasicDescription(CFTypeRef b) { MXESample *s = sample(b); return s ? &s->format : NULL; }
size_t CMBlockBufferGetDataLength(CFTypeRef b) { return sample(b) ? sample(b)->data.length : 0; }
OSStatus CMBlockBufferCopyDataBytes(CFTypeRef b, size_t at, size_t n, void *out) { MXESample *s = sample(b); if (!s || !out || at > s->data.length || n > s->data.length - at) return -12704; memcpy(out, (const char *)s->data.bytes + at, n); return 0; }
OSStatus CMBlockBufferGetDataPointer(CFTypeRef b, size_t at, size_t *here, size_t *all, char **out) { MXESample *s = sample(b); if (!s || at >= s->data.length) return -12704; if (here) *here = s->data.length - at; if (all) *all = s->data.length; if (out) *out = (char *)s->data.bytes + at; return 0; }
OSStatus CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(CFTypeRef b, size_t *need, Buffers *out, size_t room, CFAllocatorRef x, CFAllocatorRef y, uint32_t flags, CFTypeRef *block) {
  MXESample *s = sample(b); if (block) *block = NULL; if (!s) return -12731; bool apart = s->format.flags & 32; UInt32 n = apart ? s->format.channels : 1, each = (UInt32)s->data.length / n; size_t size = offsetof(Buffers, buffers) + n * sizeof(Buffer); if (need) *need = size; if (!out) return 0; if (room < size) return -12737;
  out->count = n; for (UInt32 k = 0; k < n; k++) out->buffers[k] = (Buffer){apart ? 1 : s->format.channels, each, (char *)s->data.bytes + k * each}; if (block) *block = CFRetain(s); return 0;
}
