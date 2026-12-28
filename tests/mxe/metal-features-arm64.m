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
typedef struct { NSUInteger size, align; } HeapSize;
@interface MTLHeapDescriptor : NSObject
@property NSUInteger type, size, storageMode, hazardTrackingMode;
@end
@protocol Metal <NSObject>
- (HeapSize)heapBufferSizeAndAlignWithLength:(NSUInteger)n options:(NSUInteger)o;
- (HeapSize)heapTextureSizeAndAlignWithDescriptor:(id)d;
- (id)newHeapWithDescriptor:(id)d;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)b;
- (id)newFence;
- (void)updateFence:(id)f;
- (void)waitForFence:(id)f;
- (void)useHeap:(id)h;
- (void)useHeaps:(const id __unsafe_unretained *)heaps count:(NSUInteger)n;
- (id)newSamplerStateWithDescriptor:(id)d;
- (void)setSupportArgumentBuffers:(BOOL)v;
- (void)setSAddressMode:(NSUInteger)v;
- (void)setTextures:(const id __unsafe_unretained *)t withRange:(NSRange)r;
- (void)setArrayLength:(NSUInteger)n;
- (void)setTexture:(id)t atIndex:(NSUInteger)i;
- (void)setSamplerState:(id)s atIndex:(NSUInteger)i;
- (void)replaceRegion:(Box)r mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)n;
- (void)dispatchThreads:(GroupSize)n threadsPerThreadgroup:(GroupSize)g;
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
- (void)setFragmentBufferOffset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setFragmentBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setMaxVertexBufferBindCount:(NSUInteger)n;
- (void)setMaxFragmentBufferBindCount:(NSUInteger)n;
- (void)drawPrimitives:(NSUInteger)p indirectBuffer:(id)b indirectBufferOffset:(NSUInteger)o;
- (void)drawIndexedPrimitives:(NSUInteger)p indexType:(NSUInteger)t indexBuffer:(id)i
           indexBufferOffset:(NSUInteger)o indirectBuffer:(id)b indirectBufferOffset:(NSUInteger)q;
- (id)indirectRenderCommandAtIndex:(NSUInteger)i;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n
         instanceCount:(NSUInteger)c baseInstance:(NSUInteger)b;
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t
                 indexBuffer:(id)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c
                  baseVertex:(NSInteger)v baseInstance:(NSUInteger)b;
