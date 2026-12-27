// Pictures of a video in memory: their parts, pools and notes.
#import <Foundation/Foundation.h>
#include <IOSurface/IOSurface.h>
extern const CFStringRef kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2;
extern int32_t CVPixelBufferCreate(CFAllocatorRef, size_t, size_t, uint32_t, CFDictionaryRef, CFTypeRef *), CVPixelBufferPoolCreate(CFAllocatorRef, CFDictionaryRef, CFDictionaryRef, CFTypeRef *), CVPixelBufferPoolCreatePixelBuffer(CFAllocatorRef, CFTypeRef, CFTypeRef *), CVPixelBufferLockBaseAddress(CFTypeRef, uint64_t);
extern int32_t CVPixelBufferCreateWithBytes(CFAllocatorRef, size_t, size_t, uint32_t, void *, size_t, void (*)(void *, const void *), void *, CFDictionaryRef, CFTypeRef *);
extern size_t CVPixelBufferGetPlaneCount(CFTypeRef), CVPixelBufferGetWidthOfPlane(CFTypeRef, size_t), CVPixelBufferGetHeightOfPlane(CFTypeRef, size_t), CVPixelBufferGetBytesPerRowOfPlane(CFTypeRef, size_t), CVPixelBufferGetBytesPerRow(CFTypeRef), CVPixelBufferGetDataSize(CFTypeRef);
extern void *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef, size_t), *CVPixelBufferGetBaseAddress(CFTypeRef); extern void CVBufferSetAttachment(CFTypeRef, CFStringRef, CFTypeRef, uint32_t), CVBufferPropagateAttachments(CFTypeRef, CFTypeRef), CVPixelBufferRelease(CFTypeRef); extern CFTypeRef CVBufferGetAttachment(CFTypeRef, CFStringRef, uint32_t *);
static int checks, failures, given;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
static void done(void *info, const void *m) { given += m == info; }
int main(void) { @autoreleasepool {
  CFTypeRef a = NULL, b = NULL, p = NULL; CHECK(CVPixelBufferCreate(NULL, 101, 51, '420v', NULL, &a) == 0 && a); CHECK(CVPixelBufferGetPlaneCount(a) == 2 && CVPixelBufferGetWidthOfPlane(a, 1) == 51 && CVPixelBufferGetHeightOfPlane(a, 1) == 26 && CVPixelBufferGetBytesPerRowOfPlane(a, 0) >= 101 && CVPixelBufferGetBytesPerRowOfPlane(a, 1) >= 102);
  CVPixelBufferLockBaseAddress(a, 0); size_t row = CVPixelBufferGetBytesPerRowOfPlane(a, 1); uint8_t *y = CVPixelBufferGetBaseAddressOfPlane(a, 0), *c = CVPixelBufferGetBaseAddressOfPlane(a, 1); CHECK(c >= y + 51 * CVPixelBufferGetBytesPerRowOfPlane(a, 0) && c + 26 * row <= y + CVPixelBufferGetDataSize(a) && !CVPixelBufferGetBaseAddressOfPlane(a, 2)); memset(c, 7, 26 * row); CHECK(y[0] == 0);
  CHECK(CVPixelBufferCreate(NULL, 8, 8, 'zzzz', NULL, &b) == -6680 && !b); CHECK(CVPixelBufferCreate(NULL, 0, 8, 'BGRA', NULL, &b) == -6681);
  uint32_t mine[4] = {1, 2, 3, 4}; CHECK(CVPixelBufferCreateWithBytes(NULL, 2, 2, 'BGRA', mine, 8, done, mine, NULL, &b) == 0 && CVPixelBufferGetBaseAddress(b) == mine && CVPixelBufferGetBytesPerRow(b) == 8 && CVPixelBufferGetPlaneCount(b) == 0);
  CVBufferSetAttachment(a, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, 1); CVBufferSetAttachment(a, CFSTR("own"), CFSTR("x"), 0); CVBufferPropagateAttachments(a, b); uint32_t mode = 9; CHECK(CVBufferGetAttachment(b, kCVImageBufferYCbCrMatrixKey, &mode) == kCVImageBufferYCbCrMatrix_ITU_R_709_2 && mode == 1 && !CVBufferGetAttachment(b, CFSTR("own"), NULL));
  CVPixelBufferRelease(b); CHECK(given == 1); CVPixelBufferRelease(a);
  NSDictionary *d = @{(__bridge id)kCVPixelBufferPixelFormatTypeKey: @((uint32_t)'BGRA'), (__bridge id)kCVPixelBufferWidthKey: @64, (__bridge id)kCVPixelBufferHeightKey: @32}; CHECK(CVPixelBufferPoolCreate(NULL, NULL, (__bridge CFDictionaryRef)d, &p) == 0);
  CHECK(CVPixelBufferPoolCreatePixelBuffer(NULL, p, &a) == 0 && CVPixelBufferPoolCreatePixelBuffer(NULL, p, &b) == 0); void *m = CVPixelBufferGetBaseAddress(a); CHECK(m != CVPixelBufferGetBaseAddress(b)); CVPixelBufferRelease(a); CHECK(CVPixelBufferPoolCreatePixelBuffer(NULL, p, &a) == 0 && CVPixelBufferGetBaseAddress(a) == m); CFRelease(p); CVPixelBufferRelease(a); CVPixelBufferRelease(b);
  // Films in memory that other processes can have too. A used one is not given out again.
  extern const CFStringRef kCVPixelBufferIOSurfacePropertiesKey; extern IOSurfaceRef CVPixelBufferGetIOSurface(CFTypeRef); extern int32_t CVPixelBufferCreateWithIOSurface(CFAllocatorRef, IOSurfaceRef, CFDictionaryRef, CFTypeRef *);
  CFTypeRef films = NULL, one = NULL, two = NULL, view = NULL; NSDictionary *how = @{(__bridge id)kCVPixelBufferPixelFormatTypeKey: @((uint32_t)'420v'), (__bridge id)kCVPixelBufferWidthKey: @64, (__bridge id)kCVPixelBufferHeightKey: @32, (__bridge id)kCVPixelBufferIOSurfacePropertiesKey: @{}};
  CHECK(!CVPixelBufferPoolCreate(NULL, NULL, (__bridge CFDictionaryRef)how, &films) && !CVPixelBufferPoolCreatePixelBuffer(NULL, films, &one)); IOSurfaceRef s = CVPixelBufferGetIOSurface(one);
  CHECK(s && IOSurfaceGetPlaneCount(s) == 2 && IOSurfaceGetPixelFormat(s) == '420v' && IOSurfaceGetWidthOfPlane(s, 1) == 32 && IOSurfaceGetBaseAddressOfPlane(s, 1) == CVPixelBufferGetBaseAddressOfPlane(one, 1) && CVPixelBufferGetPlaneCount(one) == 2);
  CHECK(!CVPixelBufferCreateWithIOSurface(NULL, s, NULL, &view) && CVPixelBufferGetPlaneCount(view) == 2 && CVPixelBufferGetHeightOfPlane(view, 1) == 16 && CVPixelBufferGetBaseAddressOfPlane(view, 1) == CVPixelBufferGetBaseAddressOfPlane(one, 1)); CVPixelBufferRelease(view);
  uint32_t number = IOSurfaceGetID(s); CVPixelBufferRelease(one); CHECK(!CVPixelBufferPoolCreatePixelBuffer(NULL, films, &one) && IOSurfaceGetID(CVPixelBufferGetIOSurface(one)) == number);
  s = CVPixelBufferGetIOSurface(one); CFRetain(s); IOSurfaceIncrementUseCount(s); CVPixelBufferRelease(one); CHECK(!CVPixelBufferPoolCreatePixelBuffer(NULL, films, &two) && CVPixelBufferGetIOSurface(two) != s); IOSurfaceDecrementUseCount(s); CFRelease(s); CVPixelBufferRelease(two); CFRelease(films);
  printf("video: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
