// Reads pictures into textures.
#import <AppKit/AppKit.h>
typedef struct { NSUInteger x, y, z, width, height, depth; } Region;
enum { RGBA8 = 70, RGBA8_SRGB = 71, READ = 1, SHARED = 0 };
NSString *const MTKTextureLoaderErrorDomain = @"MTKTextureLoaderErrorDomain", *const MTKTextureLoaderErrorKey = @"MTKTextureLoaderErrorKey", *const MTKTextureLoaderOptionAllocateMipmaps = @"MTKTextureLoaderOptionAllocateMipmaps", *const MTKTextureLoaderOptionGenerateMipmaps = @"MTKTextureLoaderOptionGenerateMipmaps",
  *const MTKTextureLoaderOptionSRGB = @"MTKTextureLoaderOptionSRGB", *const MTKTextureLoaderOptionTextureUsage = @"MTKTextureLoaderOptionTextureUsage", *const MTKTextureLoaderOptionTextureCPUCacheMode = @"MTKTextureLoaderOptionTextureCPUCacheMode", *const MTKTextureLoaderOptionTextureStorageMode = @"MTKTextureLoaderOptionTextureStorageMode",
  *const MTKTextureLoaderOptionCubeLayout = @"MTKTextureLoaderOptionCubeLayout", *const MTKTextureLoaderCubeLayoutVertical = @"MTKTextureLoaderCubeLayoutVertical", *const MTKTextureLoaderOptionOrigin = @"MTKTextureLoaderOptionOrigin", *const MTKTextureLoaderOriginTopLeft = @"MTKTextureLoaderOriginTopLeft",
  *const MTKTextureLoaderOriginBottomLeft = @"MTKTextureLoaderOriginBottomLeft", *const MTKTextureLoaderOriginFlippedVertically = @"MTKTextureLoaderOriginFlippedVertically";

@protocol MXEMetal
- (id)newTextureWithDescriptor:(id)d; - (void)replaceRegion:(Region)g mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)r; - (NSUInteger)mipmapLevelCount;
- (id)newCommandQueue; - (id)commandBuffer; - (id)blitCommandEncoder; - (void)generateMipmapsForTexture:(id)t; - (void)endEncoding; - (void)commit; - (void)waitUntilCompleted;
@end
@interface MXETextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m; @property NSUInteger usage, storageMode;
@end
@interface MTKTextureLoader : NSObject { id<MXEMetal, NSObject> _device; } @end

