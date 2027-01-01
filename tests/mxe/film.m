// Decodes films through VideoToolbox, and the parts of CoreMedia that samples consist of.
#import <Foundation/Foundation.h>
#include "film.h"
typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
typedef struct { Time length, shown, decoded; } Timing;
typedef struct { int32_t width, height; } Extent;
typedef struct { void (*call)(void *, void *, OSStatus, uint32_t, CFTypeRef, Time, Time); void *info; } Record;
extern Time CMTimeMake(int64_t, int32_t); extern const Time kCMTimeInvalid;
extern OSStatus CMVideoFormatDescriptionCreateFromH264ParameterSets(CFAllocatorRef, size_t, const uint8_t *const *, const size_t *, int, CFTypeRef *), CMVideoFormatDescriptionCreateFromHEVCParameterSets(CFAllocatorRef, size_t, const uint8_t *const *, const size_t *, int, CFDictionaryRef, CFTypeRef *);
extern OSStatus CMVideoFormatDescriptionGetH264ParameterSetAtIndex(CFTypeRef, size_t, const uint8_t **, size_t *, size_t *, int *), CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(CFTypeRef, size_t, const uint8_t **, size_t *, size_t *, int *);
extern Extent CMVideoFormatDescriptionGetDimensions(CFTypeRef); extern uint32_t CMFormatDescriptionGetMediaSubType(CFTypeRef);
extern OSStatus CMBlockBufferCreateEmpty(CFAllocatorRef, uint32_t, uint32_t, CFTypeRef *), CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef, void *, size_t, CFAllocatorRef, const void *, size_t, size_t, uint32_t, CFTypeRef *), CMBlockBufferAppendMemoryBlock(CFTypeRef, void *, size_t, CFAllocatorRef, const void *, size_t, size_t, uint32_t), CMBlockBufferCopyDataBytes(CFTypeRef, size_t, size_t, void *), CMBlockBufferReplaceDataBytes(const void *, CFTypeRef, size_t, size_t);
extern Boolean CMBlockBufferIsRangeContiguous(CFTypeRef, size_t, size_t); extern size_t CMBlockBufferGetDataLength(CFTypeRef), CMSampleBufferGetTotalSampleSize(CFTypeRef); extern CFArrayRef CMSampleBufferGetSampleAttachmentsArray(CFTypeRef, Boolean);
extern OSStatus CMSampleBufferCreate(CFAllocatorRef, CFTypeRef, Boolean, void *, void *, CFTypeRef, long, long, const Timing *, long, const size_t *, CFTypeRef *); extern Time CMSampleBufferGetPresentationTimeStamp(CFTypeRef);
extern OSStatus VTDecompressionSessionCreate(CFAllocatorRef, CFTypeRef, CFDictionaryRef, CFDictionaryRef, const Record *, CFTypeRef *), VTDecompressionSessionDecodeFrame(CFTypeRef, CFTypeRef, uint32_t, void *, uint32_t *), VTDecompressionSessionWaitForAsynchronousFrames(CFTypeRef); extern void VTDecompressionSessionInvalidate(CFTypeRef);
extern OSStatus VTPixelTransferSessionCreate(CFAllocatorRef, CFTypeRef *), VTPixelTransferSessionTransferImage(CFTypeRef, CFTypeRef, CFTypeRef); extern int32_t CVPixelBufferCreate(CFAllocatorRef, size_t, size_t, uint32_t, CFDictionaryRef, CFTypeRef *);
extern uint32_t CVPixelBufferGetPixelFormatType(CFTypeRef); extern size_t CVPixelBufferGetWidth(CFTypeRef), CVPixelBufferGetPlaneCount(CFTypeRef); extern void *CVPixelBufferGetBaseAddress(CFTypeRef), *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef, size_t); extern const CFStringRef kCVPixelBufferPixelFormatTypeKey;
static int checks, failures, bad, got, later; static int seen[16]; static uint32_t kind; static CFTypeRef last;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
static void done(void *info, void *own, OSStatus status, uint32_t flags, CFTypeRef b, Time shown, Time length) {
  if (status || !b || info != &got || shown.value != (intptr_t)own * 2 + 1 || length.value != 1) { bad++; return; } kind = CVPixelBufferGetPixelFormatType(b); later += flags & 1; void *y = CVPixelBufferGetPlaneCount(b) ? CVPixelBufferGetBaseAddressOfPlane(b, 0) : CVPixelBufferGetBaseAddress(b);
  int v = kind == 'x420' ? ((uint16_t *)y)[100] >> 8 : ((uint8_t *)y)[100]; if (got < 16) seen[got] = v; got++; if (last) CFRelease(last); last = CFRetain(b);
}
typedef struct { const uint8_t *at; size_t n; } Unit;
static int split(const uint8_t *d, size_t n, Unit *u) { int c = 0; for (size_t i = 0; i + 3 <= n; i++) if (!d[i] && !d[i + 1] && d[i + 2] == 1) { if (c) u[c - 1].n = (size_t)(d + i - u[c - 1].at); u[c++] = (Unit){d + i + 3, n - i - 3}; i += 2; } return c; }
static void film(const uint8_t *d, size_t n, bool hevc, uint32_t want, uint32_t flags) {
  Unit u[32]; int c = split(d, n, u), k = 0; const uint8_t *sets[4]; size_t sizes[4]; while (k < c && k < 4 && (hevc ? (u[k].at[0] >> 1 & 63) >= 32 : (u[k].at[0] & 31) >= 7)) { sets[k] = u[k].at; sizes[k] = u[k].n; k++; }
  CFTypeRef f = NULL, s = NULL; OSStatus e = hevc ? CMVideoFormatDescriptionCreateFromHEVCParameterSets(NULL, (size_t)k, sets, sizes, 4, NULL, &f) : CMVideoFormatDescriptionCreateFromH264ParameterSets(NULL, (size_t)k, sets, sizes, 4, &f); CHECK(!e && f); if (!f) return;
  Extent x = CMVideoFormatDescriptionGetDimensions(f); CHECK(x.width == 64 && x.height == 48 && CMFormatDescriptionGetMediaSubType(f) == (hevc ? 'hvc1' : 'avc1')); const uint8_t *p = NULL; size_t size = 0, count = 0; int header = 0;
  e = hevc ? CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(f, 1, &p, &size, &count, &header) : CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, 1, &p, &size, &count, &header); CHECK(!e && header == 4 && count == (size_t)k && size == sizes[1] && !memcmp(p, sets[1], size));
  Record r = {done, &got}; got = bad = later = 0; NSDictionary *a = want ? @{(__bridge id)kCVPixelBufferPixelFormatTypeKey: @(want)} : nil; e = VTDecompressionSessionCreate(NULL, f, NULL, (__bridge CFDictionaryRef)a, &r, &s); CHECK(!e && s); if (!s) return;
  for (int i = k; i < c; i++) {
    // The length lies in a part of its own, so the block has two.
    uint32_t *head = malloc(4); *head = CFSwapInt32HostToBig((uint32_t)u[i].n); CFTypeRef b = NULL, m = NULL; CMBlockBufferCreateWithMemoryBlock(NULL, head, 4, kCFAllocatorMalloc, NULL, 0, 4, 0, &b); void *mine = malloc(u[i].n); memcpy(mine, u[i].at, u[i].n); CMBlockBufferAppendMemoryBlock(b, mine, u[i].n, kCFAllocatorNull, NULL, 0, u[i].n, 0);
    CHECK(CMBlockBufferGetDataLength(b) == u[i].n + 4 && !CMBlockBufferIsRangeContiguous(b, 0, 0) && CMBlockBufferIsRangeContiguous(b, 4, 0)); Timing t = {CMTimeMake(1, 25), CMTimeMake((i - k) * 2 + 1, 50), kCMTimeInvalid}; size_t all = u[i].n + 4;
    CHECK(!CMSampleBufferCreate(NULL, b, true, NULL, NULL, f, 1, 1, &t, 1, &all, &m) && CMSampleBufferGetTotalSampleSize(m) == all && CMSampleBufferGetPresentationTimeStamp(m).value == (i - k) * 2 + 1); CHECK(!VTDecompressionSessionDecodeFrame(s, m, flags, (void *)(intptr_t)(i - k), NULL)); memset(mine, 0, u[i].n); CFRelease(m); CFRelease(b); free(mine);
  }
  VTDecompressionSessionWaitForAsynchronousFrames(s); CHECK(got == 8 && !bad && (later == 8) == (flags & 1)); int sorted = 0, wrong = 0; for (int v = 0; v < 8; v++) { bool any = false; for (int i = 0; i < got; i++) { int luma = want == 'BGRA' ? 0 : seen[i] - (40 + v * 20); any |= luma >= -2 && luma <= 2; } wrong += !any; } for (int i = 1; i < got; i++) sorted += seen[i] > seen[i - 1];
  if (want != 'BGRA') { if (wrong || sorted == 7) for (int i = 0; i < got; i++) printf("%d ", seen[i]); CHECK(!wrong && sorted < 7); } VTDecompressionSessionInvalidate(s); CHECK(VTDecompressionSessionDecodeFrame(s, f, 0, NULL, NULL) == -12903); CFRelease(s); CFRelease(f);
}
int main(void) { @autoreleasepool {
  film(h264, sizeof h264, false, 0, 0); CHECK(kind == '420v'); film(h264, sizeof h264, false, 0, 1); film(hevc, sizeof hevc, true, 0, 0); CHECK(kind == 'x420'); film(hevc, sizeof hevc, true, '420v', 1); CHECK(kind == '420v'); film(h264, sizeof h264, false, 'BGRA', 0); CHECK(kind == 'BGRA' && CVPixelBufferGetWidth(last) == 64);
  uint8_t *px = CVPixelBufferGetBaseAddress(last); CHECK(px[3] == 255 && px[2] > px[1] + 20); CFTypeRef t = NULL, small = NULL; CHECK(!VTPixelTransferSessionCreate(NULL, &t) && !CVPixelBufferCreate(NULL, 32, 24, 'BGRA', NULL, &small)); CHECK(!VTPixelTransferSessionTransferImage(t, last, small)); uint8_t *q = CVPixelBufferGetBaseAddress(small); CHECK(abs(q[0] - px[0]) < 4 && abs(q[2] - px[2]) < 4); CFRelease(t); CFRelease(small);
  CFTypeRef b = NULL; char out[8] = {0}; CHECK(!CMBlockBufferCreateEmpty(NULL, 0, 0, &b) && !CMBlockBufferAppendMemoryBlock(b, NULL, 4, NULL, NULL, 0, 4, 1) && !CMBlockBufferAppendMemoryBlock(b, NULL, 4, NULL, NULL, 0, 4, 1)); CHECK(!CMBlockBufferReplaceDataBytes("abcdef", b, 1, 6) && !CMBlockBufferCopyDataBytes(b, 1, 6, out) && !strcmp(out, "abcdef") && CMBlockBufferCopyDataBytes(b, 4, 5, out)); CFRelease(b);
  if (last) CFRelease(last); printf("film: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