- (NSUInteger)argumentBuffersSupport;
- (id)newArgumentEncoderWithArguments:(NSArray *)args;
- (id)newArgumentEncoderForBufferAtIndex:(NSUInteger)index;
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
- (id)newSharedEvent;
- (void)encodeSignalEvent:(id)e value:(uint64_t)value;
- (void)encodeWaitForEvent:(id)e value:(uint64_t)value;
- (void)setSignaledValue:(uint64_t)value;
- (BOOL)waitUntilSignaledValue:(uint64_t)value timeoutMS:(uint64_t)timeout;
- (id)commandBuffer;
- (id)computeCommandEncoder;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)options;
- (void *)contents;
- (uint64_t)gpuAddress;
- (void)setThreadgroupMemoryLength:(NSUInteger)n atIndex:(NSUInteger)i;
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
// An earlier GPU dispatch fills all records in this command buffer. The
// indirect commands must see the GPU writes, not the initial zero bytes.
kernel void buildCommands(device uint *a [[buffer(0)]]) {
    a[4] = 3; a[5] = 2; a[6] = 2;
    a[8] = 4; a[9] = 2; a[10] = 5; a[11] = 1;
    a[16] = 6; a[17] = 1; a[18] = 2; a[19] = uint(-2); a[20] = 3;
    a[24] = 4; a[25] = 0; a[26] = 5; a[27] = 4;
    a[28] = 1; a[29] = 0; a[30] = 1;
}
kernel void inspectGrid(device uint *out [[buffer(0)]], uint3 p [[thread_position_in_grid]],
                        uint3 size [[threads_per_grid]], uint3 groups [[threadgroups_per_grid]]) {
    uint i = (p.z * 4 + p.y) * 6 + p.x;
    out[6*i] = size.x; out[6*i+1] = size.y; out[6*i+2] = size.z;
    out[6*i+3] = groups.x; out[6*i+4] = groups.y; out[6*i+5] = groups.z;
}
vertex float4 indirectColumn(uint i [[vertex_id]], uint instance [[instance_id]]) {
    uint corner = i - 5;
    return float4(float(instance - 1 + (corner & 1)) * 0.5f - 1.0f,
                  corner & 2 ? 1 : -1, 0, 1);
}
vertex float4 column(uint i [[vertex_id]], constant uint &x [[buffer(0)]]) {
    return float4(float(x + (i & 1)) * 0.5f - 1.0f, i & 2 ? 1 : -1, 0, 1);
}
fragment float4 paint(constant uint &channel [[buffer(0)]]) {
    return float4(channel == 0 ? 1 : 0, channel == 1 ? 1 : 0, channel == 2 ? 1 : 0, 1);
}
struct Chain {
    constant uint *input [[id(0)]];
    device uint *output [[id(1)]];
    uint round [[id(2)]];
};
kernel void advance(constant Chain &c [[buffer(0)]], uint i [[thread_position_in_grid]]) {
    uint index = (i * 17u + c.round * 7u) & 127u;
    c.output[i] = (c.input[index] ^ (i + c.round * 101u)) * 13u + c.round;
}
kernel void histogram(device uint *out [[buffer(0)]], device atomic_uint *totals [[buffer(1)]],
                      threadgroup uint *tile [[threadgroup(0)]],
                      threadgroup atomic_uint *bins [[threadgroup(1)]],
                      uint i [[thread_position_in_grid]], uint lane [[thread_index_in_threadgroup]]) {
    uint group = i / 32;
    tile[lane] = (i * 13 + group * 7) % 17;
    if (lane < 4) atomic_store_explicit(bins + lane, 0u, memory_order_relaxed);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    uint value = tile[31-lane];
    uint bucket = value % 4;
    uint ticket = atomic_fetch_add_explicit(bins + bucket, 1u, memory_order_relaxed);
    out[i] = (value << 16) | ticket;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (lane < 4) {
        uint count = atomic_load_explicit(bins + lane, memory_order_relaxed);
        out[256 + group*4 + lane] = count;
        atomic_fetch_add_explicit(totals + lane, count, memory_order_relaxed);
    }
}
struct Palette {
    array<texture2d<float>, 3> inks [[id(4)]];
    sampler mode [[id(9)]];
    uint shift [[id(12)]];
};
kernel void palette(constant Palette &p [[buffer(0)]], device float4 *out [[buffer(1)]],
                    uint i [[thread_position_in_grid]]) {
    out[i] = p.inks[(i + p.shift) % 3].sample(p.mode, float2(.5f), level(0));
}
struct Colors {
    uint shift [[id(1)]];
    array<texture2d<float>, 3> inks [[id(8)]];
};
struct Brush {
    sampler mode [[id(0)]];
    constant Colors *colors [[id(4)]];
    uint count [[id(2)]];
};
struct NestedPalette { constant Brush *brush [[id(150)]]; };
kernel void nestedPalette(constant NestedPalette &p [[buffer(0)]], device float4 *out [[buffer(1)]],
                          uint i [[thread_position_in_grid]]) {
    constant Colors &colors = *p.brush->colors;
    uint index = (i + colors.shift) % p.brush->count;
    out[i] = colors.inks[index].sample(p.brush->mode, float2(.5f), level(0));
}
struct Images {
    texture2d<float> image [[id(3)]];
    sampler mode [[id(9)]];
};
fragment float4 paintTable(constant Images &t [[buffer(2)]]) {
    return t.image.sample(t.mode, float2(1.25f, 0.5f));
}
kernel void sampleTable(constant Images &t [[buffer(2)]], device float4 *result [[buffer(0)]]) {
    result[0] = t.image.sample(t.mode, float2(1.25f, 0.5f), level(0));
}
struct Table {
    const device uint *values [[id(0)]];
    uint bias [[id(1)]];
};
struct Branch {
    constant Table *leaf [[id(4)]];
    uint scale [[id(0)]];
};
struct Root {
    constant Branch *branch [[id(6)]];
    uint addition [[id(4)]];
};
kernel void threeLevels(constant Root &root [[buffer(3)]], device uint *out [[buffer(0)]],
                        uint i [[thread_position_in_grid]]) {
    constant Table &leaf = *root.branch->leaf;
    out[i] = root.addition + root.branch->scale * (leaf.values[i] + leaf.bias);
}
struct Composite {
    uint scale [[id(8)]];
    texture2d<float> image [[id(3)]];
    constant Table *child [[id(7)]];
    sampler mode [[id(2)]];
};
kernel void combine(constant Composite &t [[buffer(2)]], device uint *out [[buffer(0)]]) {
    uint red = uint(t.image.sample(t.mode, float2(1.25f, 0.5f), level(0)).r * 255.0f);
    out[0] = red + t.scale * t.child->values[0] + t.child->bias;
}
kernel void lookup(constant Table &table [[buffer(0)]], device uint *result [[buffer(1)]],
                   uint i [[thread_position_in_grid]]) {
    result[i] = table.values[i] * 3 + table.bias;
}
)";

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "Metal feature probe failed at line %d: %s\n", __LINE__, #test); return 1; } } while (0)
static int checkGenerated(id<Metal> device, id<Metal> library, id<Metal> queue) {
    NSError *error = nil;
    id<Metal> build = [device newComputePipelineStateWithFunction:[library newFunctionWithName:@"buildCommands"] error:&error];
    id<Metal> check = [device newComputePipelineStateWithFunction:[library newFunctionWithName:@"inspectGrid"] error:&error];
    id<Metal> config = [NSClassFromString(@"MTLRenderPipelineDescriptor") new];
    [config setVertexFunction:[library newFunctionWithName:@"indirectColumn"]];
    [config setFragmentFunction:[library newFunctionWithName:@"paint"]];
    [[config colorAttachments][0] setPixelFormat:70];
    id<Metal> render = [device newRenderPipelineStateWithDescriptor:config error:&error];
    CHECK(build && check && render);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:32 height:8 mipmapped:NO];
    d.usage = 5;
    id<Metal> texture = [device newTextureWithDescriptor:d];
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    id<Metal> attachment = pass.colorAttachments[0];
    [attachment setTexture:texture];
    [attachment setLoadAction:2];
    [attachment setStoreAction:1];

    // Four padding indices test both the byte offset and firstIndex.
    // A base vertex of -2 maps indices 7..10 to the same corners as 5..8.
    const uint16_t order[] = {7,7,7,7,7,8,9,9,8,10};
    const uint32_t colors[] = {0,1,2};
    id<Metal> indices = [device newBufferWithLength:sizeof order options:0];
    id<Metal> channels = [device newBufferWithLength:sizeof colors options:0];
    id<Metal> records = [device newBufferWithLength:128 options:0];
    // Three 256-byte-aligned regions, each with room for 48 six-word
    // measurements and 32 guard words.
    enum { Stride = 320, Bytes = 3*Stride*4 };
    id<Metal> output = [device newBufferWithLength:Bytes options:0];
    CHECK(texture && [indices contents] && [channels contents] && [records contents] && [output contents]);
    memcpy([indices contents], order, sizeof order);
    memcpy([channels contents], colors, sizeof colors);
    memset([records contents], 0, 128);
    memset([output contents], 0xff, Bytes);
    id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:build];
    [enc setBuffer:records offset:0 atIndex:0];
    [enc dispatchThreads:(GroupSize){1,1,1} threadsPerThreadgroup:(GroupSize){1,1,1}];
    [enc endEncoding];

    enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:check];
    [enc setBuffer:output offset:0 atIndex:0];
    [enc dispatchThreadgroupsWithIndirectBuffer:records indirectBufferOffset:16
                        threadsPerThreadgroup:(GroupSize){2,2,1}];
    [enc setBuffer:output offset:Stride*4 atIndex:0];
    [enc dispatchThreads:(GroupSize){5,3,1} threadsPerThreadgroup:(GroupSize){2,2,1}];
    [enc setBuffer:output offset:Stride*8 atIndex:0];
    [enc dispatchThreadgroupsWithIndirectBuffer:records indirectBufferOffset:112
                        threadsPerThreadgroup:(GroupSize){2,2,1}];
    [enc endEncoding];

    enc = [commands renderCommandEncoderWithDescriptor:pass];
    [enc setRenderPipelineState:render];
    [enc setFragmentBuffer:channels offset:0 atIndex:0];
    [enc drawPrimitives:4 indirectBuffer:records indirectBufferOffset:32];
    [enc setFragmentBuffer:channels offset:4 atIndex:0];
    [enc drawIndexedPrimitives:3 indexType:0 indexBuffer:indices indexBufferOffset:4
                indirectBuffer:records indirectBufferOffset:64];
    [enc setFragmentBuffer:channels offset:8 atIndex:0];
    [enc drawPrimitives:4 indirectBuffer:records indirectBufferOffset:96];
    [enc endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    CHECK([commands status] == 4);
    uint32_t pixels[8][32];
    [texture getBytes:pixels bytesPerRow:128 fromRegion:(Box){0,0,0,{32,8,1}} mipmapLevel:0];
    const uint32_t expected[] = {0x0000ff, 0x0000ff, 0x00ff00, 0};
    for (unsigned y = 0; y < 8; ++y) for (unsigned x = 0; x < 32; ++x)
        CHECK((pixels[y][x] & 0xffffff) == expected[x/8]);
    puts("PASS GPU-generated indirect draws, indexed, instanced and zero instances, 256 pixels");
    const uint32_t full[] = {6,4,2,3,2,2}, partial[] = {5,3,1,3,2,1};
    uint32_t *values = [output contents];
    for (unsigned i = 0; i < Stride; ++i) {
        unsigned lane = i/6;
        BOOL active = lane < 18 && lane%6 < 5;
        CHECK(values[i] == (lane < 48 ? full[i%6] : UINT32_MAX));
        CHECK(values[Stride+i] == (active ? partial[i%6] : UINT32_MAX));
        CHECK(values[2*Stride+i] == UINT32_MAX);
    }
    puts("PASS GPU-generated indirect dispatch, 3x2x2 groups, 6x4x2 threads, partial and zero grids");
    return 0;
}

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

