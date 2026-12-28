// SPDX-License-Identifier: MIT
// Optional diagnostics. Absence of a capability differs from a wrong result.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } Extent;
typedef struct { NSUInteger x,y,z; Extent size; } Box;
typedef struct { NSUInteger size, align; } SizeAndAlign;
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
@property NSUInteger usage, resourceOptions, hazardTrackingMode;
@end
@interface MTLHeapDescriptor : NSObject
@property NSUInteger type, size, storageMode, hazardTrackingMode;
@end
@protocol Metal <NSObject>
- (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e;
- (id)newFunctionWithName:(NSString *)name;
- (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)computeCommandEncoder;
- (id)computeCommandEncoderWithDispatchType:(NSUInteger)t;
- (NSUInteger)dispatchType;
- (id)newSharedEvent;
- (void)encodeSignalEvent:(id)e value:(uint64_t)v;
- (void)encodeWaitForEvent:(id)e value:(uint64_t)v;
- (void)setSignaledValue:(uint64_t)v;
- (uint64_t)signaledValue;
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)ms;
- (id)blitCommandEncoder;
- (void)copyFromBuffer:(id)from sourceOffset:(NSUInteger)s toBuffer:(id)to destinationOffset:(NSUInteger)d size:(NSUInteger)n;
- (id)newFence;
- (void)updateFence:(id)f;
- (void)waitForFence:(id)f;
- (void)memoryBarrierWithScope:(NSUInteger)s;
- (void)memoryBarrierWithResources:(const id *)r count:(NSUInteger)n;
- (void)setComputePipelineState:(id)p;
- (void)setTexture:(id)t atIndex:(NSUInteger)i;
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)dispatchThreads:(Extent)n threadsPerThreadgroup:(Extent)g;
- (void)useResource:(id)r usage:(NSUInteger)u;
- (void)endEncoding;
- (void)commit;
- (void)waitUntilCompleted;
- (NSUInteger)status;
- (id)newTextureWithDescriptor:(id)d;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l;
- (void)replaceRegion:(Box)r mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)n;
- (NSUInteger)hazardTrackingMode;
- (id)newHeapWithDescriptor:(id)d;
- (SizeAndAlign)heapBufferSizeAndAlignWithLength:(NSUInteger)n options:(NSUInteger)o;
- (SizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(id)d;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)b;
- (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)b;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o;
- (void *)contents;
- (NSUInteger)heapOffset;
- (id)heap;
- (void)makeAliasable;
- (BOOL)isAliasable;
- (id)newArgumentEncoderWithBufferIndex:(NSUInteger)i;
- (id)newArgumentEncoderForBufferAtIndex:(NSUInteger)i;
- (id)newArgumentEncoderWithArguments:(NSArray *)args;
- (NSUInteger)encodedLength;
- (void)setArgumentBuffer:(id)b offset:(NSUInteger)o;
- (void *)constantDataAtIndex:(NSUInteger)i;
- (void)setIndex:(NSUInteger)i;
- (void)setDataType:(NSUInteger)t;
@end
typedef id<Metal> M;

#define REQUIRE(test) do { if (!(test)) { fprintf(stderr,"FAIL line %d %s\n",__LINE__,#test); return 1; } } while (0)
static BOOL complete(M commands) {
    [commands commit];
    [commands waitUntilCompleted];
    return [commands status] == 4;
}

static M compile(M device, NSString *source) {
    NSError *error = nil;
    M lib = [device newLibraryWithSource:source options:nil error:&error];
    if (!lib) fprintf(stderr, "MSL %s\n", error.localizedDescription.UTF8String);
    return lib;
}
static M pipeline(M device, M function) {
    NSError *error = nil;
    M p = [device newComputePipelineStateWithFunction:function error:&error];
    if (!p) fprintf(stderr, "pipeline %s\n", error.localizedDescription.UTF8String);
    return p;
}

