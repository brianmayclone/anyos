// Times are complete. Samples and formats exist only for decoders, of which there are none.
#include <CoreFoundation/CoreFoundation.h>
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
OSStatus CMVideoFormatDescriptionCreate(CFAllocatorRef a, uint32_t codec, int32_t w, int32_t h, CFDictionaryRef x, CFTypeRef *out) { if (out) *out = NULL; return NONE; }
int64_t CMVideoFormatDescriptionGetDimensions(CFTypeRef f) { return 0; }
OSStatus CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef a, void *p, size_t n, CFAllocatorRef b, const void *c, size_t o, size_t l, uint32_t f, CFTypeRef *out) { if (out) *out = NULL; return NONE; }
OSStatus CMSampleBufferCreate(CFAllocatorRef a, CFTypeRef d, Boolean ready, void *call, void *x, CFTypeRef f, long n, long t, const void *times, long s, const size_t *sizes, CFTypeRef *out) { if (out) *out = NULL; return NONE; }
CFTypeRef CMSampleBufferGetImageBuffer(CFTypeRef b) { return NULL; } CFTypeRef CMSampleBufferGetFormatDescription(CFTypeRef b) { return NULL; } long CMSampleBufferGetNumSamples(CFTypeRef b) { return 0; } Time CMSampleBufferGetPresentationTimeStamp(CFTypeRef b) { return kCMTimeInvalid; }
