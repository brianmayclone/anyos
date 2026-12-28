// SPDX-License-Identifier: MIT
// Verify shader values independently of the bytes copied back from textures.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } Extent;
typedef struct { NSUInteger x,y,z; Extent size; } Box;
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
@property NSUInteger usage, textureType, sampleCount, storageMode;
@end
@interface MTLRenderPassDescriptor : NSObject
+ (id)renderPassDescriptor;
@property (readonly) NSArray *colorAttachments;
@end
@protocol Metal <NSObject>
- (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e;
- (id)newFunctionWithName:(NSString *)name;
- (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id)newRenderPipelineStateWithDescriptor:(id)d error:(NSError **)e;
- (id)newTextureViewWithPixelFormat:(NSUInteger)f;
- (id)newTextureWithDescriptor:(id)d;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o;
- (void *)contents;
- (void)replaceRegion:(Box)r mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)n;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l;
- (id)newCommandQueue;
- (id)commandBuffer;
- (id)computeCommandEncoder;
- (void)setComputePipelineState:(id)p;
- (void)setTexture:(id)t atIndex:(NSUInteger)i;
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)dispatchThreads:(Extent)n threadsPerThreadgroup:(Extent)g;
- (void)setVertexFunction:(id)f;
- (void)setFragmentFunction:(id)f;
- (void)setRasterSampleCount:(NSUInteger)n;
- (NSArray *)colorAttachments;
- (void)setPixelFormat:(NSUInteger)f;
- (void)setTexture:(id)t;
- (void)setResolveTexture:(id)t;
- (void)setLoadAction:(NSUInteger)v;
- (void)setStoreAction:(NSUInteger)v;
- (id)renderCommandEncoderWithDescriptor:(id)d;
- (void)setRenderPipelineState:(id)p;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n;
- (void)endEncoding;
- (void)commit;
- (void)waitUntilCompleted;
- (NSUInteger)status;
@end
typedef id<Metal> M;
enum { Width = 16, Height = 8, Pixels = Width*Height, RGB10A2 = 90, BGR10A2 = 94, RGBA16F = 115, RGBA32F = 125, BGRA10XR = 552 };
static const Box box = {0,0,0,{Width,Height,1}};
#define CHECK(test) do { if (!(test)) { fprintf(stderr, "FAIL formats line %d %s\n",__LINE__,#test); return 1; } } while (0)

static NSString *const source = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void mirror(texture2d<float, access::read> src [[texture(0)]],
                   texture2d<float, access::write> dst [[texture(1)]],
                   device float4 *seen [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    float4 v = src.read(uint2(15 - p.x, p.y));
    seen[16*p.y + p.x] = v;
    dst.write(v.bgra, p);
}
kernel void adjust(texture2d<float, access::read_write> dst [[texture(0)]],
                   device float4 *seen [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    float4 v = dst.read(p);
    seen[16*p.y + p.x] = v;
    dst.write(v.bgra, p);
}
vertex float4 square(uint i [[vertex_id]]) {
    return float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1);
}
struct Pair { float4 left [[color(0)]]; float4 right [[color(1)]]; };
fragment Pair pair() {
    Pair o;
    o.left = float4(-0.5f, 0.25f, 2.0f, 1.0f);
    o.right = float4(4.0f, -2.0f, 0.125f, 0.5f);
    return o;
}
fragment Pair samples(uint sample [[sample_id]]) {
    float v = float(sample+1)*0.25f;
    Pair o;
    o.left = float4(v, v*2, -v, 1.0f);
    o.right = float4(4.0f-v, -2.0f, v*0.5f, 0.5f);
    return o;
}
)";

static M texture(M device, NSUInteger format, NSUInteger usage, NSUInteger samples) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                  width:Width height:Height mipmapped:NO];
    d.usage = usage;
    if (samples > 1) { d.textureType = 4; d.sampleCount = samples; d.storageMode = 2; }
    return [device newTextureWithDescriptor:d];
}

static BOOL complete(M commands) {
    [commands commit];
    [commands waitUntilCompleted];
    return [commands status] == 4;
}