static NSString *const pixels = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void produce(texture2d<float, access::write> t [[texture(0)]], uint2 p [[thread_position_in_grid]]) {
    t.write(float4(p.x & 1, p.y & 1, (p.x ^ p.y) & 1, 1), p);
}
kernel void consume(texture2d<float, access::read> src [[texture(0)]],
                    texture2d<float, access::write> dst [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
    float4 v = src.read(uint2(31 - p.x, p.y));
    dst.write(float4(v.b, v.r, v.g, 1), p);
}
)";
enum { Width = 32, Height = 16 };
enum { Fence, Scope, Resources };
static int synchronization(M device, M queue) {
    M lib = compile(device, pixels);
    REQUIRE(lib);
    M producer = pipeline(device, [lib newFunctionWithName:@"produce"]);
    M consumer = pipeline(device, [lib newFunctionWithName:@"consume"]);
    REQUIRE(producer && consumer);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70
                                    width:Width height:Height mipmapped:NO];
    d.usage = 3;
    d.resourceOptions = 1 << 8; // MTLHazardTrackingModeUntracked, shared storage
    d.hazardTrackingMode = 1;
    const char *names[] = {"fence", "scope", "resources"};
    const Extent grid = {Width,Height,1}, group = {8,8,1};
    const Box box = {0,0,0,grid};
    for (unsigned mode = Fence; mode <= Resources; mode++) {
        unsigned errors[2] = {};
        NSUInteger reportedType = 0, hazards = 0;
        for (unsigned enabled = 0; enabled < 2; enabled++) {
            // Each run gets distinct textures, avoiding data from a previous run.
            M src = [device newTextureWithDescriptor:d], dst = [device newTextureWithDescriptor:d];
            REQUIRE(src && dst);
            hazards = [src hazardTrackingMode];
            uint32_t data[Height][Width];
            memset(data, 0x55, sizeof data);
            [src replaceRegion:box mipmapLevel:0 withBytes:data bytesPerRow:4*Width];
            [dst replaceRegion:box mipmapLevel:0 withBytes:data bytesPerRow:4*Width];
            M commands = [queue commandBuffer];
            M enc = mode == Fence ? [commands computeCommandEncoder] : [commands computeCommandEncoderWithDispatchType:1];
            reportedType = [enc dispatchType];
            [enc setComputePipelineState:producer];
            [enc setTexture:src atIndex:0];
            [enc dispatchThreads:grid threadsPerThreadgroup:group];
            if (mode == Fence) {
                M fence = [device newFence];
                REQUIRE(fence);
                if (enabled) [enc updateFence:fence];
                [enc endEncoding];
                enc = [commands computeCommandEncoder];
                if (enabled) [enc waitForFence:fence];
            } else if (enabled && mode == Scope) {
                [enc memoryBarrierWithScope:2]; // MTLBarrierScopeTextures
            } else if (enabled) {
                id textures[] = {src};
                [enc memoryBarrierWithResources:textures count:1];
            }
            [enc setComputePipelineState:consumer];
            [enc setTexture:src atIndex:0];
            [enc setTexture:dst atIndex:1];
            [enc dispatchThreads:grid threadsPerThreadgroup:group];
            [enc endEncoding];
            REQUIRE(complete(commands));
            [dst getBytes:data bytesPerRow:4*Width fromRegion:box mipmapLevel:0];
            for (unsigned y = 0; y < Height; y++) for (unsigned x = 0; x < Width; x++) {
                unsigned red = (31-x) & 1, green = y & 1;
                uint32_t expected = 0xff000000u | ((red ^ green) * 255) | (red * 0xff00) | (green * 0xff0000);
                errors[enabled] += data[y][x] != expected;
            }
        }
        printf("SYNC %s pixels=%u errors_with=%u errors_without=%u dispatch=%lu hazards=%lu %s\n",
               names[mode-Fence], Width*Height, errors[1], errors[0], (unsigned long)reportedType,
               (unsigned long)hazards, errors[1] ? "incorrect" : errors[0] ? "difference" : "inconclusive");
        REQUIRE(!errors[1]);
    }
    return 0;
}

static NSString *const handoffSource = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void fill(device uint *words [[buffer(0)]], uint i [[thread_position_in_grid]]) {
    words[i] = 0x31a50000u + i * 7u;
}
)";

