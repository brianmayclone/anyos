// SPDX-License-Identifier: MIT
// A Mach-O application that presents an MSL render pass through CAMetalLayer.
#import <AppKit/AppKit.h>
#include <IOSurface/IOSurface.h>
#include <stdio.h>

extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (id)newLibraryWithSource:(NSString *)source options:(id)options error:(NSError **)error;
- (id)newFunctionWithName:(NSString *)name;
- (id)newRenderPipelineStateWithDescriptor:(id)desc error:(NSError **)error;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)renderCommandEncoderWithDescriptor:(id)desc;
- (void)setRenderPipelineState:(id)pipeline;
- (void)drawPrimitives:(NSUInteger)type vertexStart:(NSUInteger)first vertexCount:(NSUInteger)n;
- (void)endEncoding;
- (void)presentDrawable:(id)drawable;
- (void)commit;
- (void)waitUntilCompleted;
- (NSError *)error;
- (id)texture;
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

enum { Width = 480, Height = 300, BGRA8 = 80, TriangleStrip = 4, Store = 1 };

// The rings pass both behind and in front of the planet. The asymmetric
// moon and shadow make a vertical flip or an R/B swap easy to detect.
static NSString *const shader = @R"(
#include <metal_stdlib>
using namespace metal;
struct Vertex { float4 position [[position]]; float2 pixel; };
vertex Vertex corner(uint i [[vertex_id]]) {
    float x = i & 1 ? 1 : 0, y = i & 2 ? 1 : 0;
    Vertex v;
    v.position = float4(2*x - 1, 1 - 2*y, 0, 1);
    v.pixel = float2(480*x, 300*y);
    return v;
}
fragment float4 orbit(Vertex v [[stage_in]]) {
    float2 p = v.pixel - float2(240,150);
    float h = p.y + .22f*p.x;
    float ring = p.x*p.x + 16*h*h;
    float3 c = float3(12, 19, 47) + float3(22, 16, 29) * (v.pixel.y/300);
    uint x = uint(v.pixel.x), y = uint(v.pixel.y);
    uint star = (x*1021u + y*7109u) ^ (x*y*17u);
    if ((star & 1023u) == 1u) c = float3(174,209,255);
    float2 moon = v.pixel - float2(76,56);
    if (dot(moon,moon) < 400) c = float3(236,245,255);
    bool planet = dot(p,p) < 95*95;
    if (planet) {
        c = float3(255,155,83);
        if (h < -32) c = float3(255,206,117);
        if (h > 14) c = float3(241,89,85);
        if (h > 66) c = float3(185,55,96);
        float2 lit = p + float2(33,19);
        if (dot(lit,lit) > 102*102) c = float3(131,52,109);
    }
    if (!planet || h > 0) {
        if (ring > 145*145 && ring < 175*175) c = float3(51,220,204);
        if (ring > 175*175 && ring < 182*182) c = float3(172,252,238);
        if (ring > 193*193 && ring < 196*196) c = float3(97,137,213);
    }
    return float4(c/255, 1);
}
)";

static int render(CAMetalLayer *layer) {
    id<Metal> device = layer.device, drawable = [layer nextDrawable];
    if (!device || !drawable) return 31;
    NSError *error = nil;
    id<Metal> library = [device newLibraryWithSource:shader options:nil error:&error];
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [library newFunctionWithName:@"corner"];
    desc.fragmentFunction = [library newFunctionWithName:@"orbit"];
    MTLRenderPipelineColorAttachmentDescriptor *format = desc.colorAttachments[0];
    format.pixelFormat = layer.pixelFormat;
    id state = library ? [device newRenderPipelineStateWithDescriptor:desc error:&error] : nil;
    if (!state) {
        fprintf(stderr, "Metal shader error %s\n", error.localizedDescription.UTF8String);
        return 32;
    }
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    MTLRenderPassAttachmentDescriptor *target = pass.colorAttachments[0];
    target.texture = [drawable texture];
    target.loadAction = 0;
    target.storeAction = Store;
    id<Metal> queue = [device newCommandQueue], buffer = [queue commandBuffer];
    id<Metal> encoder = [buffer renderCommandEncoderWithDescriptor:pass];
    if (!encoder) return 33;
    [encoder setRenderPipelineState:state];
    [encoder drawPrimitives:TriangleStrip vertexStart:0 vertexCount:4];
    [encoder endEncoding];
    [buffer presentDrawable:drawable];
    [buffer commit];
    [buffer waitUntilCompleted];
    if ([buffer error]) return 34;
    IOSurfaceRef surface = (__bridge IOSurfaceRef)layer.contents;
    if (!surface || IOSurfaceGetWidth(surface) != Width || IOSurfaceGetHeight(surface) != Height) return 35;
    const uint8_t *base = IOSurfaceGetBaseAddress(surface);
    size_t row = IOSurfaceGetBytesPerRow(surface);
    const unsigned samples[][3] = {{76,56,0xecf5ff}, {240,150,0xff9b53},
                                   {240,190,0x33dccc}, {240,210,0xf15955}};
    for (unsigned i = 0; i < sizeof samples / sizeof samples[0]; i++) {
        const unsigned *s = samples[i];
        uint32_t rgb = ((const uint32_t *)(base + row*s[1]))[s[0]] & 0xffffff;
        if (rgb != s[2]) {
            fprintf(stderr, "Metal pixel %u,%u is %06x, expected %06x\n", s[0], s[1], rgb, s[2]);
            return 36;
        }
    }
    return 0;
}

int main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app finishLaunching];
        NSRect rect = NSMakeRect(0, 0, Width, Height);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:rect
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
            backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.title = @"Orbit   /   Metal on ARM64";
        NSView *view = [[NSView alloc] initWithFrame:rect];
        CAMetalLayer *layer = [CAMetalLayer layer];
        layer.device = MTLCreateSystemDefaultDevice();
        layer.pixelFormat = BGRA8;
        layer.drawableSize = rect.size;
        view.layer = layer;
        view.wantsLayer = YES;
        [window.contentView addSubview:view];
        [window center];
        [window makeKeyAndOrderFront:nil];
        int result = render(layer);
        if (result) return result;
        [window display];
        if (!window.visible) return 37;
        puts("MXE CAMetalLayer ready 480x300");
        fflush(stdout);
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:8.0];
        while (window.visible && [end timeIntervalSinceNow] > 0) {
            NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny untilDate:end
                                                inMode:NSDefaultRunLoopMode dequeue:YES];
            if (!event) break;
            [app sendEvent:event];
        }
        if (window.visible) [window close];
        if (window.visible) return 38;
        puts("MXE CAMetalLayer closed");
    }
    return 0;
}
