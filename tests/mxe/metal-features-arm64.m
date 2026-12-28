// SPDX-License-Identifier: MIT
// Check compute ICBs independently of ordinary indirect dispatch,
// and compare descriptor and shader layouts with a hand-written table.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } GroupSize;
typedef struct { NSUInteger x,y,z; GroupSize size; } Box;
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
@property NSUInteger usage;
@end
@interface MTLRenderPassDescriptor : NSObject
+ (id)renderPassDescriptor;
@property (readonly) NSArray *colorAttachments;
@end
@protocol Metal <NSObject>
- (void)setVertexFunction:(id)f;
- (void)setFragmentFunction:(id)f;
- (NSArray *)colorAttachments;
- (void)setPixelFormat:(NSUInteger)f;
- (void)setTexture:(id)t;
- (void)setLoadAction:(NSUInteger)v;
- (void)setStoreAction:(NSUInteger)v;
- (id)newTextureWithDescriptor:(id)d;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l;
- (id)newRenderPipelineStateWithDescriptor:(id)d error:(NSError **)e;
- (id)renderCommandEncoderWithDescriptor:(id)d;
- (void)setRenderPipelineState:(id)p;
- (void)setVertexBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setFragmentBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setMaxVertexBufferBindCount:(NSUInteger)n;
- (void)setMaxFragmentBufferBindCount:(NSUInteger)n;
- (id)indirectRenderCommandAtIndex:(NSUInteger)i;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n
         instanceCount:(NSUInteger)c baseInstance:(NSUInteger)b;
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t
                 indexBuffer:(id)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c
                  baseVertex:(NSInteger)v baseInstance:(NSUInteger)b;
- (NSUInteger)argumentBuffersSupport;
- (id)newArgumentEncoderWithArguments:(NSArray *)args;
- (id)newArgumentEncoderWithBufferIndex:(NSUInteger)index;
- (void)setIndex:(NSUInteger)index;
- (void)setDataType:(NSUInteger)type;
- (NSUInteger)encodedLength;
- (NSUInteger)alignment;
- (void)setArgumentBuffer:(id)b offset:(NSUInteger)o;
- (void)setArgumentBuffer:(id)b startOffset:(NSUInteger)o arrayElement:(NSUInteger)i;
- (void *)constantDataAtIndex:(NSUInteger)i;
- (BOOL)supportIndirectCommandBuffers;
- (void)setSupportIndirectCommandBuffers:(BOOL)v;
- (void)setComputeFunction:(id)f;
- (id)newComputePipelineStateWithDescriptor:(id)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e;
- (void)setCommandTypes:(NSUInteger)types;
- (void)setMaxKernelBufferBindCount:(NSUInteger)n;
- (void)setInheritBuffers:(BOOL)v;
- (void)setInheritPipelineState:(BOOL)v;
- (id)newIndirectCommandBufferWithDescriptor:(id)d maxCommandCount:(NSUInteger)n options:(NSUInteger)o;
- (NSUInteger)size;
- (id)indirectComputeCommandAtIndex:(NSUInteger)i;
- (void)resetWithRange:(NSRange)range;
- (void)setKernelBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)concurrentDispatchThreadgroups:(GroupSize)n threadsPerThreadgroup:(GroupSize)g;
- (void)concurrentDispatchThreads:(GroupSize)n threadsPerThreadgroup:(GroupSize)g;
- (void)executeCommandsInBuffer:(id)b withRange:(NSRange)range;
- (id)newLibraryWithSource:(NSString *)source options:(id)options error:(NSError **)error;
- (id)newFunctionWithName:(NSString *)name;
- (id)newComputePipelineStateWithFunction:(id)function error:(NSError **)error;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)computeCommandEncoder;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)options;
- (void *)contents;
- (uint64_t)gpuAddress;
- (void)setBuffer:(id)buffer offset:(NSUInteger)offset atIndex:(NSUInteger)index;
- (void)useResource:(id)buffer usage:(NSUInteger)usage;
- (void)setComputePipelineState:(id)pipeline;
- (void)dispatchThreadgroupsWithIndirectBuffer:(id)buffer indirectBufferOffset:(NSUInteger)offset
                        threadsPerThreadgroup:(GroupSize)threads;
- (void)endEncoding;
- (void)commit;
- (void)waitUntilCompleted;
- (NSUInteger)status;
@end