// A CPU-released gate makes an intermediate signal observable. Always open
// it after the bounded wait, even if the implementation batches all waits
// at the beginning of a command buffer.
static int handoff(M device, M queue) {
    enum { Words = 256, Bytes = Words * 4, Untracked = 1 << 8 };
    M lib = compile(device, handoffSource);
    REQUIRE(lib);
    M state = pipeline(device, [lib newFunctionWithName:@"fill"]);
    REQUIRE(state);
    SizeAndAlign block = [device heapBufferSizeAndAlignWithLength:Bytes options:Untracked];
    REQUIRE(block.align && block.size >= Bytes);
    NSUInteger stride = (block.size + block.align - 1) / block.align * block.align;
    MTLHeapDescriptor *d = [MTLHeapDescriptor new];
    d.type = 1;
    d.storageMode = 0;
    d.hazardTrackingMode = 1;
    d.size = 3 * stride;
    M heap = [device newHeapWithDescriptor:d];
    M guard = [heap newBufferWithLength:Bytes options:Untracked offset:0];
    M mid = [heap newBufferWithLength:Bytes options:Untracked offset:stride];
    M dst = [heap newBufferWithLength:Bytes options:Untracked offset:2*stride];
    REQUIRE([guard contents] && [mid contents] && [dst contents]);
    REQUIRE([mid heapOffset] == stride && [dst heapOffset] == 2*stride);
    memset([guard contents], 0x55, Bytes);
    uint32_t expected[Words], untouched[Words];
    for (unsigned i = 0; i < Words; ++i) expected[i] = 0x31a50000u + i*7u;
    memset(untouched, 0x33, Bytes);

    enum { WithFence, WithoutFence, Split, Inline };
    for (unsigned mode = WithFence; mode <= Inline; mode++) {
        memset([mid contents], 0xaa, Bytes);
        memcpy([dst contents], untouched, Bytes);
        M first = [queue commandBuffer], second = mode == Split ? [queue commandBuffer] : first;
        M fence = [device newFence], ready = [device newSharedEvent], gate = [device newSharedEvent];
        REQUIRE(first && second && fence && ready && gate);
        M producer = [first computeCommandEncoder];
        [producer setComputePipelineState:state];
        [producer setBuffer:mid offset:0 atIndex:0];
        [producer dispatchThreads:(Extent){Words,1,1} threadsPerThreadgroup:(Extent){32,1,1}];
        if (mode == WithFence) [producer updateFence:fence];
        [producer endEncoding];
        if (mode >= Split) {
            [first encodeSignalEvent:ready value:1];
            [second encodeWaitForEvent:gate value:1];
        }
        M consumer = [second blitCommandEncoder];
        if (mode == WithFence) [consumer waitForFence:fence];
        [consumer copyFromBuffer:mid sourceOffset:0 toBuffer:dst destinationOffset:0 size:Bytes];
        [consumer endEncoding];

        [first commit];
        if (mode == Split) [second commit];
        if (mode >= Split) {
            BOOL signaled = [ready waitUntilSignaledValue:1 timeoutMS:2000];
            BOOL visible = signaled && !memcmp([mid contents], expected, Bytes);
            BOOL blocked = signaled && !memcmp([dst contents], untouched, Bytes);
            [gate setSignaledValue:1];
            printf("HANDOFF event %s ready_before_gate=%d", mode == Split ? "split" : "inline", signaled);
            if (signaled) printf(" producer_visible=%d consumer_blocked=%d\n", visible, blocked);
            else puts(" timeout, intermediate bytes not inspected");
            if (mode == Split || signaled) REQUIRE(visible && blocked);
        }
        [first waitUntilCompleted];
        [second waitUntilCompleted];
        REQUIRE([first status] == 4 && [second status] == 4);
        if (mode >= Split) REQUIRE([ready signaledValue] == 1);
        for (unsigned i = 0; i < Bytes; i++) REQUIRE(((uint8_t *)[guard contents])[i] == 0x55);
        BOOL correct = !memcmp([mid contents], expected, Bytes) && !memcmp([dst contents], expected, Bytes);
        if (mode <= WithoutFence)
            printf("HANDOFF compute-blit fence=%d correct=%d guard=1\n", mode == WithFence, correct);
        if (mode != WithoutFence) REQUIRE(correct);
    }
    puts("HANDOFF final 256 words and placement guard intact for synchronized cases");
    return 0;
}

