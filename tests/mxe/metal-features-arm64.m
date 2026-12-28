// SPDX-License-Identifier: MIT
// Distinguish MTLIndirectCommandBuffer from ordinary indirect dispatch,
// and a Metal argument encoder from an address table written by the CPU.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } GroupSize;
@protocol Metal <NSObject>
- (NSUInteger)argumentBuffersSupport;
- (BOOL)supportIndirectCommandBuffers;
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
        printf("MTLIndirectCommandBuffer descriptor=%d create=%d execute=%d pipeline=%d\n",
               NSClassFromString(@"MTLIndirectCommandBufferDescriptor") != nil,
               [device respondsToSelector:NSSelectorFromString(@"newIndirectCommandBufferWithDescriptor:maxCommandCount:options:")],
               [encoder respondsToSelector:NSSelectorFromString(@"executeCommandsInBuffer:withRange:")],
               [pipeline supportIndirectCommandBuffers]);
        printf("MTLArgumentEncoder support=%u descriptor=%d device=%d function=%d\n",
               (unsigned)[device argumentBuffersSupport], NSClassFromString(@"MTLArgumentDescriptor") != nil,
               [device respondsToSelector:NSSelectorFromString(@"newArgumentEncoderWithArguments:")],
               [function respondsToSelector:NSSelectorFromString(@"newArgumentEncoderWithBufferIndex:")]);
        fflush(stdout);

        // A nonzero indirect offset and guard words detect accidental direct
        // dispatch or a driver reading the wrong number of threadgroups.
        enum { Count = 64 };
        id<Metal> data = [device newBufferWithLength:Count*4 options:0];
        id<Metal> result = [device newBufferWithLength:(Count+1)*4 options:0];
        id<Metal> table = [device newBufferWithLength:16 options:0];
        id<Metal> sizes = [device newBufferWithLength:16 options:0];
        CHECK([data contents] && [result contents] && [table contents] && [sizes contents] && [data gpuAddress]);
        uint32_t *values = [data contents], *out = [result contents];
        for (unsigned i = 0; i < Count; ++i) values[i] = 100 + i;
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
        puts("PASS indirect dispatch and manual address table, 64 values plus guard");
    }
    return 0;
}