typedef struct { float r,g,b,a; } Pixel;
static unsigned stride(unsigned format) {
    return format == BGR10A2 ? 4 : format == RGBA16F ? 8 : 16;
}
static void pack(void *dst, unsigned format, Pixel p) {
    if (format == BGR10A2) {
        uint32_t bits = (uint32_t)(p.b*1023+0.5f) | ((uint32_t)(p.g*1023+0.5f) << 10) |
                        ((uint32_t)(p.r*1023+0.5f) << 20) | ((uint32_t)(p.a*3+0.5f) << 30);
        memcpy(dst, &bits, sizeof bits);
    } else if (format == RGBA16F) {
        const _Float16 values[] = {p.r,p.g,p.b,p.a};
        memcpy(dst, values, sizeof values);
    } else memcpy(dst, &p, sizeof p);
}
static int compute(M device, M queue, M pipeline, M adjust, unsigned format, BOOL useView, const char *name) {
    M src = texture(device,format,1,1);
    M backing = useView ? texture(device,RGB10A2,3|16,1) : texture(device,format,3,1);
    M dst = useView ? [backing newTextureViewWithPixelFormat:format] : backing;
    M result = [device newBufferWithLength:sizeof(Pixel)*(Pixels+1) options:0];
    CHECK(src && dst && [result contents]);
    uint8_t input[Pixels*16], output[Pixels*16], wanted[16];
    Pixel reference[Pixels];
    unsigned bytes = stride(format);
    for (unsigned i = 0; i < Pixels; i++) {
        unsigned x = i%Width, y = i/Width;
        Pixel p = format == BGR10A2 ?
            (Pixel){(23+x*31)/1023.0f, (900-y*17)/1023.0f, (700-i)/1023.0f, (i%4)/3.0f} :
            (Pixel){-0.5f-x*0.125f, 0.25f+y*0.0625f, 2.0f+i*0.03125f, 1.0f};
        reference[i] = p;
        pack(input + i*bytes, format, p);
    }
    memset([result contents],0xff,sizeof(Pixel)*(Pixels+1));
    [src replaceRegion:box mipmapLevel:0 withBytes:input bytesPerRow:bytes*Width];
    M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:pipeline];
    [enc setTexture:src atIndex:0]; [enc setTexture:dst atIndex:1];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc dispatchThreads:box.size threadsPerThreadgroup:(Extent){8,4,1}];
    [enc endEncoding];
    CHECK(complete(commands));
    [backing getBytes:output bytesPerRow:bytes*Width fromRegion:box mipmapLevel:0];
    Pixel *seen = [result contents];
    for (unsigned i = 0; i < Pixels; i++) {
        Pixel p = reference[i ^ (Width-1)], q = seen[i];
        CHECK(__builtin_fabsf(q.r-p.r) < 1e-6f && __builtin_fabsf(q.g-p.g) < 1e-6f &&
              __builtin_fabsf(q.b-p.b) < 1e-6f && __builtin_fabsf(q.a-p.a) < 1e-6f);
        pack(wanted, format, (Pixel){p.b,p.g,p.r,p.a});
        CHECK(!memcmp(output+i*bytes, wanted, bytes));
    }
    CHECK(((uint32_t *)[result contents])[Pixels*4] == UINT32_MAX);
    // A read_write texture uses a storage view for both operations.
    memset(seen,0xff,sizeof(Pixel)*(Pixels+1));
    commands = [queue commandBuffer];
    enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:adjust];
    [enc setTexture:dst atIndex:0];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc dispatchThreads:box.size threadsPerThreadgroup:(Extent){8,4,1}];
    [enc endEncoding];
    CHECK(complete(commands));
    [backing getBytes:output bytesPerRow:bytes*Width fromRegion:box mipmapLevel:0];
    for (unsigned i = 0; i < Pixels; i++) {
        unsigned index = i ^ (Width-1);
        Pixel p = reference[index], q = seen[i];
        CHECK(__builtin_fabsf(q.r-p.b) < 1e-6f && __builtin_fabsf(q.g-p.g) < 1e-6f &&
              __builtin_fabsf(q.b-p.r) < 1e-6f && __builtin_fabsf(q.a-p.a) < 1e-6f);
        CHECK(!memcmp(output+i*bytes, input+index*bytes, bytes));
    }
    CHECK(((uint32_t *)[result contents])[Pixels*4] == UINT32_MAX);
    printf("PASS compute %s %u pixels read, write and read_write\n", name, Pixels);
    return 0;
}