static int checkNested(id<Metal> device, id<Metal> library, id<Metal> queue) {
    id<Metal> function = [library newFunctionWithName:@"threeLevels"];
    NSError *error = nil;
    id<Metal> state = [device newComputePipelineStateWithFunction:function error:&error];
    CHECK(state);
    id<Metal> root = [function newArgumentEncoderWithBufferIndex:3];
    id<Metal> branch = [root newArgumentEncoderForBufferAtIndex:6];
    id<Metal> leaf = [branch newArgumentEncoderForBufferAtIndex:4];
    CHECK([root encodedLength] == 16 && [branch encodedLength] == 16 && [leaf encodedLength] == 16);
    CHECK(![root newArgumentEncoderForBufferAtIndex:4] && ![leaf newArgumentEncoderForBufferAtIndex:0]);
    id<Metal> tables = [device newBufferWithLength:256 options:0];
    id<Metal> values = [device newBufferWithLength:68 options:0];
    id<Metal> results = [device newBufferWithLength:68 options:0];
    CHECK([tables contents] && [values contents] && [results contents]);
    [root setArgumentBuffer:tables offset:64];
    [branch setArgumentBuffer:tables offset:128];
    [leaf setArgumentBuffer:tables offset:192];
    [root setBuffer:tables offset:128 atIndex:6];
    [branch setBuffer:tables offset:192 atIndex:4];
    [leaf setBuffer:values offset:4 atIndex:0];
    uint32_t *addition = [root constantDataAtIndex:4], *scale = [branch constantDataAtIndex:0];
    uint32_t *bias = [leaf constantDataAtIndex:1];
    CHECK(addition && scale && bias);
    *addition = 5; *scale = 7; *bias = 11;
    uint32_t *data = [values contents], *out = [results contents];
    for (unsigned i = 0; i <= 16; ++i) { data[i] = 100+i; out[i] = UINT32_MAX; }
    id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:state];
    [enc setBuffer:tables offset:64 atIndex:3];
    [enc setBuffer:results offset:0 atIndex:0];
    [enc useResource:values usage:1];
    [enc dispatchThreads:(GroupSize){16,1,1} threadsPerThreadgroup:(GroupSize){8,1,1}];
    [enc endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    CHECK([commands status] == 4 && out[16] == UINT32_MAX);
    for (unsigned i = 0; i < 16; ++i) CHECK(out[i] == 5 + 7*(data[i+1]+11));
    puts("PASS three-level arguments, offset chain and 16 results plus guard");
    return 0;
}