static int heapProbe(M device) {
    const NSUInteger length = 4096;
    SizeAndAlign b = [device heapBufferSizeAndAlignWithLength:length options:0];
    REQUIRE(b.align && b.size >= length);
    NSUInteger stride = (b.size + b.align - 1) / b.align * b.align;
    MTLHeapDescriptor *d = [MTLHeapDescriptor new];
    d.storageMode = 0;
    d.type = 1; // placement
    d.size = 3 * stride;
    M heap = [device newHeapWithDescriptor:d];
    M guard = [heap newBufferWithLength:length options:0 offset:0];
    M a = [heap newBufferWithLength:length options:0 offset:stride];
    M bView = [heap newBufferWithLength:length options:0 offset:stride];
    if (!heap || ![guard contents] || ![a contents] || ![bView contents]) {
        puts("HEAP placement shared buffers unavailable");
    } else {
        REQUIRE([a heap] == heap && [bView heap] == heap);
        // Alias observations use shared CPU memory only, sequentially.
        // Leave the non-overlapping allocation as a corruption detector.
        memset([guard contents], 0x5a, length);
        memset([bView contents], 0, length);
        memset([a contents], 0xa5, length);
        BOOL forward = !memcmp([a contents], [bView contents], length);
        memset([bView contents], 0x33, length);
        BOOL reverse = !memcmp([a contents], [bView contents], length);
        printf("HEAP placement requested=%lu offsets=%lu,%lu alias_forward=%d alias_reverse=%d\n",
               (unsigned long)stride, (unsigned long)[a heapOffset], (unsigned long)[bView heapOffset],
               forward, reverse);
        for (NSUInteger i = 0; i < length; i++) REQUIRE(((uint8_t *)[guard contents])[i] == 0x5a);
    }
    MTLTextureDescriptor *tex = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70
                                    width:16 height:16 mipmapped:NO];
    tex.usage = 3;
    SizeAndAlign t = [device heapTextureSizeAndAlignWithDescriptor:tex];
    REQUIRE(t.align && t.size);
    d.size = t.align + t.size;
    M images = [device newHeapWithDescriptor:d];
    M image = [images newTextureWithDescriptor:tex offset:t.align];
    if (image) {
        REQUIRE([image heap] == images);
        printf("HEAP texture requested=%lu offset=%lu\n", (unsigned long)t.align, (unsigned long)[image heapOffset]);
    } else puts("HEAP placement texture unavailable");

    // makeAliasable is for automatic heaps. Keep the original object alive
    // through the next allocation, but never access its contents afterwards.
    d.type = 0;
    d.size = stride;
    M automatic = [device newHeapWithDescriptor:d];
    M first = [automatic newBufferWithLength:length options:0];
    REQUIRE(first && ![automatic newBufferWithLength:length options:0]);
    BOOL before = [first isAliasable];
    [first makeAliasable];
    M second = [automatic newBufferWithLength:length options:0];
    printf("HEAP automatic alias_before=%d alias_after=%d reused_while_alive=%d\n",
           before, [first isAliasable], second != nil);
    return 0;
}

static NSString *const mixedSource = @R"(
#include <metal_stdlib>
using namespace metal;
struct Mixed {
    texture2d<float, access::read> color [[id(0)]];
    uint bias [[id(1)]];
};
kernel void mixed(constant Mixed &t [[buffer(0)]], device uint *out [[buffer(1)]]) {
    out[0] = uint(t.color.read(uint2(1,0)).g * 255.0f) + t.bias;
}
)";
static NSString *const nestedSource = @R"(
#include <metal_stdlib>
using namespace metal;
struct Child {
    const device uint *data [[id(0)]];
    uint bias [[id(1)]];
};
struct Parent { constant Child *child [[id(0)]]; };
kernel void nested(constant Parent &p [[buffer(0)]], device uint *out [[buffer(1)]]) {
    out[0] = p.child->data[1] + p.child->bias;
}
)";

static M descriptor(NSUInteger type, NSUInteger index) {
    M d = [NSClassFromString(@"MTLArgumentDescriptor") new];
    [d setDataType:type];
    [d setIndex:index];
    return d;
}
static M tableBuffer(M device, M encoder) {
    M buffer = [device newBufferWithLength:[encoder encodedLength] options:0];
    [encoder setArgumentBuffer:buffer offset:0];
    return buffer;
}
static int evaluate(M device, M queue, M function, M table, M child, M resource, uint32_t expected) {
    M p = pipeline(device, function);
    REQUIRE(p);
    M result = [device newBufferWithLength:8 options:0];
    uint32_t *words = [result contents];
    REQUIRE(words);
    words[0] = words[1] = UINT32_MAX;
    M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:p];
    [enc setBuffer:table offset:0 atIndex:0];
    [enc setBuffer:result offset:0 atIndex:1];
    if (child) [enc useResource:child usage:1];
    [enc useResource:resource usage:1];
    Extent single = {1,1,1};
    [enc dispatchThreads:single threadsPerThreadgroup:single];
    [enc endEncoding];
    REQUIRE(complete(commands));
    printf("ARG result=%u expected=%u guard=%d\n", words[0], expected, words[1] == UINT32_MAX);
    REQUIRE(words[0] == expected && words[1] == UINT32_MAX);
    return 0;
}

