// A layer that a program fills with Metal: drawable
#import <Foundation/Foundation.h>
#import <QuartzCore/QuartzCore.h>
#include <IOSurface/IOSurface.h>
#include <stdatomic.h>
typedef struct { double r, g, b, a; } Clear;
extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (id)newCommandQueue; - (id)commandBuffer; - (void)commit; - (void)waitUntilCompleted; - (id)renderCommandEncoderWithDescriptor:(id)d; - (void)endEncoding; - (void)presentDrawable:(id)d;
- (id)texture; - (NSUInteger)width; - (NSUInteger)drawableID; - (void)addPresentedHandler:(void (^)(id))h; - (void)present;
@end
@interface CAMetalLayer : CALayer
@property (strong) id device; @property NSUInteger pixelFormat, maximumDrawableCount; @property CGSize drawableSize; - (id)nextDrawable;
@end
@interface MTLRenderPassAttachmentDescriptor : NSObject
@property (strong) id texture; @property NSUInteger loadAction; @property Clear clearColor;
@end
@interface MTLRenderPassDescriptor : NSObject
+ (id)renderPassDescriptor; @property (readonly) NSArray *colorAttachments;
@end
static int bad, all; static void check(bool y, const char *what) { all++; if (!y) { bad++; printf("FAIL %s\n", what); } }
static void fill(id<Metal> q, id d, Clear c) { id<Metal> b = [q commandBuffer]; MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = [(id<Metal>)d texture]; a.loadAction = 2; a.clearColor = c; [(id<Metal>)[b renderCommandEncoderWithDescriptor:r] endEncoding]; [b presentDrawable:d]; [b commit]; [b waitUntilCompleted]; }
static uint32_t pixel(CALayer *l) { IOSurfaceRef s = (__bridge IOSurfaceRef)l.contents; return s ? *(uint32_t *)IOSurfaceGetBaseAddress(s) : 0; }
int main(void) {
  @autoreleasepool {
    id<Metal> d = MTLCreateSystemDefaultDevice(); if (!d) { puts("no device"); return 2; } id<Metal> q = [d newCommandQueue]; CAMetalLayer *l = [CAMetalLayer new]; check(![l nextDrawable], "no size, no picture"); l.device = d; l.bounds = CGRectMake(0, 0, 40, 30); l.contentsScale = 2; check(l.drawableSize.width == 80 && l.drawableSize.height == 60, "size of the layer");
    __block atomic_int told = 0; @autoreleasepool { id<Metal> p = [l nextDrawable]; check([(id<Metal>)[p texture] width] == 80 && [p drawableID], "picture"); [p addPresentedHandler:^(id x) { told++; }]; fill(q, p, (Clear){1, 0, 0, 1}); } check(told == 1, "told when shown"); check((pixel(l) & 0xffffff) == 0xff0000, "red");
    for (int i = 0; i < 100; i++) @autoreleasepool { fill(q, [l nextDrawable], (Clear){0, i & 1, 0, 1}); } check((pixel(l) & 0xffffff) == 0x00ff00, "hundred pictures");
    l.pixelFormat = 115; l.drawableSize = CGSizeMake(10, 10); @autoreleasepool { fill(q, [l nextDrawable], (Clear){0, 0, 4, 1}); } check((pixel(l) & 0xffffff) == 0x0000ff && IOSurfaceGetWidth((__bridge IOSurfaceRef)l.contents) == 10, "half precision, new size"); l.pixelFormat = 94; @autoreleasepool { fill(q, [l nextDrawable], (Clear){1, 0, 1, 1}); } check((pixel(l) & 0xffffff) == 0xff00ff, "ten bits");
    l.pixelFormat = 80; @autoreleasepool { NSMutableArray *held = [NSMutableArray new]; for (int i = 0; i < 3; i++) { id x = [l nextDrawable]; if (x) [held addObject:x]; } check(held.count == 3, "three at once"); CFTimeInterval t = CACurrentMediaTime(); check(![l nextDrawable] && CACurrentMediaTime() - t > .8, "a fourth waits a second"); } check([l nextDrawable] != nil, "given back unused");
  }
  printf("%d checks, %d failures\n", all, bad); return bad != 0;
}
