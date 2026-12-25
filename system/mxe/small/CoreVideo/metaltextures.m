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

extern const CFStringRef kCVMetalTextureUsage;
extern void *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef b, size_t plane);
extern size_t CVPixelBufferGetBytesPerRowOfPlane(CFTypeRef b, size_t plane), CVPixelBufferGetHeightOfPlane(CFTypeRef b, size_t plane);
extern CFTypeID CVPixelBufferGetTypeID(void);

@interface MXETextureCache : NSObject { @public id _device; NSUInteger _usage; }
@end
@interface MXEPictureTexture : NSObject { @public id _texture; }
@end
CF_TYPE(CVMetalTextureCache)
@implementation MXETextureCache
TYPE_ID(CVMetalTextureCache)
- (void)dealloc { [_device release]; [super dealloc]; }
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

int CVMetalTextureCacheCreate(CFAllocatorRef a, CFDictionaryRef c, id device, CFDictionaryRef t, CFTypeRef *out) {
  if (!out) return WRONG;
  *out = NULL;
  if (!device) return WRONG;
  MXETextureCache *cache = [[MXETextureCache alloc] init];
  cache->_device = [device retain];
  cache->_usage = usage(t, READ);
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
  // A buffer starts at a page. It keeps the picture for as long as somebody uses the texture.
  const size_t before = (uintptr_t)at % PAGE;
  CFRetain(image);
  id buffer = [(id<Metal>)((MXETextureCache *)cache)->_device newBufferWithBytesNoCopy:at - before length:before + row * rows options:0
                                                                           deallocator:^(void *p, NSUInteger n) { CFRelease(image); }];
  if (!buffer) { CFRelease(image); return NOT_FOR_METAL; }
  id kind = [(id<Metal>)objc_getClass("MTLTextureDescriptor") texture2DDescriptorWithPixelFormat:format width:width height:height mipmapped:NO];
  [(id<Metal>)kind setUsage:usage(d, ((MXETextureCache *)cache)->_usage)];
  id texture = [(id<Metal>)buffer newTextureWithDescriptor:kind offset:before bytesPerRow:row];
  [buffer release];
  if (!texture) return NOT_FOR_METAL;
  MXEPictureTexture *t = [[MXEPictureTexture alloc] init];
  t->_texture = texture;
  *out = (CFTypeRef)t;
  return 0;
}

id CVMetalTextureGetTexture(CFTypeRef t) { return t ? ((MXEPictureTexture *)t)->_texture : nil; }
Boolean CVMetalTextureIsFlipped(CFTypeRef t) { return true; }
void CVMetalTextureGetCleanTexCoords(CFTypeRef t, float a[2], float b[2], float c[2], float d[2]) {
  a[0] = 0; a[1] = 1; b[0] = 1; b[1] = 1; c[0] = 1; c[1] = 0; d[0] = 0; d[1] = 0;
}
// Nothing is kept once the program has let go of a texture.
void CVMetalTextureCacheFlush(CFTypeRef cache, uint64_t options) { }