static id failed(NSError **e, NSString *why) { if (e) *e = [NSError errorWithDomain:MTKTextureLoaderErrorDomain code:0 userInfo:@{NSLocalizedDescriptionKey: why, MTKTextureLoaderErrorKey: why}]; return nil; }
@implementation MTKTextureLoader
- (id)initWithDevice:(id)d { if ((self = [super init])) _device = [d retain]; return self; } - (void)dealloc { [_device release]; [super dealloc]; } - (id)device { return _device; }
- (id)newTextureWithCGImage:(CGImageRef)i options:(NSDictionary *)o error:(NSError **)e {
  if (e) *e = nil; size_t w = i ? CGImageGetWidth(i) : 0, h = i ? CGImageGetHeight(i) : 0; if (!w || !h) return failed(e, @"There is no picture to load."); uint8_t *p = calloc(h, w * 4); if (!p) return failed(e, @"The picture is too large.");
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(p, w, h, 8, w * 4, s, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big); CGColorSpaceRelease(s); NSString *from = [o objectForKey:MTKTextureLoaderOptionOrigin];
  if (from && ![from isEqual:MTKTextureLoaderOriginTopLeft]) { CGContextTranslateCTM(c, 0, h); CGContextScaleCTM(c, 1, -1); }
  CGContextDrawImage(c, CGRectMake(0, 0, w, h), i); CGContextRelease(c); id srgb = [o objectForKey:MTKTextureLoaderOptionSRGB], usage = [o objectForKey:MTKTextureLoaderOptionTextureUsage], mode = [o objectForKey:MTKTextureLoaderOptionTextureStorageMode]; BOOL make = [[o objectForKey:MTKTextureLoaderOptionGenerateMipmaps] boolValue];
  MXETextureDescriptor *d = [NSClassFromString(@"MTLTextureDescriptor") texture2DDescriptorWithPixelFormat:!srgb || [srgb boolValue] ? RGBA8_SRGB : RGBA8 width:w height:h mipmapped:make || [[o objectForKey:MTKTextureLoaderOptionAllocateMipmaps] boolValue]]; d.usage = usage ? [usage unsignedIntegerValue] : READ; d.storageMode = mode ? [mode unsignedIntegerValue] : SHARED;
  id<MXEMetal, NSObject> t = [_device newTextureWithDescriptor:d]; if (t) [t replaceRegion:(Region){0, 0, 0, w, h, 1} mipmapLevel:0 withBytes:p bytesPerRow:w * 4]; free(p); if (!t) return failed(e, @"The texture was not made.");
  if (make && [t mipmapLevelCount] > 1) @autoreleasepool { id<MXEMetal, NSObject> q = [_device newCommandQueue], b = [q commandBuffer], x = [b blitCommandEncoder]; [x generateMipmapsForTexture:t]; [x endEncoding]; [b commit]; [b waitUntilCompleted]; [q release]; }
  return t;
}
- (id)newTextureWithData:(NSData *)d options:(NSDictionary *)o error:(NSError **)e { @autoreleasepool { NSBitmapImageRep *r = d ? [NSBitmapImageRep imageRepWithData:d] : nil; if (r) return [self newTextureWithCGImage:[r CGImage] options:o error:e]; } return failed(e, @"The format of the picture is unknown."); }
- (id)newTextureWithContentsOfURL:(NSURL *)u options:(NSDictionary *)o error:(NSError **)e { NSData *d = [NSData dataWithContentsOfURL:u options:0 error:e]; return d ? [self newTextureWithData:d options:o error:e] : nil; }
- (id)newTextureWithName:(NSString *)n scaleFactor:(CGFloat)k bundle:(NSBundle *)b options:(NSDictionary *)o error:(NSError **)e { NSImage *i = [(b ? b : [NSBundle mainBundle]) imageForResource:n]; CGImageRef c = [i CGImageForProposedRect:NULL context:nil hints:nil]; return c ? [self newTextureWithCGImage:c options:o error:e] : failed(e, @"There is no picture of this name."); }
- (NSArray *)newTexturesWithContentsOfURLs:(NSArray *)a options:(NSDictionary *)o error:(NSError **)e { NSMutableArray *all = [NSMutableArray new]; for (NSURL *u in a) { id t = [self newTextureWithContentsOfURL:u options:o error:e]; [all addObject:t ? t : (id)[NSNull null]]; [t release]; } return all; }
- (void)_later:(id (^)(NSError **))work then:(void (^)(id, NSError *))h { dispatch_async(dispatch_get_global_queue(0, 0), ^{ @autoreleasepool { NSError *e = nil; id t = work(&e); h(t, t ? nil : e); [t release]; } }); }
- (void)newTextureWithContentsOfURL:(NSURL *)u options:(NSDictionary *)o completionHandler:(void (^)(id, NSError *))h { [self _later:^(NSError **e) { return [self newTextureWithContentsOfURL:u options:o error:e]; } then:h]; }
- (void)newTextureWithData:(NSData *)d options:(NSDictionary *)o completionHandler:(void (^)(id, NSError *))h { [self _later:^(NSError **e) { return [self newTextureWithData:d options:o error:e]; } then:h]; }
- (void)newTextureWithCGImage:(CGImageRef)i options:(NSDictionary *)o completionHandler:(void (^)(id, NSError *))h { CGImageRetain(i); [self _later:^(NSError **e) { id t = [self newTextureWithCGImage:i options:o error:e]; CGImageRelease(i); return t; } then:h]; }
@end