static int checkChain(id<Metal> device, id<Metal> library, id<Metal> queue) {
    enum { N = 128, Steps = 4, Untracked = 1 << 8, Bytes = (N+4)*4 };
    id<Metal> fn = [library newFunctionWithName:@"advance"];
    NSError *error = nil;
    id<Metal> state = [device newComputePipelineStateWithFunction:fn error:&error];
    id<Metal> args = [fn newArgumentEncoderWithBufferIndex:0];
    CHECK(state && [args encodedLength] <= 64 && [args encodedLength] >= 20);
    HeapSize layout = [device heapBufferSizeAndAlignWithLength:Bytes options:Untracked];
    CHECK(layout.size >= Bytes);
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.storageMode = 0;
    desc.hazardTrackingMode = 1;
    desc.type = 1;
    desc.size = layout.size*(Steps+1);
    id<Metal> heap = [device newHeapWithDescriptor:desc];
    id<Metal> data[Steps+1], table = [device newBufferWithLength:Steps*64 options:0];
    id<Metal> fences[] = {[device newFence], [device newFence]};
    CHECK(heap && [table contents] && fences[0] && fences[1]);
    uint32_t reference[Steps+1][N];
    for (unsigned j = 0; j <= Steps; ++j) {
        data[j] = [heap newBufferWithLength:Bytes options:Untracked offset:j*layout.size];
        CHECK([data[j] contents]);
        memset([data[j] contents], 0x5a, Bytes);
        for (unsigned i = 0; i < N; ++i) {
            unsigned from = (17*i + 7*j) % N;
            reference[j][i] = j ? (reference[j-1][from] ^ (i + 101*j))*13u + j : 0x81234567u + 31*i;
        }
    }
    memcpy((uint32_t *)[data[0] contents]+2, reference[0], N*4);
    id<Metal> commands = [queue commandBuffer];
    for (unsigned j = 0; j < Steps; ++j) {
        [args setArgumentBuffer:table offset:j*64];
        [args setBuffer:data[j] offset:8 atIndex:0];
        [args setBuffer:data[j+1] offset:8 atIndex:1];
        uint32_t *round = [args constantDataAtIndex:2];
        CHECK(round);
        *round = j+1;
        id<Metal> enc = [commands computeCommandEncoder];
        if (j) [enc waitForFence:fences[(j-1)%2]];
        [enc setComputePipelineState:state];
        [enc useHeap:heap];
        [enc useResource:data[j+1] usage:2];
        [enc setBuffer:table offset:j*64 atIndex:0];
        [enc dispatchThreads:(GroupSize){N,1,1} threadsPerThreadgroup:(GroupSize){32,1,1}];
        if (j+1 < Steps) [enc updateFence:fences[j%2]];
        [enc endEncoding];
    }
    [commands commit];
    [commands waitUntilCompleted];
    CHECK([commands status] == 4);
    for (unsigned j = 0; j <= Steps; ++j) {
        const uint32_t *p = [data[j] contents];
        CHECK(!memcmp(p+2, reference[j], N*4));
        CHECK(p[0] == 0x5a5a5a5a && p[1] == 0x5a5a5a5a &&
              p[N+2] == 0x5a5a5a5a && p[N+3] == 0x5a5a5a5a);
    }
    puts("PASS fenced compute chain, 4 encoders, 2 fences, 512 results and 20 guards");
    return 0;
}

