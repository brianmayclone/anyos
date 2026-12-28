// Points and lengths of time.
#import <Foundation/Foundation.h>
#include <math.h>
typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
enum { VALID = 1, ROUNDED = 2, POSITIVE = 4, NEGATIVE = 8, INDEFINITE = 16 };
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
const CFStringRef kCMFormatDescriptionExtension_VerbatimSampleDescription = CFSTR("VerbatimSampleDescription");
const CFStringRef kCMFormatDescriptionExtension_ContentLightLevelInfo = CFSTR("ContentLightLevelInfo"), kCMFormatDescriptionExtension_Depth = CFSTR("Depth"), kCMFormatDescriptionExtension_FormatName = CFSTR("FormatName"), kCMFormatDescriptionExtension_MasteringDisplayColorVolume = CFSTR("MasteringDisplayColorVolume");
const CFStringRef kCMFormatDescriptionTransferFunction_ITU_R_2020 = CFSTR("ITU_R_2020"), kCMFormatDescriptionTransferFunction_Linear = CFSTR("Linear"), kCMFormatDescriptionTransferFunction_sRGB = CFSTR("IEC_sRGB");
