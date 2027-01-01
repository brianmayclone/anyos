// metalshow --show: draw a moving field of ribbons into a visible Metal layer.
#import <AppKit/AppKit.h>
#include <IOSurface/IOSurface.h>
#include <stdio.h>
#include <time.h>

extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (NSString *)name;
- (id)newLibraryWithSource:(NSString *)source options:(id)options error:(NSError **)error;
- (id)newFunctionWithName:(NSString *)name;
- (id)newRenderPipelineStateWithDescriptor:(id)p error:(NSError **)error;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)renderCommandEncoderWithDescriptor:(id)d;
- (void)setRenderPipelineState:(id)p;
- (void)setFragmentBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n;
- (void)endEncoding;
- (id)texture;
- (void)presentDrawable:(id)d;
- (void)commit;
- (void)waitUntilCompleted;
- (NSUInteger)status;
- (id)error;
@end
@interface CAMetalLayer : CALayer
@property (strong) id device;
@property NSUInteger pixelFormat;
@property CGSize drawableSize;
- (id)nextDrawable;
@end
@interface MTLRenderPipelineDescriptor : NSObject
@property (strong) id vertexFunction, fragmentFunction;
@property (readonly) NSArray *colorAttachments;
@end
@interface MTLRenderPipelineColorAttachmentDescriptor : NSObject
@property NSUInteger pixelFormat;
@end
@interface MTLRenderPassDescriptor : NSObject
+ (id)renderPassDescriptor;
@property (readonly) NSArray *colorAttachments;
@end
@interface MTLRenderPassAttachmentDescriptor : NSObject
@property (strong) id texture;
@property NSUInteger loadAction, storeAction;
@end

static NSString *const source = @R"(
#include <metal_stdlib>
using namespace metal;
struct Point { float4 pos [[position]]; float2 uv; };
vertex Point screen(uint i [[vertex_id]]) {
  Point p;
  p.pos = float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1);
  p.uv = p.pos.xy * .5f + .5f;
  return p;
}
fragment float4 waves(Point p [[stage_in]], constant float4 &clockData [[buffer(0)]]) {
  float x = p.uv.x, y = p.uv.y, t = clockData.x;
  // A changing corner pixel detects stale frames in the presented surface.
  if (x < .002f) return float4(clockData.yzw, 1);
  float h = y + .14f * sin(7.f*x + t) + .09f * sin(12.f*x - 1.7f*t);
  float a = .5f + .5f * cos(26.f*h + t);
  float b = .5f + .5f * sin(12.f*h - t + 6.f*x);
  float glow = a*a*a*a;
  return float4(.04f + .94f*b*a, .08f + .82f*(1.f-b)*a + .1f*glow,
                .17f + .62f*a + .21f*glow, 1);
}
)";

static BOOL draw(CAMetalLayer *layer, id<Metal> queue, id state, float seconds, unsigned frame) {
  id<Metal> drawable = [layer nextDrawable];
  if (!drawable) return NO;
  MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
  MTLRenderPassAttachmentDescriptor *color = pass.colorAttachments[0];
  color.texture = [drawable texture]; color.loadAction = 0; color.storeAction = 1;
  id<Metal> command = [queue commandBuffer], encoder = [command renderCommandEncoderWithDescriptor:pass];
  if (!encoder) return NO;
  // Use all three channels so reusing a stale pair of buffers cannot pass.
  unsigned tag = (frame + 1) * 0x37a5d9u & 0xffffff;
  float data[] = {seconds, (tag >> 16) / 255.f, ((tag >> 8) & 255) / 255.f, (tag & 255) / 255.f};
  [encoder setRenderPipelineState:state];
  [encoder setFragmentBytes:data length:sizeof data atIndex:0];
  [encoder drawPrimitives:4 vertexStart:0 vertexCount:4];
  [encoder endEncoding];
  [command presentDrawable:drawable];
  [command commit];
  [command waitUntilCompleted];
  if ([command status] != 4 || [command error]) return NO;
  IOSurfaceRef surface = (__bridge IOSurfaceRef)layer.contents;
  const uint32_t *pixels = surface ? IOSurfaceGetBaseAddress(surface) : NULL;
  return pixels && (pixels[0] & 0xffffff) == tag;
}

int main(int argc, char **argv) {
  @autoreleasepool {
    if (argc != 2 || ![@(argv[1]) isEqual:@"--show"]) { puts("usage: metalshow --show"); return 2; }
    [NSApplication sharedApplication];
    [NSApp finishLaunching];
    id<Metal> device = MTLCreateSystemDefaultDevice();
    if (!device) { puts("no Metal device"); return 2; }
    printf("MXE_SHOW name=\"%s\"\n", [device name].UTF8String); fflush(stdout);
    NSError *error = nil;
    id<Metal> lib = [device newLibraryWithSource:source options:nil error:&error];
    MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new];
    p.vertexFunction = [lib newFunctionWithName:@"screen"];
    p.fragmentFunction = [lib newFunctionWithName:@"waves"];
    ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 80;
    id state = lib ? [device newRenderPipelineStateWithDescriptor:p error:&error] : nil;
    id<Metal> queue = [device newCommandQueue];
    if (!state || !queue) { puts(error.localizedDescription.UTF8String ?: "no pipeline or queue"); return 1; }
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 640, 360)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    window.title = [@"Metal — " stringByAppendingString:[device name]];
    CAMetalLayer *layer = [CAMetalLayer new];
    layer.device = device; layer.pixelFormat = 80; layer.drawableSize = CGSizeMake(640, 360);
    window.contentView.layer = layer;
    window.contentView.wantsLayer = YES;
    [window center]; [window makeKeyAndOrderFront:nil];
    unsigned frames = 0, slowest = 0;
    uint64_t longest = 0;
    uint64_t start = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW), now = start;
    BOOL ok = start != 0;
    while (ok && now - start < 18000000000ULL) @autoreleasepool {
      NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSDefaultRunLoopMode dequeue:YES];
      if (event) [NSApp sendEvent:event];
      ok = draw(layer, queue, state, (now - start) * 1e-9, frames);
      if (ok) frames++;
      uint64_t end = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
      if (end < now) return 1;
      if (end - now > longest) { longest = end - now; slowest = frames; }
      now = end;
    }
    [window close];
    ok = ok && frames >= 2 && now >= start;
    if (ok) printf("MXE_SHOW total %.2f pictures per second, longest picture %.3f ms at %u\n",
                   frames * 1e9 / (now - start), longest / 1e6, slowest);
    printf("MXE_SHOW frames=%u failures=%d\n", frames, !ok);
    return !ok;
  }
}