static NSString *const source = @R"(
#include <metal_stdlib>
using namespace metal;
vertex float4 column(uint i [[vertex_id]], constant uint &x [[buffer(0)]]) {
    return float4(float(x + (i & 1)) * 0.5f - 1.0f, i & 2 ? 1 : -1, 0, 1);
}
fragment float4 paint(constant uint &channel [[buffer(0)]]) {
    return float4(channel == 0 ? 1 : 0, channel == 1 ? 1 : 0, channel == 2 ? 1 : 0, 1);
}
struct Table {
    const device uint *values [[id(0)]];
    uint bias [[id(1)]];
};
kernel void lookup(constant Table &table [[buffer(0)]], device uint *result [[buffer(1)]],
                   uint i [[thread_position_in_grid]]) {
    result[i] = table.values[i] * 3 + table.bias;
}
)";

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "Metal feature probe failed at line %d: %s\n", __LINE__, #test); return 1; } } while (0)
static int checkRender(id<Metal> device, id<Metal> library, id<Metal> queue) {
    id<Metal> config = [NSClassFromString(@"MTLRenderPipelineDescriptor") new];
    [config setVertexFunction:[library newFunctionWithName:@"column"]];
    [config setFragmentFunction:[library newFunctionWithName:@"paint"]];
    [config setSupportIndirectCommandBuffers:YES];
    [[config colorAttachments][0] setPixelFormat:70];
    NSError *error = nil;
    id<Metal> pipeline = [device newRenderPipelineStateWithDescriptor:config error:&error];
    CHECK([pipeline supportIndirectCommandBuffers]);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:32 height:8 mipmapped:NO];
    d.usage = 5;
    id<Metal> texture = [device newTextureWithDescriptor:d];
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    id<Metal> attachment = pass.colorAttachments[0];
    [attachment setTexture:texture];
    [attachment setLoadAction:2];
    [attachment setStoreAction:1];

    // Slots 0 and 2 would paint over the clear strip if range/reset failed.
    id<Metal> desc = [NSClassFromString(@"MTLIndirectCommandBufferDescriptor") new];
    [desc setCommandTypes:1|2];
    [desc setMaxVertexBufferBindCount:1];
    [desc setMaxFragmentBufferBindCount:1];
    id<Metal> icb = [device newIndirectCommandBufferWithDescriptor:desc maxCommandCount:4 options:0];
    CHECK(icb && ![icb indirectComputeCommandAtIndex:0]);
    const uint32_t cols[] = {0, 1, 2, 3};
    const uint16_t order[] = {99, 99, 0, 1, 2, 2, 1, 3};
    id<Metal> data = [device newBufferWithLength:sizeof cols options:0];
    id<Metal> indices = [device newBufferWithLength:sizeof order options:0];
    memcpy([data contents], cols, sizeof cols);
    memcpy([indices contents], order, sizeof order);
    for (unsigned i = 0; i < 4; ++i) {
        id<Metal> c = [icb indirectRenderCommandAtIndex:i];
        [c setRenderPipelineState:pipeline];
        [c setVertexBuffer:data offset:i == 1 ? 0 : i == 3 ? 4 : 12 atIndex:0];
        [c setFragmentBuffer:data offset:i == 1 ? 4 : 0 atIndex:0];
        if (i == 3)
            [c drawIndexedPrimitives:3 indexCount:6 indexType:0 indexBuffer:indices indexBufferOffset:4
                       instanceCount:1 baseVertex:0 baseInstance:0];
        else [c drawPrimitives:4 vertexStart:0 vertexCount:4 instanceCount:1 baseInstance:0];
    }
    [icb resetWithRange:NSMakeRange(2,1)];
    [desc setInheritBuffers:YES];
    [desc setInheritPipelineState:YES];
    id<Metal> inherited = [device newIndirectCommandBufferWithDescriptor:desc maxCommandCount:1 options:0];
    [[inherited indirectRenderCommandAtIndex:0] drawPrimitives:4 vertexStart:0 vertexCount:4 instanceCount:1 baseInstance:0];
    id<Metal> buffer = [queue commandBuffer], enc = [buffer renderCommandEncoderWithDescriptor:pass];
    [enc setRenderPipelineState:pipeline];
    [enc setVertexBuffer:data offset:8 atIndex:0];
    [enc setFragmentBuffer:data offset:8 atIndex:0];
    [enc executeCommandsInBuffer:icb withRange:NSMakeRange(1,3)];
    [enc executeCommandsInBuffer:inherited withRange:NSMakeRange(0,1)];
    [enc endEncoding];
    [buffer commit];
    [buffer waitUntilCompleted];
    CHECK([buffer status] == 4);
    uint32_t pixels[8][32];
    [texture getBytes:pixels bytesPerRow:128 fromRegion:(Box){0,0,0,{32,8,1}} mipmapLevel:0];
    const uint32_t expected[] = {0x00ff00, 0x0000ff, 0xff0000, 0};
    for (unsigned y = 0; y < 8; ++y) for (unsigned x = 0; x < 32; ++x)
        CHECK((pixels[y][x] & 0xffffff) == expected[x/8]);
    puts("PASS render ICB direct+indexed, inherited draw and clear, 256 pixels");
    return 0;
}