static int checkHistogram(id<Metal> device, id<Metal> library, id<Metal> queue) {
    id<Metal> f = [library newFunctionWithName:@"histogram"];
    NSError *error = nil;
    id<Metal> pipeline = [device newComputePipelineStateWithFunction:f error:&error];
    if (!pipeline) fprintf(stderr, "histogram error %s\n", error.localizedDescription.UTF8String);
    CHECK(pipeline);
    enum { Groups = 8, Lanes = 32, Bins = 4, Total = Groups * Lanes, End = Total + Groups * Bins };
    id<Metal> result = [device newBufferWithLength:4*(End+1) options:0];
    id<Metal> counts = [device newBufferWithLength:4*(Bins+1) options:0];
    uint32_t *out = [result contents], *global = [counts contents];
    CHECK(out && global);
    memset(out, 0xff, 4*(End+1));
    for (unsigned i = 0; i <= Bins; ++i) global[i] = 100+i;
    id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:pipeline];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc setBuffer:counts offset:0 atIndex:1];
    [enc setThreadgroupMemoryLength:4*Lanes atIndex:0];
    [enc setThreadgroupMemoryLength:4*Bins atIndex:1];
    [enc dispatchThreads:(GroupSize){Total,1,1} threadsPerThreadgroup:(GroupSize){Lanes,1,1}];
    [enc endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    CHECK([commands status] == 4 && out[End] == UINT32_MAX && global[Bins] == 100+Bins);
    unsigned expected[Bins] = {};
    for (unsigned g = 0; g < Groups; ++g) {
        unsigned bins[Bins] = {}, tickets[Bins] = {};
        for (unsigned i = 0; i < Lanes; ++i) {
            unsigned mirrored = g*Lanes + Lanes-1-i;
            unsigned value = (mirrored*13 + g*7) % 17, bin = value % Bins;
            unsigned word = out[g*Lanes+i], ticket = word & 0xffff;
            CHECK((word >> 16) == value && ticket < Lanes);
            CHECK(!(tickets[bin] & (1u << ticket)));
            tickets[bin] |= 1u << ticket;
            ++bins[bin];
        }
        // The atomic order is unspecified. Check the set of old values,
        // never the identity of the lane that received a given ticket.
        for (unsigned i = 0; i < Bins; ++i) {
            CHECK(tickets[i] == (1ull << bins[i])-1);
            CHECK(out[Total+g*Bins+i] == bins[i]);
            expected[i] += bins[i];
        }
    }
    for (unsigned i = 0; i < Bins; ++i) CHECK(global[i] == expected[i]+100+i);
    puts("PASS threadgroup memory and atomics, 256 tickets and four global sums");
    return 0;
}