static int mixed(M device, M queue) {
    M lib = compile(device, mixedSource);
    M f = [lib newFunctionWithName:@"mixed"];
    M reflected = [f newArgumentEncoderWithBufferIndex:0];
    M manual = [device newArgumentEncoderWithArguments:@[descriptor(58,0), descriptor(33,1)]];
    printf("ARG mixed function=%d reflected=%d descriptor=%d\n", f != nil, reflected != nil, manual != nil);
    // Don't submit a texture handle through an unrecognised shader layout.
    if (!reflected) { puts("ARG mixed execution unavailable"); return 0; }
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:2 height:1 mipmapped:NO];
    d.usage = 1;
    M texture = [device newTextureWithDescriptor:d];
    REQUIRE(texture);
    const uint32_t colors[] = {0xff0000ff, 0xff00ff00};
    [texture replaceRegion:(Box){0,0,0,{2,1,1}} mipmapLevel:0 withBytes:colors bytesPerRow:8];
    for (unsigned i = 0; i < (manual ? 2 : 1); ++i) {
        M encoder = i ? manual : reflected;
        M table = tableBuffer(device, encoder);
        REQUIRE(table);
        [encoder setTexture:texture atIndex:0];
        uint32_t *bias = [encoder constantDataAtIndex:1];
        REQUIRE(bias);
        *bias = 7+i;
        REQUIRE(!evaluate(device, queue, f, table, nil, texture, 262+i));
    }
    return 0;
}
static int nested(M device, M queue) {
    M lib = compile(device, nestedSource);
    M f = [lib newFunctionWithName:@"nested"];
    M parent = [f newArgumentEncoderWithBufferIndex:0];
    BOOL method = [parent respondsToSelector:@selector(newArgumentEncoderForBufferAtIndex:)];
    M child = method ? [parent newArgumentEncoderForBufferAtIndex:0] : nil;
    printf("ARG nested function=%d parent=%d child_selector=%d reflected_child=%d\n",
           f != nil, parent != nil, method, child != nil);
    if (!parent) { puts("ARG nested execution unavailable"); return 0; }
    // A manually described child tests pointer traversal separately from
    // whether the parent knows how to construct a nested argument encoder.
    if (!child) {
        child = [device newArgumentEncoderWithArguments:@[descriptor(60,0),descriptor(33,1)]];
        puts("ARG nested using manually described child");
    }
    if (!child) { puts("ARG nested child unavailable"); return 0; }
    M outer = tableBuffer(device, parent);
    M inner = tableBuffer(device, child);
    M values = [device newBufferWithLength:8 options:0];
    REQUIRE(outer && inner && [values contents]);
    uint32_t *data = [values contents];
    data[0] = 2; data[1] = 345;
    [child setBuffer:values offset:0 atIndex:0];
    uint32_t *bias = [child constantDataAtIndex:1];
    REQUIRE(bias);
    *bias = 67;
    [parent setBuffer:inner offset:0 atIndex:0];
    return evaluate(device, queue, f, outer, inner, values, 412);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        M device = MTLCreateSystemDefaultDevice();
        M queue = [device newCommandQueue];
        REQUIRE(device && queue);
        const char *selected = argc > 1 ? argv[1] : "all";
        BOOL all = !strcmp(selected, "all");
        int status = 0;
        BOOL ran = NO;
#define PROBE(name, expression) if (all || !strcmp(selected, name)) { ran = YES; status |= (expression); fflush(stdout); }
        PROBE("sync", synchronization(device, queue))
        PROBE("handoff", handoff(device, queue))
        PROBE("heap", heapProbe(device))
        PROBE("mixed", mixed(device, queue))
        PROBE("nested", nested(device, queue))
        if (!ran) { fprintf(stderr, "expected sync, handoff, heap, mixed, nested or all\n"); return 2; }
        return status;
    }
}
