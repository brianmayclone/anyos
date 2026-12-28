// SPDX-License-Identifier: MIT
// A Mach-O application that presents an MSL render pass through CAMetalLayer.
#import <AppKit/AppKit.h>
#include <IOSurface/IOSurface.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger x, y, width, height; } Scissor;
@protocol Metal
- (id)newLibraryWithSource:(NSString *)source options:(id)options error:(NSError **)error;
- (id)newFunctionWithName:(NSString *)name;
- (id)newRenderPipelineStateWithDescriptor:(id)desc error:(NSError **)error;
- (id)newTextureWithDescriptor:(id)desc;
- (id)blitCommandEncoder;
- (void)copyFromTexture:(id)source toTexture:(id)dest;
- (void)setScissorRect:(Scissor)rect;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)renderCommandEncoderWithDescriptor:(id)desc;
- (void)setFragmentBytes:(const void *)p length:(NSUInteger)size atIndex:(NSUInteger)index;
- (void)setRenderPipelineState:(id)pipeline;
- (void)drawPrimitives:(NSUInteger)type vertexStart:(NSUInteger)first vertexCount:(NSUInteger)n;
- (void)endEncoding;
- (void)presentDrawable:(id)drawable;
- (void)present;
- (void)commit;
- (void)waitUntilCompleted;
- (NSError *)error;
- (id)texture;
@end

@interface CAMetalLayer : CALayer
@property (strong) id device;
@property NSUInteger pixelFormat;
@property CGSize drawableSize;
@property BOOL framebufferOnly;
- (id)nextDrawable;
@end
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)format width:(NSUInteger)w
                                 height:(NSUInteger)h mipmapped:(BOOL)mipmapped;
@property NSUInteger usage;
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
fragment float4 orbit(Vertex v [[stage_in]], constant float &shift [[buffer(0)]]) {
    float2 p = v.pixel - float2(240,150);
    float h = p.y + .22f*p.x;
    float ring = p.x*p.x + 16*h*h;
    float3 c = float3(12, 19, 47) + float3(22, 16, 29) * (v.pixel.y/300);
    uint x = uint(v.pixel.x), y = uint(v.pixel.y);
    uint star = (x*1021u + y*7109u) ^ (x*y*17u);
    if ((star & 1023u) == 1u) c = float3(174,209,255);
    float2 moon = v.pixel - float2(76+shift,56);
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

@interface Orbit : NSObject {
    NSWindow *_window;
    NSView *_view;
    CAMetalLayer *_layer;
    id<Metal> _queue;
    id _pipeline, _background;
    NSUInteger _frame;
    CFTimeInterval _start;
    BOOL _drawing;
    double _draw, _readback, _display;
}
@property BOOL profile, cached;
@property (readonly) BOOL done;
@property (readonly) int error;
@end

enum { Frames = 48 };

@implementation Orbit
- (BOOL)encode:(id<Metal>)buffer texture:(id)texture offset:(float)offset clipped:(BOOL)clipped {
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    MTLRenderPassAttachmentDescriptor *target = pass.colorAttachments[0];
    target.texture = texture;
    target.loadAction = clipped ? 1 : 0;
    target.storeAction = Store;
    id<Metal> encoder = [buffer renderCommandEncoderWithDescriptor:pass];
    if (!encoder) return NO;
    [encoder setRenderPipelineState:_pipeline];
    if (clipped) {
        // Only the moving moon changes the background. Include a pixel
        // of margin on each side after scaling to the smaller drawable.
        CGSize size = _layer.drawableSize;
        unsigned x = (56 + offset)*size.width/Width, y = 36*size.height/Height;
        [encoder setScissorRect:(Scissor){x - 1, y - 1, 42, 42}];
    }
    [encoder setFragmentBytes:&offset length:sizeof offset atIndex:0];
    [encoder drawPrimitives:TriangleStrip vertexStart:0 vertexCount:4];
    [encoder endEncoding];
    return YES;
}

- (int)draw:(unsigned)shift {
    double start = CACurrentMediaTime();
    id<Metal> drawable = [_layer nextDrawable];
    if (!drawable) return 31;
    id<Metal> buffer = [_queue commandBuffer];
    if (_cached) {
        if (!_background) {
            CGSize size = _layer.drawableSize;
            MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:_layer.pixelFormat
                width:size.width height:size.height mipmapped:NO];
            desc.usage = 4;
            _background = [(id<Metal>)_layer.device newTextureWithDescriptor:desc];
            if (!_background || ![self encode:buffer texture:_background offset:-500 clipped:NO]) return 42;
        }
        id<Metal> blit = [buffer blitCommandEncoder];
        if (!blit) return 43;
        [blit copyFromTexture:_background toTexture:[drawable texture]];
        [blit endEncoding];
    }
    if (![self encode:buffer texture:[drawable texture] offset:shift clipped:_cached]) return 33;
    if (!_profile) [buffer presentDrawable:drawable];
    [buffer commit];
    [buffer waitUntilCompleted];
    if ([buffer error]) return 34;
    double rendered = CACurrentMediaTime();
    // In profile mode split CAMetalLayer's texture-to-IOSurface transfer
    // and contents transaction from the render completion wait.
    if (_profile) [drawable present];
    double transferred = CACurrentMediaTime();
    [_window display];
    double displayed = CACurrentMediaTime();
    _draw += rendered - start;
    _readback += transferred - rendered;
    _display += displayed - transferred;
    return 0;
}