static int checkPalette(id<Metal> device, id<Metal> library, id<Metal> queue) {
    id<Metal> f = [library newFunctionWithName:@"palette"];
    NSError *error = nil;
    id<Metal> pipeline = [device newComputePipelineStateWithFunction:f error:&error];
    if (!pipeline) fprintf(stderr, "palette error %s\n", error.localizedDescription.UTF8String);
    CHECK(pipeline);
    id<Metal> reflected = [f newArgumentEncoderWithBufferIndex:0];
    id<Metal> inks = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [inks setDataType:58]; [inks setArrayLength:3]; [inks setIndex:4];
    id<Metal> mode = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [mode setDataType:59]; [mode setIndex:9];
    id<Metal> shift = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [shift setDataType:33]; [shift setIndex:5];
    CHECK((![device newArgumentEncoderWithArguments:@[shift,inks]]));
    [shift setIndex:12];
    id<Metal> manual = [device newArgumentEncoderWithArguments:@[shift,inks,mode]];
    CHECK([manual encodedLength] == 40 && [reflected encodedLength] == 40);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:1 height:1 mipmapped:NO];
    d.usage = 1;
    const uint32_t colors[] = {0xff0000ff, 0xff00ff00, 0xffff0000};
    id<Metal> textures[3];
    for (unsigned i = 0; i < 3; i++) {
        textures[i] = [device newTextureWithDescriptor:d];
        CHECK(textures[i]);
        [textures[i] replaceRegion:(Box){0,0,0,{1,1,1}} mipmapLevel:0 withBytes:colors+i bytesPerRow:4];
    }
    id<Metal> config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setSupportArgumentBuffers:YES];
    id<Metal> sampler = [device newSamplerStateWithDescriptor:config];
    id<Metal> table = [device newBufferWithLength:128 options:0];
    id<Metal> result = [device newBufferWithLength:16*7 options:0];
    CHECK(sampler && [table contents] && [result contents]);
    for (unsigned pass = 0; pass < 2; pass++) {
        id<Metal> args = pass ? manual : reflected;
        NSUInteger offset = pass * 64;
        [args setArgumentBuffer:table offset:offset];
        id __unsafe_unretained list[] = {textures[pass ? 2 : 0],textures[1],textures[pass ? 0 : 2]};
        [args setTextures:list withRange:NSMakeRange(4,3)];
        [args setSamplerState:sampler atIndex:9];
        uint32_t *field = [args constantDataAtIndex:12];
        CHECK(field && ![args constantDataAtIndex:6] && ![args constantDataAtIndex:7]);
        *field = pass+1;
        memset([result contents], 0xff, 16*7);
        id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
        [enc setComputePipelineState:pipeline];
        for (unsigned i = 0; i < 3; ++i) [enc useResource:textures[i] usage:1];
        [enc setBuffer:table offset:offset atIndex:0];
        [enc setBuffer:result offset:0 atIndex:1];
        [enc dispatchThreads:(GroupSize){6,1,1} threadsPerThreadgroup:(GroupSize){3,1,1}];
        [enc endEncoding];
        [commands commit];
        [commands waitUntilCompleted];
        CHECK([commands status] == 4);
        const float *out = [result contents];
        for (unsigned i = 0; i < 6; i++) {
            unsigned index = (i+pass+1)%3, channel = pass ? 2-index : index;
            for (unsigned c = 0; c < 4; c++) CHECK(out[4*i+c] == (float)(c == 3 || c == channel));
        }
        for (unsigned i = 24; i < 28; i++) CHECK(((uint32_t *)[result contents])[i] == UINT32_MAX);
    }
    puts("PASS texture arrays, dynamic RGB selection and two encoders");
    f = [library newFunctionWithName:@"nestedPalette"];
    pipeline = [device newComputePipelineStateWithFunction:f error:&error];
    if (!pipeline) fprintf(stderr, "nested palette error %s\n", error.localizedDescription.UTF8String);
    CHECK(pipeline);
    id<Metal> root = [f newArgumentEncoderWithBufferIndex:0];
    id<Metal> brush = [root newArgumentEncoderForBufferAtIndex:150];
    id<Metal> colorsEncoder = [brush newArgumentEncoderForBufferAtIndex:4];
    CHECK([root encodedLength] == 8 && [brush encodedLength] == 24 && [colorsEncoder encodedLength] == 32);
    id<Metal> middle = [device newBufferWithLength:128 options:0];
    id<Metal> leaf = [device newBufferWithLength:128 options:0];
    [root setArgumentBuffer:table offset:64];
    [brush setArgumentBuffer:middle offset:32];
    [root setBuffer:middle offset:32 atIndex:150];
    [brush setBuffer:leaf offset:16 atIndex:4];
    [brush setSamplerState:sampler atIndex:0];
    uint32_t *count = [brush constantDataAtIndex:2];
    CHECK(count);
    [shift setIndex:1];
    [inks setIndex:8];
    id __unsafe_unretained list[] = {textures[0],textures[1],textures[2]};
    for (unsigned active = 1; active <= 3; ++active) {
        *count = active;
        // The texture array is the final field, so its prefix has a stable
        // layout. Keep the full shader capacity allocated in the buffer.
        [inks setArrayLength:active];
        id<Metal> prefix = [device newArgumentEncoderWithArguments:@[shift,inks]];
        CHECK([prefix encodedLength] == 8 + active*8);
        id<Metal> activeEncoder = active == 3 ? colorsEncoder : prefix;
        [activeEncoder setArgumentBuffer:leaf offset:16];
        uint32_t *rotation = [activeEncoder constantDataAtIndex:1];
        CHECK(rotation);
        *rotation = 1;
        [activeEncoder setTextures:list withRange:NSMakeRange(8,active)];
        memset([result contents], 0xff, 16*7);
        id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
        [enc setComputePipelineState:pipeline];
        [enc useResource:middle usage:1];
        [enc useResource:leaf usage:1];
        for (unsigned i = 0; i < active; i++) [enc useResource:textures[i] usage:1];
        [enc setBuffer:table offset:64 atIndex:0];
        [enc setBuffer:result offset:0 atIndex:1];
        [enc dispatchThreads:(GroupSize){6,1,1} threadsPerThreadgroup:(GroupSize){3,1,1}];
        [enc endEncoding];
        [commands commit];
        [commands waitUntilCompleted];
        CHECK([commands status] == 4);
        const float *out = [result contents];
        for (unsigned i = 0; i < 6; i++) for (unsigned c = 0; c < 4; c++)
            CHECK(out[4*i+c] == (float)(c == 3 || c == (i+1)%active));
        for (unsigned i = 24; i < 28; i++) CHECK(((uint32_t *)[result contents])[i] == UINT32_MAX);
    }
    puts("PASS nested sampler and texture array, 1-3 active entries");
    // A Tier 2 access pattern on CPU-encoded tables. The middle and leaf
    // are not bound directly. Heap declarations must expose their resources.
    HeapSize layout = [device heapBufferSizeAndAlignWithLength:128 options:0];
    CHECK(layout.align && layout.size >= 128 && !(layout.size % layout.align));
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.storageMode = 0;
    desc.type = 1;
    desc.size = 4*layout.size;
    id<Metal> buffers = [device newHeapWithDescriptor:desc];
    id<Metal> guard = [buffers newBufferWithLength:128 options:0 offset:0];
    table = [buffers newBufferWithLength:128 options:0 offset:layout.size];
    middle = [buffers newBufferWithLength:128 options:0 offset:2*layout.size];
    leaf = [buffers newBufferWithLength:128 options:0 offset:3*layout.size];
    CHECK([guard contents] && [table contents] && [middle contents] && [leaf contents]);
    memset([guard contents], 0x5a, 128);
    [root setArgumentBuffer:table offset:64];
    [root setBuffer:middle offset:32 atIndex:150];
    [brush setArgumentBuffer:middle offset:32];
    [brush setBuffer:leaf offset:16 atIndex:4];
    [brush setSamplerState:sampler atIndex:0];
    [colorsEncoder setArgumentBuffer:leaf offset:16];
    uint32_t *entries = [brush constantDataAtIndex:2], *rotation = [colorsEncoder constantDataAtIndex:1];
    CHECK(entries && rotation);
    *entries = 3;
    *rotation = 2;

    desc.type = 0;
    desc.size = 3*[device heapTextureSizeAndAlignWithDescriptor:d].size;
    id<Metal> images = [device newHeapWithDescriptor:desc];
    for (unsigned i = 0; i < 3; i++) {
        textures[i] = [images newTextureWithDescriptor:d];
        CHECK(textures[i]);
        [textures[i] replaceRegion:(Box){0,0,0,{1,1,1}} mipmapLevel:0 withBytes:colors+i bytesPerRow:4];
        [colorsEncoder setTexture:textures[i] atIndex:8+i];
    }
    for (unsigned mode = 0; mode < 3; ++mode) {
        memset([result contents], 0xff, 16*7);
        id<Metal> commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
        [enc setComputePipelineState:pipeline];
        if (!mode) {
            [enc useResource:middle usage:1];
            [enc useResource:leaf usage:1];
            for (unsigned i = 0; i < 3; ++i) [enc useResource:textures[i] usage:1];
        } else if (mode == 1) {
            [enc useHeap:buffers];
            [enc useHeap:images];
        } else {
            id __unsafe_unretained heaps[] = {images,buffers};
            [enc useHeaps:heaps count:2];
        }
        [enc setBuffer:table offset:64 atIndex:0];
        [enc setBuffer:result offset:0 atIndex:1];
        [enc dispatchThreads:(GroupSize){6,1,1} threadsPerThreadgroup:(GroupSize){3,1,1}];
        [enc endEncoding];
        [commands commit];
        [commands waitUntilCompleted];
        CHECK([commands status] == 4);
        const float *out = [result contents];
        for (unsigned i = 0; i < 6; ++i) for (unsigned c = 0; c < 4; ++c)
            CHECK(out[4*i+c] == (float)(c == 3 || c == (i+2)%3));
        for (unsigned i = 24; i < 28; i++) CHECK(((uint32_t *)[result contents])[i] == UINT32_MAX);
        for (unsigned i = 0; i < 128; i++) CHECK(((uint8_t *)[guard contents])[i] == 0x5a);
    }
    puts("PASS heap argument tables, useResource, useHeap and useHeaps, 18 RGBA values and guards");

    return 0;
}

