// The view of MetalKit: size, passes with depth and samples, delegate, pictures as textures.
#import <AppKit/AppKit.h>
#include <IOSurface/IOSurface.h>
typedef struct { double r, g, b, a; } Clear; typedef struct { NSUInteger x, y, z, w, h, d; } Box;
extern id MTLCreateSystemDefaultDevice(void); extern NSString *const MTKTextureLoaderOptionSRGB, *const MTKTextureLoaderOptionGenerateMipmaps, *const MTKTextureLoaderOptionOrigin, *const MTKTextureLoaderOriginBottomLeft;
@protocol Metal
- (id)newCommandQueue; - (id)commandBuffer; - (void)commit; - (void)waitUntilCompleted; - (id)renderCommandEncoderWithDescriptor:(id)d; - (void)endEncoding; - (void)presentDrawable:(id)d; - (id)texture; - (NSUInteger)width; - (NSUInteger)height; - (NSUInteger)sampleCount; - (NSUInteger)mipmapLevelCount;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l;
@end
@interface MTKView : NSView
- (id)initWithFrame:(NSRect)r device:(id)d; @property (nonatomic) NSUInteger depthStencilPixelFormat, sampleCount; @property (nonatomic, assign) id delegate; @property (nonatomic) Clear clearColor; @property (nonatomic, getter=isPaused) BOOL paused; @property (nonatomic) CGSize drawableSize;
@property (nonatomic, readonly) id currentDrawable, currentRenderPassDescriptor, depthStencilTexture, multisampleColorTexture; - (void)draw;
@end
@interface MTKTextureLoader : NSObject
- (id)initWithDevice:(id)d; - (id)newTextureWithCGImage:(CGImageRef)i options:(NSDictionary *)o error:(NSError **)e; - (id)newTextureWithData:(NSData *)d options:(NSDictionary *)o error:(NSError **)e;
@end
static int bad, all; static void check(bool y, const char *what) { all++; if (!y) { bad++; printf("FAIL %s\n", what); } }
@interface Painter : NSObject { @public int drawn; CGSize size; id<Metal> queue; } @end
@implementation Painter
- (void)mtkView:(MTKView *)v drawableSizeWillChange:(CGSize)s { size = s; }
- (void)drawInMTKView:(MTKView *)v { id<Metal> b = [queue commandBuffer]; id p = v.currentRenderPassDescriptor; check(p != nil, "pass"); [[b renderCommandEncoderWithDescriptor:p] endEncoding]; [b presentDrawable:v.currentDrawable]; [b commit]; [b waitUntilCompleted]; drawn++; }
@end
static uint32_t pixel(NSView *v) { IOSurfaceRef s = (__bridge IOSurfaceRef)v.layer.contents; return s ? *(uint32_t *)IOSurfaceGetBaseAddress(s) & 0xffffff : 1; }
int main(void) {
  @autoreleasepool {
    id<Metal, NSObject> d = MTLCreateSystemDefaultDevice(); if (!d) { puts("no device"); return 2; } Painter *p = [Painter new]; p->queue = [d newCommandQueue];
    MTKView *v = [[MTKView alloc] initWithFrame:NSMakeRect(0, 0, 40, 30) device:d]; v.paused = YES; v.delegate = p; v.clearColor = (Clear){1, 0, 0, 1}; [v draw]; CGFloat k = v.layer.contentsScale;
    check(p->drawn == 1 && p->size.width == 40 * k && p->size.height == 30 * k, "size told"); check(pixel(v) == 0xff0000, "red");
    v.depthStencilPixelFormat = 260; v.sampleCount = 4; v.clearColor = (Clear){0, 1, 0, 1}; [v draw]; check(pixel(v) == 0x00ff00, "green with samples and depth"); check([(id<Metal>)v.depthStencilTexture sampleCount] == 4 && [(id<Metal>)v.multisampleColorTexture sampleCount] == 4, "samples");
    [v setFrameSize:NSMakeSize(50, 20)]; check(p->size.width == 50 * k, "new size"); [v draw]; check([(id<Metal>)[v.currentDrawable texture] height] == 20 * k, "new picture"); v.drawableSize = CGSizeMake(7, 9); [v draw]; check(p->size.width == 7 && [(id<Metal>)[v.currentDrawable texture] width] == 7, "own size");
    v.delegate = nil; [v draw]; // The view must live with nobody who draws.
    uint32_t in[4] = {0xff0000ff, 0xff00ff00, 0xffff0000, 0xffffffff}, got[4]; CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGContextRef c = CGBitmapContextCreate(in, 2, 2, 8, 8, s, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big); CGImageRef i = CGBitmapContextCreateImage(c); NSError *e = nil;
    MTKTextureLoader *l = [[MTKTextureLoader alloc] initWithDevice:d]; id<Metal> t = [l newTextureWithCGImage:i options:@{MTKTextureLoaderOptionSRGB: @NO, MTKTextureLoaderOptionGenerateMipmaps: @YES} error:&e]; check(t && [t mipmapLevelCount] == 2, "texture"); [t getBytes:got bytesPerRow:8 fromRegion:(Box){0, 0, 0, 2, 2, 1} mipmapLevel:0]; check(!memcmp(in, got, 16), "same picture");
    [t getBytes:got bytesPerRow:4 fromRegion:(Box){0, 0, 0, 1, 1, 1} mipmapLevel:1]; check(abs((int)(got[0] & 255) - 128) < 3, "smaller picture"); t = [l newTextureWithCGImage:i options:@{MTKTextureLoaderOptionSRGB: @NO, MTKTextureLoaderOptionOrigin: MTKTextureLoaderOriginBottomLeft} error:&e]; [t getBytes:got bytesPerRow:8 fromRegion:(Box){0, 0, 0, 2, 2, 1} mipmapLevel:0]; check(got[0] == in[2] && got[3] == in[1], "upside down");
    check(![l newTextureWithData:[@"no picture" dataUsingEncoding:4] options:nil error:&e] && e, "junk");
  }
  printf("%d checks, %d failures\n", all, bad); return bad != 0;
}