// Check the already presented IOSurface outside the timed frame sequence.
- (int)validate:(unsigned)shift {
    IOSurfaceRef surface = (__bridge IOSurfaceRef)_layer.contents;
    CGSize size = _layer.drawableSize;
    if (!surface || IOSurfaceGetWidth(surface) != size.width || IOSurfaceGetHeight(surface) != size.height) return 35;
    const uint8_t *base = IOSurfaceGetBaseAddress(surface);
    size_t row = IOSurfaceGetBytesPerRow(surface);
    const unsigned samples[][3] = {{76+shift,56,0xecf5ff}, {240,150,0xff9b53},
                                   {240,190,0x33dccc}, {240,210,0xf15955}};
    for (unsigned i = 0; i < sizeof samples / sizeof samples[0]; i++) {
        const unsigned *s = samples[i];
        unsigned x = s[0]*size.width/Width, y = s[1]*size.height/Height;
        uint32_t rgb = ((const uint32_t *)(base + row*y))[x] & 0xffffff;
        if (rgb != s[2]) {
            fprintf(stderr, "Metal pixel %u,%u is %06x, expected %06x\n", x, y, rgb, s[2]);
            return 36;
        }
    }
    if (_cached) {
        // Re-render this position without the cache after timing. Compare
        // every visible byte, excluding IOSurface row padding.
        NSData *saved = [NSData dataWithBytes:base length:row*(size_t)size.height];
        _cached = NO;
        int result = [self draw:shift];
        _cached = YES;
        if (result) return result;
        IOSurfaceRef other = (__bridge IOSurfaceRef)_layer.contents;
        if (!other || IOSurfaceGetWidth(other) != size.width || IOSurfaceGetHeight(other) != size.height) return 44;
        const uint8_t *reference = IOSurfaceGetBaseAddress(other);
        for (size_t y = 0; y < (size_t)size.height; ++y) {
            if (memcmp((const uint8_t *)saved.bytes + y*row,
                       reference + y*IOSurfaceGetBytesPerRow(other), (size_t)size.width*4)) return 45;
        }
        printf("MXE orbit reference %ux%u matched\n", (unsigned)size.width, (unsigned)size.height);
    }
    return 0;
}