static int checkResources(id<Metal> device, id<Metal> library, id<Metal> queue) {
    id<Metal> function = [library newFunctionWithName:@"sampleTable"];
    NSError *error = nil;
    id<Metal> pipeline = [device newComputePipelineStateWithFunction:function error:&error];
    CHECK(pipeline);
    id<Metal> reflected = [function newArgumentEncoderWithBufferIndex:2];
    id<Metal> image = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [image setIndex:3]; [image setDataType:58];
    id<Metal> mode = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [mode setIndex:9]; [mode setDataType:59];
    id<Metal> manual = [device newArgumentEncoderWithArguments:@[image,mode]];
    CHECK([reflected encodedLength] == 16 && [manual encodedLength] == 16);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:2 height:1 mipmapped:NO];
    d.usage = 1;
    id<Metal> texture = [device newTextureWithDescriptor:d];
    const uint32_t colors[] = {0xff0000ff, 0xff00ff00};
    [texture replaceRegion:(Box){0,0,0,{2,1,1}} mipmapLevel:0 withBytes:colors bytesPerRow:8];
    id<Metal> table = [device newBufferWithLength:48 options:0];
    id<Metal> result = [device newBufferWithLength:32 options:0];
    id<Metal> config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setSupportArgumentBuffers:YES];
    id<Metal> buffer = [queue commandBuffer], enc = [buffer computeCommandEncoder];
    [enc setComputePipelineState:pipeline];
    [enc useResource:texture usage:1];
    // UV 1.25 selects the right green texel with clamp and left red with repeat.
    for (unsigned i = 0; i < 2; i++) {
        id<Metal> args = i ? manual : reflected;
        [config setSAddressMode:2*i];
        id<Metal> sampler = [device newSamplerStateWithDescriptor:config];
        CHECK(sampler);
        [args setArgumentBuffer:table offset:16*(i+1)];
        CHECK(![args constantDataAtIndex:3] && ![args constantDataAtIndex:9]);
        [args setTexture:texture atIndex:3];
        [args setSamplerState:sampler atIndex:9];
        [enc setBuffer:table offset:16*(i+1) atIndex:2];
        [enc setBuffer:result offset:16*i atIndex:0];
        [enc dispatchThreads:(GroupSize){1,1,1} threadsPerThreadgroup:(GroupSize){1,1,1}];
    }
    [enc endEncoding];
    [buffer commit];
    [buffer waitUntilCompleted];
    CHECK([buffer status] == 4);
    const float expected[] = {0,1,0,1, 1,0,0,1};
    CHECK(!memcmp([result contents], expected, sizeof expected));
    // Exercise the same tables in the fragment stage, with a different
    // vertex buffer, then switch the table offset without rebinding it.
    id<Metal> render = [NSClassFromString(@"MTLRenderPipelineDescriptor") new];
    [render setVertexFunction:[library newFunctionWithName:@"column"]];
    [render setFragmentFunction:[library newFunctionWithName:@"paintTable"]];
    [[render colorAttachments][0] setPixelFormat:70];
    pipeline = [device newRenderPipelineStateWithDescriptor:render error:&error];
    CHECK(pipeline);
    MTLTextureDescriptor *target = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:4 height:1 mipmapped:NO];
    target.usage = 5;
    id<Metal> frame = [device newTextureWithDescriptor:target];
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    id<Metal> attachment = pass.colorAttachments[0];
    [attachment setTexture:frame];
    [attachment setLoadAction:2];
    [attachment setStoreAction:1];
    id<Metal> cols = [device newBufferWithLength:8 options:0];
    const uint32_t positions[] = {0, 1};
    memcpy([cols contents], positions, sizeof positions);
    buffer = [queue commandBuffer];
    enc = [buffer renderCommandEncoderWithDescriptor:pass];
    [enc setRenderPipelineState:pipeline];
    [enc useResource:texture usage:1];
    [enc setFragmentBuffer:table offset:16 atIndex:2];
    for (unsigned i = 0; i < 2; i++) {
        [enc setVertexBuffer:cols offset:4*i atIndex:0];
        if (i) [enc setFragmentBufferOffset:32 atIndex:2];
        [enc drawPrimitives:4 vertexStart:0 vertexCount:4 instanceCount:1 baseInstance:0];
    }
    [enc endEncoding];
    [buffer commit];
    [buffer waitUntilCompleted];
    CHECK([buffer status] == 4);
    uint32_t pixels[4];
    [frame getBytes:pixels bytesPerRow:16 fromRegion:(Box){0,0,0,{4,1,1}} mipmapLevel:0];
    CHECK(pixels[0] == colors[1] && pixels[1] == colors[0]);
    puts("PASS texture and sampler tables, compute+fragment, clamp green and repeat red");

    // Reflection follows physical field offsets even with sparse, unordered
    // IDs. Both the parent and child occupy the second element in an array.
    function = [library newFunctionWithName:@"combine"];
    pipeline = [device newComputePipelineStateWithFunction:function error:&error];
    CHECK(pipeline);
    id<Metal> parent = [function newArgumentEncoderWithBufferIndex:2];
    id<Metal> child = [parent newArgumentEncoderForBufferAtIndex:7];
    CHECK([parent encodedLength] == 32 && [child encodedLength] == 16);
    CHECK(![parent newArgumentEncoderForBufferAtIndex:3] && ![child newArgumentEncoderForBufferAtIndex:0]);
    id<Metal> outer = [device newBufferWithLength:64 options:0];
    id<Metal> inner = [device newBufferWithLength:32 options:0];
    CHECK(outer && inner);
    [parent setArgumentBuffer:outer offset:32];
    [child setArgumentBuffer:inner offset:16];
    [parent setTexture:texture atIndex:3];
    id<Metal> repeat = [device newSamplerStateWithDescriptor:config];
    CHECK(repeat);
    [parent setSamplerState:repeat atIndex:2];
    [parent setBuffer:inner offset:16 atIndex:7];
    [child setBuffer:cols offset:4 atIndex:0];
    uint32_t *scale = [parent constantDataAtIndex:8], *bias = [child constantDataAtIndex:1];
    CHECK(scale && bias);
    *scale = 37; *bias = 12;
    memset([result contents], 0xff, 32);
    buffer = [queue commandBuffer];
    enc = [buffer computeCommandEncoder];
    [enc setComputePipelineState:pipeline];
    [enc useResource:texture usage:1];
    [enc useResource:inner usage:1];
    [enc useResource:cols usage:1];
    [enc setBuffer:outer offset:32 atIndex:2];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc dispatchThreads:(GroupSize){1,1,1} threadsPerThreadgroup:(GroupSize){1,1,1}];
    [enc endEncoding];
    [buffer commit];
    [buffer waitUntilCompleted];
    uint32_t *combined = [result contents];
    CHECK([buffer status] == 4 && combined[0] == 255 + 37 + 12 && combined[1] == UINT32_MAX);
    puts("PASS mixed and nested arguments, texture + sampler + child + constants");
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
        // Replay the same inherited ICB on either side of a CPU handoff.
        // The second encoder must read data updated after commit.
        id<Metal> gate = [device newSharedEvent];
        CHECK(gate);
        memset(out, 0xff, (Count+1)*4);
        buffer = [queue commandBuffer];
        for (unsigned pass = 0; pass < 2; ++pass) {
            if (pass) [buffer encodeWaitForEvent:gate value:2];
            encoder = [buffer computeCommandEncoder];
            [encoder setComputePipelineState:indirect];
            [encoder useResource:data usage:1];
            [encoder setBuffer:table offset:0 atIndex:0];
            [encoder setBuffer:result offset:pass*64 atIndex:1];
            [encoder executeCommandsInBuffer:inherited withRange:NSMakeRange(0,1)];
            [encoder endEncoding];
            if (!pass) [buffer encodeSignalEvent:gate value:1];
        }
        [buffer commit];
        BOOL ready = [gate waitUntilSignaledValue:1 timeoutMS:10000];
        BOOL ordered = ready;
        if (ready) {
            for (unsigned i = 0; i < 16; ++i) {
                ordered &= out[i] == 3*values[i] + bias && out[16+i] == UINT32_MAX;
                values[i] += 800;
            }
        }
        [gate setSignaledValue:2];
        [buffer waitUntilCompleted];
        CHECK(ordered && [buffer status] == 4);
        for (unsigned i = 0; i < 16; ++i) {
            CHECK(out[i] == 3*(100+i) + bias);
            CHECK(out[16+i] == 3*(900+i) + bias);
        }
        for (unsigned i = 32; i <= Count; ++i) CHECK(out[i] == UINT32_MAX);
        puts("PASS compute ICB replay across a CPU event, updated inputs and intact guard");
        CHECK(!checkRender(device, library, queue));
        CHECK(!checkGenerated(device, library, queue));
        CHECK(!checkResources(device, library, queue));
        CHECK(!checkNested(device, library, queue));
        CHECK(!checkPalette(device, library, queue));
        CHECK(!checkHistogram(device, library, queue));
        CHECK(!checkChain(device, library, queue));
        puts("PASS indirect dispatch and manual address table, 64 values plus guard");
    }
    return 0;
}