static int render(M device, M queue, M lib, unsigned samples) {
    M config = [NSClassFromString(@"MTLRenderPipelineDescriptor") new];
    [config setVertexFunction:[lib newFunctionWithName:@"square"]];
    [config setFragmentFunction:[lib newFunctionWithName:samples > 1 ? @"samples" : @"pair"]];
    [config setRasterSampleCount:samples];
    const unsigned formats[] = {RGBA16F,RGBA32F};
    M targets[2];
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    for (unsigned i = 0; i < 2; ++i) {
        [[config colorAttachments][i] setPixelFormat:formats[i]];
        targets[i] = texture(device,formats[i],5,1);
        CHECK(targets[i]);
        M attachment = pass.colorAttachments[i];
        [attachment setLoadAction:2];
        if (samples > 1) {
            M msaa = texture(device,formats[i],4,samples);
            CHECK(msaa);
            [attachment setTexture:msaa];
            [attachment setResolveTexture:targets[i]];
            [attachment setStoreAction:2];
        } else {
            [attachment setTexture:targets[i]];
            [attachment setStoreAction:1];
        }
    }
    NSError *error = nil;
    M pipeline = [device newRenderPipelineStateWithDescriptor:config error:&error];
    if (!pipeline) fprintf(stderr, "pipeline %s\n", error.localizedDescription.UTF8String);
    CHECK(pipeline);
    M commands = [queue commandBuffer], enc = [commands renderCommandEncoderWithDescriptor:pass];
    [enc setRenderPipelineState:pipeline];
    [enc drawPrimitives:4 vertexStart:0 vertexCount:4];
    [enc endEncoding];
    CHECK(complete(commands));
    // Four different per-sample values average to 0.625, distinct from
    // every input. Resolving by taking sample zero cannot pass this test.
    const Pixel plain[] = {{-0.5f,0.25f,2,1},{4,-2,0.125f,0.5f}};
    const Pixel resolved[] = {{0.625f,1.25f,-0.625f,1},{3.375f,-2,0.3125f,0.5f}};
    for (unsigned i = 0; i < 2; ++i) {
        uint8_t actual[Pixels*16], wanted[16];
        unsigned bytes = stride(formats[i]);
        pack(wanted,formats[i],samples > 1 ? resolved[i] : plain[i]);
        [targets[i] getBytes:actual bytesPerRow:bytes*Width fromRegion:box mipmapLevel:0];
        for (unsigned j = 0; j < Pixels; ++j) {
            if (memcmp(wanted,actual+j*bytes,bytes)) {
                fprintf(stderr,"mismatch target=%u samples=%u pixel=%u first bytes=%02x%02x expected=%02x%02x\n",
                        i,samples,j,actual[j*bytes],actual[j*bytes+1],wanted[0],wanted[1]);
                return 1;
            }
        }
    }
    printf("PASS MRT %ux RGBA16Float and RGBA32Float %u pixels\n",samples,2*Pixels);
    return 0;
}
int main(void) {
    @autoreleasepool {
        M device = MTLCreateSystemDefaultDevice(), queue = [device newCommandQueue];
        CHECK(device && queue);
        NSError *error = nil;
        M lib = [device newLibraryWithSource:source options:nil error:&error];
        if (!lib) fprintf(stderr,"MSL %s\n",error.localizedDescription.UTF8String);
        CHECK(lib);
        M pipeline = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"mirror"] error:&error];
        M adjust = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"adjust"] error:&error];
        CHECK(pipeline && adjust);
        int status = compute(device, queue, pipeline, adjust, RGBA16F, NO, "RGBA16Float");
        status |= compute(device, queue, pipeline, adjust, RGBA32F, NO, "RGBA32Float");
        status |= compute(device, queue, pipeline, adjust, BGR10A2, NO, "BGR10A2Unorm");
        status |= compute(device, queue, pipeline, adjust, BGR10A2, YES, "BGR10A2View");
        printf("BGRA10_XR format 552 available=%d\n", texture(device,BGRA10XR,3,1) != nil);
        fflush(stdout);
        status |= render(device, queue, lib, 1);
        status |= render(device, queue, lib, 4);
        return status;
    }
}