- (int)prepare:(NSWindow *)window view:(NSView *)view {
    _window = window;
    _view = view;
    _layer = (CAMetalLayer *)view.layer;
    id<Metal> device = _layer.device;
    if (!device) return 31;
    NSError *error = nil;
    id<Metal> library = [device newLibraryWithSource:shader options:nil error:&error];
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [library newFunctionWithName:@"corner"];
    desc.fragmentFunction = [library newFunctionWithName:@"orbit"];
    MTLRenderPipelineColorAttachmentDescriptor *format = desc.colorAttachments[0];
    format.pixelFormat = _layer.pixelFormat;
    _pipeline = library ? [device newRenderPipelineStateWithDescriptor:desc error:&error] : nil;
    if (!_pipeline) {
        fprintf(stderr, "Metal shader error %s\n", error.localizedDescription.UTF8String);
        return 32;
    }
    _queue = [device newCommandQueue];
    int result = [self draw:0];  // Warm up the shader compiler before timing.
    return result ? result : [self validate:0];
}

- (void)tick:(CADisplayLink *)link {
    if (_drawing || _done || _error) return;
    _drawing = YES;
    @autoreleasepool {
        unsigned n = _frame % Frames;
        if (_frame == Frames) {
            NSSize smaller = NSMakeSize(384, 240);
            [_window setContentSize:smaller];
            [_view setFrameSize:smaller];
            _layer.drawableSize = smaller;
            _background = nil;
        }
        // Keep the command queue and pipeline alive across the resize.
        unsigned shift = 2 * (_frame < Frames ? n : Frames - 1 - n);
        _error = [self draw:shift];
        if (n == 0) {
            _start = CACurrentMediaTime();  // Time the 47 completed frame intervals.
            _draw = _readback = _display = 0;
        }
        _frame++;
        if (_error || _frame == 2*Frames) {
            _done = YES;
            [link invalidate];
        }
        if (!_error && (n == 1 || n == Frames - 1)) {
            NSSize size = _window.contentView.bounds.size;
            if (size.width != _layer.drawableSize.width || size.height != _layer.drawableSize.height) _error = 39;
            if (n == 1) {
                printf("MXE orbit drawing %ux%u\n", (unsigned)size.width, (unsigned)size.height);
            } else {
                double elapsed = CACurrentMediaTime() - _start;
                if (elapsed <= 0) _error = 40;
                if (_profile) {
                    printf("MXE stages %ux%u draw_us=%u readback_us=%u display_us=%u\n",
                           (unsigned)size.width, (unsigned)size.height, (unsigned)(_draw*1000000),
                           (unsigned)(_readback*1000000), (unsigned)(_display*1000000));
                }
                if (!_error) _error = [self validate:shift];
                printf("MXE orbit %ux%u frames=%u elapsed_us=%u\n", (unsigned)size.width,
                       (unsigned)size.height, Frames, (unsigned)(elapsed*1000000));
            }
            fflush(stdout);
        }
    }
    _drawing = NO;
}
@end

int main(int argc, char **argv) {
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
        Orbit *orbit = [Orbit new];
        orbit.cached = argc == 2 && !strcmp(argv[1], "cached");
        orbit.profile = orbit.cached || (argc == 2 && !strcmp(argv[1], "profile"));
        if (orbit.profile) layer.framebufferOnly = NO;
        int result = [orbit prepare:window view:view];
        if (result) return result;
        if (!window.visible) return 37;
        puts("MXE CAMetalLayer ready 480x300");
        fflush(stdout);
        BOOL animate = orbit.profile || (argc == 2 && !strcmp(argv[1], "animate"));
        CADisplayLink *link = nil;
        if (animate) {
            link = [CADisplayLink displayLinkWithTarget:orbit selector:@selector(tick:)];
            [link addToRunLoop:[NSRunLoop currentRunLoop] forMode:NSDefaultRunLoopMode];
        }
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:animate ? 120.0 : 8.0];
        while (window.visible && !orbit.done && !orbit.error && [end timeIntervalSinceNow] > 0) {
            NSDate *until = animate ? [NSDate dateWithTimeIntervalSinceNow:.02] : end;
            NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny untilDate:until
                                                inMode:NSDefaultRunLoopMode dequeue:YES];
            if (event) [app sendEvent:event];
        }
        [link invalidate];
        if (orbit.error) return orbit.error;
        if (animate && !orbit.done) return 41;
        if (window.visible) [window close];
        if (window.visible) return 38;
        puts("MXE CAMetalLayer closed");
    }
    return 0;
}