int main(void) {
    @autoreleasepool {
        id<Metal> device = MTLCreateSystemDefaultDevice();
        CHECK(device);
        NSError *error = nil;
        id<Metal> library = [device newLibraryWithSource:source options:nil error:&error];
        id<Metal> function = [library newFunctionWithName:@"lookup"];
        id<Metal> pipeline = function ? [device newComputePipelineStateWithFunction:function error:&error] : nil;
        if (!pipeline) {
            fprintf(stderr, "Metal shader error %s\n", error.localizedDescription.UTF8String);
            return 2;
        }
        id<Metal> queue = [device newCommandQueue], buffer = [queue commandBuffer];
        id<Metal> encoder = [buffer computeCommandEncoder];
        CHECK(encoder);
        CHECK(![pipeline supportIndirectCommandBuffers]);
        id<Metal> config = [NSClassFromString(@"MTLComputePipelineDescriptor") new];
        [config setComputeFunction:function];
        [config setSupportIndirectCommandBuffers:YES];
        id<Metal> indirect = [device newComputePipelineStateWithDescriptor:config options:0 reflection:NULL error:&error];
        CHECK([indirect supportIndirectCommandBuffers]);
        printf("MTLIndirectCommandBuffer descriptor=%d create=%d execute=%d pipeline=%d\n",
               NSClassFromString(@"MTLIndirectCommandBufferDescriptor") != nil,
               [device respondsToSelector:NSSelectorFromString(@"newIndirectCommandBufferWithDescriptor:maxCommandCount:options:")],
               [encoder respondsToSelector:NSSelectorFromString(@"executeCommandsInBuffer:withRange:")],
               [indirect supportIndirectCommandBuffers]);
        printf("MTLArgumentEncoder support=%u descriptor=%d device=%d function=%d\n",
               (unsigned)[device argumentBuffersSupport], NSClassFromString(@"MTLArgumentDescriptor") != nil,
               [device respondsToSelector:NSSelectorFromString(@"newArgumentEncoderWithArguments:")],
               [function respondsToSelector:NSSelectorFromString(@"newArgumentEncoderWithBufferIndex:")]);
        fflush(stdout);

        // A nonzero indirect offset and guard words detect accidental direct
        // dispatch or a driver reading the wrong number of threadgroups.
        enum { Count = 64 };
        id<Metal> data = [device newBufferWithLength:(Count+1)*4 options:0];
        id<Metal> result = [device newBufferWithLength:(Count+1)*4 options:0];
        id<Metal> table = [device newBufferWithLength:32 options:0];
        id<Metal> sizes = [device newBufferWithLength:16 options:0];
        CHECK([data contents] && [result contents] && [table contents] && [sizes contents] && [data gpuAddress]);
        uint32_t *values = [data contents], *out = [result contents];
        for (unsigned i = 0; i <= Count; ++i) values[i] = 100 + i;
        memset(out, 0xff, (Count+1)*4);
        const uint32_t groups[] = {0, 4, 1, 1};
        memcpy([sizes contents], groups, sizeof groups);
        const uint64_t address = [data gpuAddress];
        const uint32_t bias = 27;
        memcpy([table contents], &address, sizeof address);
        memcpy((char *)[table contents] + 8, &bias, sizeof bias);
        [encoder setComputePipelineState:pipeline];
        [encoder useResource:data usage:1];
        [encoder setBuffer:table offset:0 atIndex:0];
        [encoder setBuffer:result offset:0 atIndex:1];
        [encoder dispatchThreadgroupsWithIndirectBuffer:sizes indirectBufferOffset:4
                                 threadsPerThreadgroup:(GroupSize){16,1,1}];
        [encoder endEncoding];
        [buffer commit];
        [buffer waitUntilCompleted];
        CHECK([buffer status] == 4 && out[Count] == UINT32_MAX);
        for (unsigned i = 0; i < Count; ++i) CHECK(out[i] == 3*values[i] + bias);
        id<Metal> ptr = [NSClassFromString(@"MTLArgumentDescriptor") new];
        id<Metal> number = [NSClassFromString(@"MTLArgumentDescriptor") new];
        [ptr setDataType:60];
        [number setDataType:33];
        [number setIndex:1];
        CHECK((![device newArgumentEncoderWithArguments:@[ptr,ptr]]));
        id<Metal> manual = [device newArgumentEncoderWithArguments:@[number,ptr]];
        id<Metal> reflected = [function newArgumentEncoderWithBufferIndex:0];
        CHECK(manual && reflected && ![function newArgumentEncoderWithBufferIndex:1]);
        for (id<Metal> args in @[manual, reflected]) {
            CHECK([args encodedLength] == 16 && [args alignment] == 8);
            [args setArgumentBuffer:table offset:24];
            CHECK(![args constantDataAtIndex:1]);
            [args setArgumentBuffer:table startOffset:0 arrayElement:1];
            CHECK(![args constantDataAtIndex:0] && ![args constantDataAtIndex:2]);
            [args setBuffer:data offset:4 atIndex:0];
            uint32_t *field = [args constantDataAtIndex:1];
            CHECK(field == (uint32_t *)[table contents] + 6);
            const uint32_t delta = args == manual ? 123 : 456;
            *field = delta;
            memset(out, 0xff, (Count+1)*4);
            buffer = [queue commandBuffer];
            encoder = [buffer computeCommandEncoder];
            [encoder setComputePipelineState:pipeline];
            [encoder useResource:data usage:1];
            [encoder setBuffer:table offset:16 atIndex:0];
            [encoder setBuffer:result offset:0 atIndex:1];
            [encoder dispatchThreadgroupsWithIndirectBuffer:sizes indirectBufferOffset:4
                                     threadsPerThreadgroup:(GroupSize){16,1,1}];
            [encoder endEncoding];
            [buffer commit];
            [buffer waitUntilCompleted];
            CHECK([buffer status] == 4 && out[Count] == UINT32_MAX);
            for (unsigned i = 0; i < Count; ++i) CHECK(out[i] == 3*values[i+1] + delta);
            CHECK(!memcmp([table contents], &address, sizeof address));
        }
        puts("PASS argument encoders descriptor+MSL, offsets and guards");
        // Two independent slots, one reset command, one out-of-range slot,
        // and a second ICB inheriting the caller's original bindings.
        id<Metal> desc = [NSClassFromString(@"MTLIndirectCommandBufferDescriptor") new];
        [desc setCommandTypes:1|32];
        CHECK(![device newIndirectCommandBufferWithDescriptor:desc maxCommandCount:4 options:0]);
        [desc setCommandTypes:32|64];
        [desc setMaxKernelBufferBindCount:2];
        id<Metal> icb = [device newIndirectCommandBufferWithDescriptor:desc maxCommandCount:4 options:0];
        CHECK([icb size] == 4 && ![icb indirectComputeCommandAtIndex:4]);
        [desc setInheritBuffers:YES];
        [desc setInheritPipelineState:YES];
        id<Metal> inherited = [device newIndirectCommandBufferWithDescriptor:desc maxCommandCount:1 options:0];
        GroupSize threads = {16,1,1}, groups1 = {1,1,1};
        [[inherited indirectComputeCommandAtIndex:0] concurrentDispatchThreads:threads threadsPerThreadgroup:threads];
        for (unsigned i = 0; i < 4; ++i) {
            id<Metal> c = [icb indirectComputeCommandAtIndex:i];
            [c setComputePipelineState:indirect];
            [c setKernelBuffer:table offset:i == 3 ? 16 : 0 atIndex:0];
            [c setKernelBuffer:result offset:64*(i == 1 ? 0 : i == 3 ? 1 : 3) atIndex:1];
            if (i == 1) [c concurrentDispatchThreads:threads threadsPerThreadgroup:threads];
            else [c concurrentDispatchThreadgroups:groups1 threadsPerThreadgroup:threads];
        }
        [icb resetWithRange:NSMakeRange(2,1)];
        memset(out, 0xff, (Count+1)*4);
        buffer = [queue commandBuffer];
        encoder = [buffer computeCommandEncoder];
        [encoder setComputePipelineState:indirect];
        [encoder useResource:data usage:1];
        [encoder setBuffer:table offset:0 atIndex:0];
        [encoder setBuffer:result offset:128 atIndex:1];
        [encoder executeCommandsInBuffer:icb withRange:NSMakeRange(1,3)];
        [encoder executeCommandsInBuffer:inherited withRange:NSMakeRange(0,1)];
        [encoder endEncoding];
        [buffer commit];
        [buffer waitUntilCompleted];
        CHECK([buffer status] == 4);
        for (unsigned i = 0; i < 16; ++i) {
            CHECK(out[i] == 3*values[i] + bias);
            CHECK(out[16+i] == 3*values[i+1] + 456);
            CHECK(out[32+i] == 3*values[i] + bias);
            CHECK(out[48+i] == UINT32_MAX);
        }
        CHECK(out[Count] == UINT32_MAX);
        puts("PASS compute ICB groups+threads, range, reset and inheritance");
        CHECK(!checkRender(device, library, queue));
        puts("PASS indirect dispatch and manual address table, 64 values plus guard");
    }
    return 0;
}
