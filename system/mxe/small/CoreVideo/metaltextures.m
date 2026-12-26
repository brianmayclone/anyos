// Pictures of a film as Metal textures. Both use the same memory.
#import <Foundation/Foundation.h>
#include <objc/runtime.h>
#include "../../foundation/type.h"

enum { WRONG = -6661, NOT_FOR_METAL = -6683, PAGE = 4096, READ = 1 };

@protocol Metal
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
- (void)setUsage:(NSUInteger)u;
- (id)newBufferWithBytesNoCopy:(void *)p length:(NSUInteger)n options:(NSUInteger)o deallocator:(void (^)(void *, NSUInteger))d;
- (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)o bytesPerRow:(NSUInteger)r;
@end

extern const CFStringRef kCVMetalTextureUsage, kCVMetalTextureCacheMaximumTextureAgeKey;
extern void *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef b, size_t plane);
size_t CVPixelBufferGetPlaneCount(CFTypeRef b);
extern size_t CVPixelBufferGetBytesPerRowOfPlane(CFTypeRef b, size_t plane), CVPixelBufferGetHeightOfPlane(CFTypeRef b, size_t plane);
extern CFTypeID CVPixelBufferGetTypeID(void);

// Programs rely on textures that stay for a while after they gave them back.
@interface MXETextureCache : NSObject { @public id _device; NSUInteger _usage; NSTimeInterval _age; NSMutableArray *_kept; }
- (void)_keep:(id)t;
- (void)_drop:(BOOL)unused;
@end
@interface MXEPictureTexture : NSObject { @public id _texture; NSTimeInterval _made; }
@end
CF_TYPE(CVMetalTextureCache)
@implementation MXETextureCache
TYPE_ID(CVMetalTextureCache)
- (void)dealloc { [_kept release]; [_device release]; [super dealloc]; }
@end
CF_TYPE(CVMetalTexture)
@implementation MXEPictureTexture
TYPE_ID(CVMetalTexture)
- (void)dealloc { [_texture release]; [super dealloc]; }
@end

static NSUInteger usage(CFDictionaryRef d, NSUInteger otherwise) {
  id n = [(NSDictionary *)d objectForKey:(id)kCVMetalTextureUsage];
  return n ? [n unsignedIntegerValue] : otherwise;
}

@implementation MXETextureCache (Keeping)
- (void)_drop:(BOOL)unused {
  NSTimeInterval now = [NSDate timeIntervalSinceReferenceDate];
  NSMutableIndexSet *old = [NSMutableIndexSet indexSet];
  for (NSUInteger i = 0; i < [_kept count]; i++) {
    MXEPictureTexture *t = [_kept objectAtIndex:i];
    // Held by this list alone, and its texture by it alone.
    if (now - t->_made > _age || (unused && [t retainCount] == 1 && [t->_texture retainCount] == 1)) [old addIndex:i];
  }
  [_kept removeObjectsAtIndexes:old];
}
- (void)_keep:(MXEPictureTexture *)t {
  @synchronized (self) {
    [self _drop:NO];
    t->_made = [NSDate timeIntervalSinceReferenceDate];
    [_kept addObject:t];
  }
}
@end

int CVMetalTextureCacheCreate(CFAllocatorRef a, CFDictionaryRef c, id device, CFDictionaryRef t, CFTypeRef *out) {
  if (!out) return WRONG;
  *out = NULL;
  if (!device) return WRONG;
  MXETextureCache *cache = [[MXETextureCache alloc] init];
  cache->_device = [device retain];
  cache->_usage = usage(t, READ);
  cache->_kept = [[NSMutableArray alloc] init];
  id age = [(NSDictionary *)c objectForKey:(id)kCVMetalTextureCacheMaximumTextureAgeKey];
  cache->_age = age ? [age doubleValue] : 1;
  *out = (CFTypeRef)cache;
  return 0;
}

int CVMetalTextureCacheCreateTextureFromImage(CFAllocatorRef a, CFTypeRef cache, CFTypeRef image, CFDictionaryRef d, NSUInteger format,
                                              size_t width, size_t height, size_t plane, CFTypeRef *out) {
  if (!out) return WRONG;
  *out = NULL;
  if (!cache || !image || !width || !height) return WRONG;
  uint8_t *at = CVPixelBufferGetBaseAddressOfPlane(image, plane);
  size_t row = CVPixelBufferGetBytesPerRowOfPlane(image, plane), rows = CVPixelBufferGetHeightOfPlane(image, plane);
  if (!at || !row || height > rows) return WRONG;
  // A buffer starts at a page. It keeps the picture for as long as somebody uses the texture. Two parts of a picture can
  // meet within a page, so all parts that touch go into one buffer.
  uintptr_t from = (uintptr_t)at / PAGE, to = ((uintptr_t)at + row * rows - 1) / PAGE;
  for (size_t n = CVPixelBufferGetPlaneCount(image), i = 0; i < n * n; i++) {
    const uintptr_t p = (uintptr_t)CVPixelBufferGetBaseAddressOfPlane(image, i % n);
    const size_t bytes = CVPixelBufferGetBytesPerRowOfPlane(image, i % n) * CVPixelBufferGetHeightOfPlane(image, i % n);
    if (!p || !bytes || p / PAGE > to + 1 || (p + bytes - 1) / PAGE + 1 < from) continue;
    from = MIN(from, p / PAGE); to = MAX(to, (p + bytes - 1) / PAGE);
  }
  const size_t before = (uintptr_t)at - from * PAGE;
  CFRetain(image);
  id buffer = [(id<Metal>)((MXETextureCache *)cache)->_device newBufferWithBytesNoCopy:at - before length:(to - from + 1) * PAGE options:0
                                                                           deallocator:^(void *p, NSUInteger n) { CFRelease(image); }];
  if (!buffer) { CFRelease(image); return NOT_FOR_METAL; }
  id kind = [(id<Metal>)objc_getClass("MTLTextureDescriptor") texture2DDescriptorWithPixelFormat:format width:width height:height mipmapped:NO];
  [(id<Metal>)kind setUsage:usage(d, ((MXETextureCache *)cache)->_usage)];
  id texture = [(id<Metal>)buffer newTextureWithDescriptor:kind offset:before bytesPerRow:row];
  [buffer release];
  if (!texture) return NOT_FOR_METAL;
  MXEPictureTexture *t = [[MXEPictureTexture alloc] init];
  t->_texture = texture;
  [(MXETextureCache *)cache _keep:t];
  *out = (CFTypeRef)t;
  return 0;
}

id CVMetalTextureGetTexture(CFTypeRef t) { return t ? ((MXEPictureTexture *)t)->_texture : nil; }
Boolean CVMetalTextureIsFlipped(CFTypeRef t) { return true; }
void CVMetalTextureGetCleanTexCoords(CFTypeRef t, float a[2], float b[2], float c[2], float d[2]) {
  a[0] = 0; a[1] = 1; b[0] = 1; b[1] = 1; c[0] = 1; c[1] = 0; d[0] = 0; d[1] = 0;
}
void CVMetalTextureCacheFlush(CFTypeRef cache, uint64_t options) {
  if (cache) @synchronized ((id)cache) { [(MXETextureCache *)cache _drop:YES]; }
}
