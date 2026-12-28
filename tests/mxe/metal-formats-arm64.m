// SPDX-License-Identifier: MIT
// Verify shader values independently of the bytes copied back from textures.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } Extent;
typedef struct { NSUInteger x,y,z; Extent size; } Box;
typedef struct { NSUInteger x,y,z; } Origin;
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
@property NSUInteger usage, textureType, sampleCount, storageMode, depth, mipmapLevelCount, arrayLength;
@end
@interface MTLRenderPassDescriptor : NSObject
+ (id)renderPassDescriptor;
@property (readonly) NSArray *colorAttachments;
@end
typedef struct { NSUInteger size, align; } HeapSize;
@interface MTLHeapDescriptor : NSObject
@property NSUInteger type, size, storageMode;
@end
@protocol Metal <NSObject>
- (HeapSize)heapTextureSizeAndAlignWithDescriptor:(id)d;
- (id)newHeapWithDescriptor:(id)d;
- (NSUInteger)usedSize;
- (NSUInteger)maxAvailableSizeWithAlignment:(NSUInteger)alignment;
- (void)makeAliasable;
- (NSUInteger)heapOffset;
- (NSUInteger)bufferBytesPerRow;
- (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)o;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)b;
- (NSUInteger)mipmapLevelCount;
- (NSUInteger)width;
- (NSUInteger)height;
- (NSUInteger)depth;
- (id)parentTexture;
- (id)rootResource;
- (NSUInteger)parentRelativeLevel;
- (NSUInteger)parentRelativeSlice;
- (NSUInteger)arrayLength;
- (id)newTextureViewWithPixelFormat:(NSUInteger)f textureType:(NSUInteger)t levels:(NSRange)l slices:(NSRange)s;
- (id)blitCommandEncoder;
- (void)copyFromBuffer:(id)b sourceOffset:(NSUInteger)o sourceBytesPerRow:(NSUInteger)r
   sourceBytesPerImage:(NSUInteger)i sourceSize:(Extent)s toTexture:(id)t
      destinationSlice:(NSUInteger)l destinationLevel:(NSUInteger)v destinationOrigin:(Origin)p;
- (void)copyFromTexture:(id)t sourceSlice:(NSUInteger)l sourceLevel:(NSUInteger)v
           sourceOrigin:(Origin)p sourceSize:(Extent)s toTexture:(id)b
       destinationSlice:(NSUInteger)k destinationLevel:(NSUInteger)w destinationOrigin:(Origin)q;
- (void)copyFromTexture:(id)t sourceSlice:(NSUInteger)l sourceLevel:(NSUInteger)v
           sourceOrigin:(Origin)p sourceSize:(Extent)s toBuffer:(id)b
      destinationOffset:(NSUInteger)o destinationBytesPerRow:(NSUInteger)r
destinationBytesPerImage:(NSUInteger)i;
- (void)generateMipmapsForTexture:(id)t;
- (void)setMipFilter:(NSUInteger)f;
- (void)setMinFilter:(NSUInteger)f;
- (void)setMagFilter:(NSUInteger)f;
- (id)newSamplerStateWithDescriptor:(id)d;
- (void)setSamplerState:(id)s atIndex:(NSUInteger)i;
- (void)replaceRegion:(Box)r mipmapLevel:(NSUInteger)l slice:(NSUInteger)s withBytes:(const void *)p
          bytesPerRow:(NSUInteger)n bytesPerImage:(NSUInteger)b;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)n bytesPerImage:(NSUInteger)b
      fromRegion:(Box)r mipmapLevel:(NSUInteger)l slice:(NSUInteger)s;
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
kernel void readSlices(texture2d_array<float> t [[texture(0)]], sampler s [[sampler(0)]],
                       device float4 *result [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    result[6*p.y+p.x] = t.sample(s,float2(0.5f),p.x,level(float(p.y)));
}
kernel void rayCube(texturecube<float> t [[texture(0)]], sampler s [[sampler(0)]],
                    device const float4 *rays [[buffer(0)]], device float4 *result [[buffer(1)]],
                    uint i [[thread_position_in_grid]]) {
    result[i] = t.sample(s,rays[i].xyz,level(rays[i].w));
}
kernel void readFaces(texturecube<float> t [[texture(0)]], sampler s [[sampler(0)]],
                      device float4 *result [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    float sign = (p.x & 1) ? -1.0f : 1.0f;
    float3 dir = p.x < 2 ? float3(sign,0,0) : p.x < 4 ? float3(0,sign,0) : float3(0,0,sign);
    result[6*p.y+p.x] = t.sample(s,dir,level(float(p.y)));
}
kernel void editVolume(texture3d<float, access::read_write> lut [[texture(0)]],
                       uint3 p [[thread_position_in_grid]]) {
    lut.write(lut.read(p).bgra, p);
}
kernel void probeVolume(texture3d<float> lut [[texture(0)]], sampler filter [[sampler(0)]],
                        device float4 *result [[buffer(0)]], uint3 p [[thread_position_in_grid]]) {
    uint3 size = uint3(lut.get_width(),lut.get_height(),lut.get_depth());
    float3 coord = (float3(p)+1.0f)/float3(size);
    result[p.x+(size.x-1)*(p.y+(size.y-1)*p.z)] = lut.sample(filter,coord,level(0));
}
kernel void convertCube(texture3d<float, access::read> src [[texture(0)]],
                        texture3d<float, access::write> dst [[texture(1)]],
                        uint3 p [[thread_position_in_grid]]) {
    dst.write(src.read(p).bgra, p);
}
kernel void sampleOdd(texture3d<float> lut [[texture(0)]], sampler filter [[sampler(0)]],
                      device const float4 *positions [[buffer(0)]],
                      device float4 *result [[buffer(1)]], uint i [[thread_position_in_grid]]) {
    for (uint j = 0; j < 5; j++)
        result[5*i+j] = lut.sample(filter,positions[i].xyz,level(float(j)*0.5f));
}
kernel void sampleCube(texture3d<float> lut [[texture(0)]], sampler filter [[sampler(0)]],
                       device float4 *result [[buffer(0)]], uint3 p [[thread_position_in_grid]]) {
    float3 coord = (float3(p) + 1.0f) * 0.25f;
    result[p.x + 3*p.y + 9*p.z] = lut.sample(filter, coord, level(0));
    if (p.x < 2 && p.y < 2 && p.z < 2) {
        // At the clamped edges, level 0 would return different values.
        result[27 + p.x + 2*p.y + 4*p.z] = lut.sample(filter, float3(p), level(1));
    }
    if (p.x + p.y + p.z == 0)
        result[35] = lut.sample(filter, float3(0.125f), level(2));
}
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

static int placement(M device, M queue, M adjust, unsigned format, const char *name) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                  width:Width height:Height mipmapped:NO];
    d.usage = 3;
    HeapSize layout = [device heapTextureSizeAndAlignWithDescriptor:d];
    CHECK(layout.align && layout.size);
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = 1;
    desc.storageMode = 0;
    desc.size = layout.align + layout.size;
    M heap = [device newHeapWithDescriptor:desc];
    M image = [heap newTextureWithDescriptor:d offset:layout.align];
    M alias = [heap newBufferWithLength:layout.size options:0 offset:layout.align];
    M guard = [heap newBufferWithLength:layout.align options:0 offset:0];
    CHECK(image && [alias contents] && [guard contents] && [heap usedSize] == desc.size);
    CHECK([image heapOffset] == layout.align && [alias heapOffset] == layout.align);
    NSUInteger row = [image bufferBytesPerRow];
    unsigned bytes = stride(format);
    CHECK(row >= Width*bytes && row*Height <= layout.size);
    uint8_t *backing = [alias contents];
    memset(backing,0x33,layout.size);
    memset([guard contents],0x55,layout.align);
    Pixel reference[Pixels];
    for (unsigned i = 0; i < Pixels; i++) {
        // Keep a low mantissa bit in the 32-bit case that half would lose.
        float fine = format == RGBA32F ? 1.0f/65536 : 0;
        reference[i] = (Pixel){-1.0f-i/128.0f-fine,0.25f,2.0f+i/64.0f+fine,1};
        pack(backing + (i/Width)*row + (i%Width)*bytes,format,reference[i]);
    }
    M seen = [device newBufferWithLength:(Pixels+1)*sizeof(Pixel) options:0];
    CHECK([seen contents]);
    memset([seen contents],0xff,(Pixels+1)*sizeof(Pixel));
    M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:adjust];
    [enc setTexture:image atIndex:0];
    [enc setBuffer:seen offset:0 atIndex:0];
    [enc dispatchThreads:box.size threadsPerThreadgroup:(Extent){8,4,1}];
    [enc endEncoding];
    CHECK(complete(commands));
    CHECK(!memcmp([seen contents],reference,sizeof reference));
    CHECK(((uint32_t *)[seen contents])[Pixels*4] == UINT32_MAX);
    for (unsigned i = 0; i < Pixels; i++) {
        Pixel p = reference[i];
        uint8_t wanted[16];
        pack(wanted,format,(Pixel){p.b,p.g,p.r,p.a});
        CHECK(!memcmp(backing + (i/Width)*row + (i%Width)*bytes,wanted,bytes));
    }
    for (NSUInteger i = 0; i < layout.size; i++) {
        if (i/row >= Height || i%row >= Width*bytes) CHECK(backing[i] == 0x33);
    }
    for (NSUInteger i = 0; i < layout.align; i++) CHECK(((uint8_t *)[guard contents])[i] == 0x55);
    printf("PASS placement alias %s CPU buffer to GPU read_write to CPU buffer, 128 pixels and guards\n",name);
    return 0;
}

// Every component is linear in each axis separately. This gives an exact
// CPU reference at the center of each 2x2x2 block and at the cube center.
static Pixel colorAt(float x, float y, float z) {
    return (Pixel){1.0f+z/4, y/2-0.25f, x/4-0.5f, 0.125f+x*y*z/64};
}

static MTLTextureDescriptor *volumeDescriptor(unsigned format, Extent size) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                  width:size.width height:size.height mipmapped:NO];
    d.textureType = 7;
    d.depth = size.depth;
    d.usage = 3;
    return d;
}

static int placedVolume(M device, M queue, M edit, M sample, M sampler,
                        unsigned format, const char *name, Extent size) {
    MTLTextureDescriptor *d = volumeDescriptor(format,size);
    HeapSize layout = [device heapTextureSizeAndAlignWithDescriptor:d];
    CHECK(layout.align && layout.size);
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = 1;
    desc.storageMode = 0;
    desc.size = layout.size+2*layout.align;
    M heap = [device newHeapWithDescriptor:desc];
    CHECK(heap && ![heap newTextureWithDescriptor:d offset:1] && ![heap usedSize]);
    d.mipmapLevelCount = 2;
    CHECK(![heap newTextureWithDescriptor:d offset:0] && ![heap usedSize]);
    d.mipmapLevelCount = 1;
    M image = [heap newTextureWithDescriptor:d offset:layout.align];
    CHECK(image && [image heapOffset] == layout.align);
    M view = [heap newBufferWithLength:layout.size options:0 offset:layout.align];
    M left = [heap newBufferWithLength:layout.align options:0 offset:0];
    M right = [heap newBufferWithLength:layout.align options:0 offset:layout.align+layout.size];
    CHECK([view contents] && [left contents] && [right contents] && [heap usedSize] == desc.size);
    memset([left contents],0xa5,layout.align);
    memset([right contents],0x5a,layout.align);
    uint8_t *base = [view contents];
    unsigned w = size.width, h = size.height, depth = size.depth, bytes = stride(format);
    NSUInteger row = [image bufferBytesPerRow], plane = row*h;
    CHECK(row >= w*bytes && plane*depth <= layout.size);
    memset(base,0x33,layout.size);
    for (unsigned z = 0; z < depth; z++) for (unsigned y = 0; y < h; y++)
        for (unsigned x = 0; x < w; x++) {
            Pixel v = colorAt(x,y,z);
            pack(base+z*plane+y*row+x*bytes,format,(Pixel){v.b,v.g,v.r,v.a});
        }

    unsigned count = (w-1)*(h-1)*(depth-1);
    M result = [device newBufferWithLength:(count+1)*sizeof(Pixel) options:0];
    CHECK([result contents]);
    memset([result contents],0xff,(count+1)*sizeof(Pixel));
    M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:edit];
    [enc setTexture:image atIndex:0];
    [enc dispatchThreads:size threadsPerThreadgroup:(Extent){2,2,2}];
    [enc endEncoding];
    enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:sample];
    [enc setTexture:image atIndex:0];
    [enc setSamplerState:sampler atIndex:0];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc dispatchThreads:(Extent){w-1,h-1,depth-1} threadsPerThreadgroup:(Extent){2,2,2}];
    [enc endEncoding];
    CHECK(complete(commands));

    const Pixel *samples = [result contents];
    unsigned n = 0;
    for (unsigned z = 0; z < depth; z++) for (unsigned y = 0; y < h; y++)
        for (unsigned x = 0; x < w; x++) {
            uint8_t expected[16];
            pack(expected,format,colorAt(x,y,z));
            CHECK(!memcmp(base+z*plane+y*row+x*bytes,expected,bytes));
            if (x+1 < w && y+1 < h && z+1 < depth) {
                Pixel a = samples[n++], b = colorAt(x+0.5f,y+0.5f,z+0.5f);
                CHECK(__builtin_fabsf(a.r-b.r) < 1e-5f && __builtin_fabsf(a.g-b.g) < 1e-5f &&
                      __builtin_fabsf(a.b-b.b) < 1e-5f && __builtin_fabsf(a.a-b.a) < 1e-5f);
            }
        }
    CHECK(n == count);
    for (unsigned i = count*4; i < (count+1)*4; i++) CHECK(((uint32_t *)samples)[i] == UINT32_MAX);
    for (NSUInteger i = 0; i < layout.size; i++)
        if (i >= plane*depth || i%row >= w*bytes) CHECK(base[i] == 0x33);
    for (NSUInteger i = 0; i < layout.align; i++) {
        CHECK(((uint8_t *)[left contents])[i] == 0xa5);
        CHECK(((uint8_t *)[right contents])[i] == 0x5a);
    }
    printf("PASS 3D placement %s %ux%ux%u row=%lu plane=%lu voxels=%u samples=%u guards=2\n",
           name,w,h,depth,(unsigned long)row,(unsigned long)plane,w*h*depth,count);
    return 0;
}

// Use synchronous transfers only. Each lifetime initializes its own data
// and finishes all access before makeAliasable or the next placement.
static int volumeData(M image, unsigned format, unsigned generation) {
    enum { W = 5, H = 4, D = 3, Count = W*H*D };
    uint8_t input[Count*16], output[Count*16];
    unsigned bytes = stride(format), row = W*bytes, plane = H*row;
    for (unsigned i = 0; i < Count; ++i) {
        Pixel p = colorAt(i%W,(i/W)%H,i/(W*H));
        p.r += generation*4;
        p.b -= generation*2;
        pack(input + i*bytes,format,p);
    }
    Box region = {0,0,0,{W,H,D}};
    [image replaceRegion:region mipmapLevel:0 slice:0 withBytes:input bytesPerRow:row bytesPerImage:plane];
    memset(output,0xff,sizeof output);
    [image getBytes:output bytesPerRow:row bytesPerImage:plane fromRegion:region mipmapLevel:0 slice:0];
    CHECK(!memcmp(input,output,D*plane));
    return 0;
}

static int reuseVolume(M device, unsigned format, const char *name) {
    MTLTextureDescriptor *d = volumeDescriptor(format,(Extent){5,4,3});
    HeapSize layout = [device heapTextureSizeAndAlignWithDescriptor:d];
    CHECK(layout.align && layout.size);
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = 1;
    desc.storageMode = 0;
    NSUInteger guards = 2*layout.align;
    desc.size = guards+layout.size;
    M heap = [device newHeapWithDescriptor:desc];
    M left = [heap newBufferWithLength:layout.align options:0 offset:0];
    M right = [heap newBufferWithLength:layout.align options:0 offset:layout.align+layout.size];
    CHECK([left contents] && [right contents] && [heap usedSize] == guards);
    memset([left contents],0xa5,layout.align);
    memset([right contents],0x5a,layout.align);
    for (unsigned pass = 0; pass < 2; ++pass) {
        @autoreleasepool {
            __attribute__((objc_precise_lifetime)) M image = [heap newTextureWithDescriptor:d offset:layout.align];
            CHECK(image && [image heapOffset] == layout.align && [heap usedSize] == desc.size);
            CHECK(!volumeData(image,format,pass));
            [image makeAliasable];
            // Placement is explicit. MXE counts this view until release.
            CHECK([heap usedSize] == desc.size);
        }
        CHECK([heap usedSize] == guards);
        CHECK([heap maxAvailableSizeWithAlignment:layout.align] == layout.size);
        for (NSUInteger i = 0; i < layout.align; i++) {
            CHECK(((uint8_t *)[left contents])[i] == 0xa5);
            CHECK(((uint8_t *)[right contents])[i] == 0x5a);
        }
    }
    printf("PASS 3D placement reuse %s offset=%lu used=%lu/%lu/%lu two patterns, guards intact\n",
           name,(unsigned long)layout.align,(unsigned long)guards,(unsigned long)desc.size,(unsigned long)guards);

    // Automatic heaps return the counted span immediately even if the
    // old wrapper lives longer. Destruction must not free its replacement.
    desc.type = 0;
    desc.size = layout.size;
    M automatic = [device newHeapWithDescriptor:desc];
    M replacement = nil;
    @autoreleasepool {
        __attribute__((objc_precise_lifetime)) M first = [automatic newTextureWithDescriptor:d];
        CHECK(first && [first heapOffset] == 0 && [automatic usedSize] == layout.size);
        CHECK(!volumeData(first,format,2));
        [first makeAliasable];
        CHECK([automatic usedSize] == 0);
        replacement = [automatic newTextureWithDescriptor:d];
        CHECK(replacement && [replacement heapOffset] == 0 && [automatic usedSize] == layout.size);
    }
    CHECK([automatic usedSize] == layout.size);
    CHECK(!volumeData(replacement,format,3));
    replacement = nil;
    CHECK([automatic usedSize] == 0);
    printf("PASS 3D automatic reuse %s capacity released before wrapper destruction\n",name);
    return 0;
}

static int placementBounds(M device, unsigned format) {
    // At one voxel per row, driver padding spans several heap pages.
    MTLTextureDescriptor *d = volumeDescriptor(format,(Extent){1,4,600});
    HeapSize layout = [device heapTextureSizeAndAlignWithDescriptor:d];
    CHECK(layout.align && layout.size >= 4*600*stride(format));
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = 1;
    desc.storageMode = 0;
    desc.size = layout.size;
    M heap = [device newHeapWithDescriptor:desc];
    CHECK(heap && ![heap newTextureWithDescriptor:d offset:layout.align] && ![heap usedSize]);
    M image = [heap newTextureWithDescriptor:d offset:0];
    CHECK(image && [image bufferBytesPerRow]*4*600 <= layout.size && [heap usedSize] == layout.size);

    M empty = [device newHeapWithDescriptor:desc];
    CHECK(empty);
    d = volumeDescriptor(format,(Extent){4,4,4});
    d.usage = 4;
    CHECK(![empty newTextureWithDescriptor:d offset:0] && ![empty usedSize]);
    d.usage = 3;
    d.storageMode = 2;
    CHECK(![empty newTextureWithDescriptor:d offset:0] && ![empty usedSize]);
    // A height of three requires hidden plane padding on this Lavapipe.
    // Other implementations may expose a directly usable tight plane.
    d = volumeDescriptor(format,(Extent){4,3,2});
    M odd = [empty newTextureWithDescriptor:d offset:0];
    CHECK(odd || ![empty usedSize]);
    printf("PASS 3D placement bounds format=%u row=%lu size=%lu odd_height=%d\n",
           format,(unsigned long)[image bufferBytesPerRow],(unsigned long)layout.size,odd != nil);
    return 0;
}

static int volumeCases(M device, M queue, M lib) {
    NSError *error = nil;
    M edit = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"editVolume"] error:&error];
    M probe = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"probeVolume"] error:&error];
    M config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setMinFilter:1];
    [config setMagFilter:1];
    M sampler = [device newSamplerStateWithDescriptor:config];
    CHECK(edit && probe && sampler);
    CHECK(!reuseVolume(device,RGBA16F,"RGBA16Float"));
    CHECK(!reuseVolume(device,RGBA32F,"RGBA32Float"));
    CHECK(!placementBounds(device,RGBA16F));
    CHECK(!placementBounds(device,RGBA32F));
    const Extent sizes[] = {{4,4,4},{5,4,3}};
    for (unsigned i = 0; i < 2; i++) {
        CHECK(!placedVolume(device,queue,edit,probe,sampler,RGBA16F,"RGBA16Float",sizes[i]));
        CHECK(!placedVolume(device,queue,edit,probe,sampler,RGBA32F,"RGBA32Float",sizes[i]));
    }
    return 0;
}

// The destination texel center maps to a non-integer position in the
// preceding level. Compute all eight weights independently of the GPU.
typedef float Channels[4];
static double filtered(const Channels *data, Extent size, const double uv[3], unsigned c) {
    const unsigned axis[] = {size.width,size.height,size.depth};
    unsigned lo[3], hi[3];
    double t[3];
    for (unsigned a = 0; a < 3; a++) {
        double p = uv[a]*axis[a]-0.5;
        if (p < 0) p = 0;
        if (p > axis[a]-1) p = axis[a]-1;
        lo[a] = (unsigned)p;
        hi[a] = lo[a]+1 < axis[a] ? lo[a]+1 : lo[a];
        t[a] = p-lo[a];
    }
    double sum = 0;
    for (unsigned corner = 0; corner < 8; corner++) {
        unsigned index = 0;
        double weight = 1;
        for (int a = 2; a >= 0; a--) {
            BOOL upper = (corner >> a) & 1;
            index = axis[a]*index + (upper ? hi[a] : lo[a]);
            weight *= upper ? t[a] : 1-t[a];
        }
        sum += weight*data[index][c];
    }
    return sum;
}

static int oddMips(M device, M queue, M library, unsigned format, const char *name) {
    const Extent sizes[] = {{5,3,7},{2,1,3},{1,1,1}};
    Channels reference[112];
    Channels *levels[] = {reference,reference+105,reference+111};
    // Nonlinear channels distinguish the center sample of three rows
    // from a box average and from blindly discarding the last row.
    for (int z = 0; z < 7; z++) for (int y = 0; y < 3; y++) for (int x = 0; x < 5; x++) {
        unsigned i = x+5*y+15*z;
        reference[i][0] = (x*x + 3*y - 7)/16.0f;
        reference[i][1] = (y*y - 2*z)/8.0f;
        reference[i][2] = (z*z + 3*x)/32.0f;
        reference[i][3] = (x + 2*y - 3*z + 17)/32.0f;
    }
    for (unsigned m = 1; m < 3; m++) {
        Extent s = sizes[m];
        for (unsigned z = 0; z < s.depth; z++) for (unsigned x = 0; x < s.width; x++) {
            double uv[] = {(x+0.5)/s.width,0.5,(z+0.5)/s.depth};
            for (unsigned c = 0; c < 4; c++) {
                double v = filtered(levels[m-1],sizes[m-1],uv,c);
                // Quantize every intermediate level before downsampling it.
                levels[m][x+s.width*z][c] = format == RGBA16F ? (float)(_Float16)v : (float)v;
            }
        }
    }

    MTLTextureDescriptor *d = volumeDescriptor(format,sizes[0]);
    d.usage = 1;
    d.mipmapLevelCount = 3;
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.storageMode = 0;
    desc.size = [device heapTextureSizeAndAlignWithDescriptor:d].size;
    M heap = [device newHeapWithDescriptor:desc], image = [heap newTextureWithDescriptor:d];
    CHECK(image && [image mipmapLevelCount] == 3 && [heap usedSize] == desc.size);
    enum { Row = 112, Plane = 4*Row, Pad = 16, Points = 9, Samples = Points*5 };
    uint8_t input[7*Plane], output[Pad+7*Plane+Pad];
    unsigned bytes = stride(format);
    memset(input,0x55,sizeof input);
    for (unsigned i = 0; i < 105; i++) {
        float *p = reference[i];
        pack(input + (i/15)*Plane + (i/5%3)*Row + (i%5)*bytes,format,(Pixel){p[0],p[1],p[2],p[3]});
    }
    [image replaceRegion:(Box){0,0,0,sizes[0]} mipmapLevel:0 slice:0 withBytes:input
             bytesPerRow:Row bytesPerImage:Plane];
    const Channels positions[Points] = {{0,0,0},{1,1,1},{0,1,1},{1,0,0},{.5,.5,.5},
        {.125,.625,.375},{.875,.25,.5},{.375,.75,.875},{.625,.5,.125}};
    M coords = [device newBufferWithLength:sizeof positions options:0];
    M result = [device newBufferWithLength:(Samples+2)*sizeof(Channels) options:0];
    CHECK([coords contents] && [result contents]);
    memcpy([coords contents],positions,sizeof positions);
    memset([result contents],0xa5,(Samples+2)*sizeof(Channels));
    M config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setMinFilter:1];
    [config setMagFilter:1];
    [config setMipFilter:2];
    M sampler = [device newSamplerStateWithDescriptor:config];
    NSError *error = nil;
    M pipeline = [device newComputePipelineStateWithFunction:[library newFunctionWithName:@"sampleOdd"] error:&error];
    CHECK(sampler && pipeline);
    M commands = [queue commandBuffer], enc = [commands blitCommandEncoder];
    [enc generateMipmapsForTexture:image];
    [enc endEncoding];
    enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:pipeline];
    [enc setTexture:image atIndex:0];
    [enc setSamplerState:sampler atIndex:0];
    [enc setBuffer:coords offset:0 atIndex:0];
    [enc setBuffer:result offset:sizeof(Channels) atIndex:1];
    [enc dispatchThreads:(Extent){Points,1,1} threadsPerThreadgroup:(Extent){3,1,1}];
    [enc endEncoding];
    CHECK(complete(commands));

    // Absolute error budget for this fixture's [-2, 2] channel range.
    // Allow half rounding at the generated levels and float filtering.
    const double blitTolerance = format == RGBA16F ? 0x1p-10 : 0x1p-19;
    const double sampleTolerance = blitTolerance + 0x1p-19;
    CHECK(!memcmp([coords contents],positions,sizeof positions));
    double maxBlit = 0, maxSample = 0;
    for (unsigned m = 0; m < 3; m++) {
        Extent s = sizes[m];
        memset(output,0x5a,sizeof output);
        [image getBytes:output+Pad bytesPerRow:Row bytesPerImage:Plane
             fromRegion:(Box){0,0,0,s} mipmapLevel:m slice:0];
        for (unsigned i = 0; i < sizeof output; i++) {
            unsigned off = i-Pad;
            if (i < Pad || off/Plane >= s.depth || (off%Plane)/Row >= s.height || off%Row >= s.width*bytes)
                CHECK(output[i] == 0x5a);
        }
        for (unsigned z = 0; z < s.depth; z++) for (unsigned y = 0; y < s.height; y++)
            for (unsigned x = 0; x < s.width; x++) {
                const uint8_t *raw = output+Pad+z*Plane+y*Row+x*bytes;
                Channels actual;
                if (format == RGBA16F) {
                    _Float16 half[4];
                    memcpy(half,raw,sizeof half);
                    for (unsigned c = 0; c < 4; c++) actual[c] = half[c];
                } else memcpy(actual,raw,sizeof actual);
                for (unsigned c = 0; c < 4; c++) {
                    double diff = __builtin_fabs(actual[c]-levels[m][x+s.width*(y+s.height*z)][c]);
                    CHECK(diff <= (m ? blitTolerance : 0));
                    if (diff > maxBlit) maxBlit = diff;
                }
            }
    }
    const Channels *samples = [result contents];
    for (unsigned i = 0; i < Points; i++) {
        double uv[] = {positions[i][0],positions[i][1],positions[i][2]};
        for (unsigned j = 0; j < 5; j++) for (unsigned c = 0; c < 4; c++) {
            unsigned a = j/2, b = (j+1)/2;
            double expected = 0.5*(filtered(levels[a],sizes[a],uv,c)+filtered(levels[b],sizes[b],uv,c));
            double diff = __builtin_fabs(samples[1+i*5+j][c]-expected);
            CHECK(diff <= sampleTolerance);
            if (diff > maxSample) maxSample = diff;
        }
    }
    for (unsigned i = 0; i < sizeof(Channels); i++) {
        CHECK(((uint8_t *)samples)[i] == 0xa5);
        CHECK(((uint8_t *)samples)[(Samples+1)*sizeof(Channels)+i] == 0xa5);
    }
    printf("PASS odd 3D mips %s 112 voxels, 45 samples, guards intact, max blit=%g sample=%g\n",
           name,maxBlit,maxSample);
    return 0;
}

// Compare every voxel, including the two levels surrounding the write.
static int partialBlits(M device, M queue, unsigned format, const char *name) {
    unsigned bytes = stride(format);
    const Extent srcSize = {7,5,6}, base = {12,10,8};
    MTLTextureDescriptor *d = volumeDescriptor(format,srcSize);
    d.usage = 1;
    M src = [device newTextureWithDescriptor:d];
    d = volumeDescriptor(format,base);
    d.usage = 1;
    d.mipmapLevelCount = 3;
    M dst = [device newTextureWithDescriptor:d];
    CHECK(src && dst && [dst mipmapLevelCount] == 3);

    enum { InOffset = 64, InRow = 128, InPlane = InRow*5, InSize = InOffset+3*InPlane+64,
           OutOffset = 96, OutRow = 160, OutPlane = OutRow*6, OutSize = OutOffset+3*OutPlane+64 };
    uint8_t input[InSize], expected[OutSize];
    memset(input,0x55,sizeof input);
    memset(expected,0xa5,sizeof expected);
    for (unsigned z = 0; z < 3; z++) for (unsigned y = 0; y < 3; y++)
        for (unsigned x = 0; x < 4; x++)
            pack(input+InOffset+z*InPlane+y*InRow+x*bytes,format,colorAt(x,y,z));
    M upload = [device newBufferWithLength:InSize options:0];
    M download = [device newBufferWithLength:OutSize options:0];
    CHECK([upload contents] && [download contents]);
    memcpy([upload contents],input,sizeof input);
    memcpy([download contents],expected,sizeof expected);

    // Every slice and level starts with a distinct pattern. The CPU
    // reference maps destination coordinates back to the original input.
    uint8_t reference[4][12*10*8*16], actual[12*10*8*16];
    const Extent shapes[] = {srcSize,base,{6,5,4},{3,2,2}};
    for (unsigned k = 0; k < 4; k++) {
        Extent s = shapes[k];
        unsigned row = s.width*bytes, plane = row*s.height;
        for (unsigned z = 0; z < s.depth; z++) for (unsigned y = 0; y < s.height; y++)
            for (unsigned x = 0; x < s.width; x++)
                pack(reference[k]+z*plane+y*row+x*bytes,format,
                     (Pixel){-8.0f-k,x/16.0f,y/16.0f,z/16.0f});
        M texture = k ? dst : src;
        [texture replaceRegion:(Box){0,0,0,s} mipmapLevel:k ? k-1 : 0 slice:0
                     withBytes:reference[k] bytesPerRow:row bytesPerImage:plane];
    }

    M commands = [queue commandBuffer], enc = [commands blitCommandEncoder];
    [enc copyFromBuffer:upload sourceOffset:InOffset sourceBytesPerRow:InRow sourceBytesPerImage:InPlane
             sourceSize:(Extent){4,3,3} toTexture:src destinationSlice:0 destinationLevel:0
      destinationOrigin:(Origin){1,1,2}];
    [enc copyFromTexture:src sourceSlice:0 sourceLevel:0 sourceOrigin:(Origin){2,2,3}
              sourceSize:(Extent){3,2,2} toTexture:dst destinationSlice:0 destinationLevel:1
       destinationOrigin:(Origin){2,2,1}];
    // Read a larger region than the copy, including unmodified neighbors.
    [enc copyFromTexture:dst sourceSlice:0 sourceLevel:1 sourceOrigin:(Origin){2,1,1}
              sourceSize:(Extent){4,3,3} toBuffer:download destinationOffset:OutOffset
  destinationBytesPerRow:OutRow destinationBytesPerImage:OutPlane];
    [enc endEncoding];
    CHECK(complete(commands));

    for (unsigned z = 0; z < 3; z++) for (unsigned y = 0; y < 3; y++)
        for (unsigned x = 0; x < 4; x++) {
            const uint8_t *voxel = input+InOffset+z*InPlane+y*InRow+x*bytes;
            memcpy(reference[0]+((z+2)*35+(y+1)*7+x+1)*bytes,voxel,bytes);
            if (x && y && z) memcpy(reference[2]+(z*30+(y+1)*6+x+1)*bytes,voxel,bytes);
        }
    for (unsigned z = 0; z < 3; z++) for (unsigned y = 0; y < 3; y++)
        memcpy(expected+OutOffset+z*OutPlane+y*OutRow,
               reference[2]+((z+1)*30+(y+1)*6+2)*bytes,4*bytes);
    CHECK(!memcmp([upload contents],input,sizeof input));
    CHECK(!memcmp([download contents],expected,sizeof expected));
    for (unsigned k = 0; k < 4; k++) {
        Extent s = shapes[k];
        unsigned row = s.width*bytes, plane = row*s.height;
        M texture = k ? dst : src;
        memset(actual,0xff,sizeof actual);
        [texture getBytes:actual bytesPerRow:row bytesPerImage:plane
               fromRegion:(Box){0,0,0,s} mipmapLevel:k ? k-1 : 0 slice:0];
        CHECK(!memcmp(actual,reference[k],s.depth*plane));
    }
    printf("PASS partial 3D blits %s 36 uploaded, 12 copied, 36 read from mip 1, neighbors and guards intact\n",name);
    return 0;
}

// Linear coordinates make the filtered 2x2x2 block centers exact even in half precision.
static Pixel viewColor(unsigned level, float x, float y, float z) {
    return (Pixel){4*level+x/16, y/16, -0.5f+z/8, 0.125f+(x+y+z)/64};
}

static int mipViews(M device, M queue, M lib, unsigned format, const char *name) {
    const Extent sizes[] = {{12,8,8},{6,4,4},{3,2,2},{1,1,1}};
    MTLTextureDescriptor *d = volumeDescriptor(format,sizes[0]);
    d.mipmapLevelCount = 4;
    d.usage |= 16;
    M parent = [device newTextureWithDescriptor:d];
    M view = [parent newTextureViewWithPixelFormat:format textureType:7
                          levels:NSMakeRange(1,2) slices:NSMakeRange(0,1)];
    CHECK(view && [view width] == 6 && [view height] == 4 && [view depth] == 4);
    CHECK([view mipmapLevelCount] == 2 && [view parentTexture] == parent && [view parentRelativeLevel] == 1);
    M child = [view newTextureViewWithPixelFormat:format textureType:7
                         levels:NSMakeRange(1,1) slices:NSMakeRange(0,1)];
    CHECK(child && [child width] == 3 && [child height] == 2 && [child depth] == 2);
    CHECK([child mipmapLevelCount] == 1 && [child parentTexture] == view &&
          [child parentRelativeLevel] == 1 && [child rootResource] == parent);
    CHECK(![view newTextureViewWithPixelFormat:format textureType:7
                        levels:NSMakeRange(2,1) slices:NSMakeRange(0,1)]);
    CHECK(![view newTextureViewWithPixelFormat:format textureType:7
                        levels:NSMakeRange(0,1) slices:NSMakeRange(1,1)]);

    NSError *error = nil;
    M edit = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"editVolume"] error:&error];
    CHECK(edit);
    M textures[] = {parent,view,child};
    unsigned bytes = stride(format);
    unsigned char expected[12*8*8*16], actual[sizeof expected];
    for (unsigned step = 0; step <= 3; step++) {
        if (step) {
            M commands = [queue commandBuffer];
            if (step <= 2) {
                M enc = [commands computeCommandEncoder];
                [enc setComputePipelineState:edit];
                [enc setTexture:textures[step] atIndex:0];
                [enc dispatchThreads:sizes[step] threadsPerThreadgroup:(Extent){2,2,2}];
                [enc endEncoding];
            } else {
                M blit = [commands blitCommandEncoder];
                [blit generateMipmapsForTexture:view];
                [blit endEncoding];
            }
            CHECK(complete(commands));
        }
        for (unsigned level = 0; level < 4; level++) {
            Extent s = sizes[level];
            unsigned row = s.width*bytes, plane = row*s.height;
            Box box = {0,0,0,s};
            for (unsigned z = 0; z < s.depth; z++) for (unsigned y = 0; y < s.height; y++)
                for (unsigned x = 0; x < s.width; x++) {
                    Pixel p = viewColor(level,x,y,z);
                    if (step == 3 && level == 2)
                        p = viewColor(1,2*x+0.5f,2*y+0.5f,2*z+0.5f);
                    if ((level == 1 || level == 2) && step >= level)
                        p = (Pixel){p.b,p.g,p.r,p.a};
                    pack(expected+z*plane+y*row+x*bytes,format,p);
                }
            if (!step) [parent replaceRegion:box mipmapLevel:level slice:0 withBytes:expected
                                   bytesPerRow:row bytesPerImage:plane];
            // Parent levels 1 and 2 are view levels 0 and 1. Only 2 is visible in the child.
            for (unsigned i = 0; i < 3; i++) {
                if (level < i || level-i >= [textures[i] mipmapLevelCount]) continue;
                memset(actual,0x55,sizeof actual);
                [textures[i] getBytes:actual bytesPerRow:row bytesPerImage:plane
                           fromRegion:box mipmapLevel:level-i slice:0];
                CHECK(!memcmp(actual,expected,plane*s.depth));
            }
        }
    }
    printf("PASS 3D mip views %s parent=0..3 view=1..2 child=2 compute=2 blit=1\n",name);
    return 0;
}

static M sliceView(M texture, unsigned type, unsigned mip, unsigned levels,
                   NSUInteger first, NSUInteger count) {
    return [texture newTextureViewWithPixelFormat:RGBA32F textureType:type
                    levels:NSMakeRange(mip,levels) slices:NSMakeRange(first,count)];
}

// Project raw direction vectors onto a cube face independently of the shader.
// Signed entries select the right and down axes in +X,-X,+Y,-Y,+Z,-Z order.
static unsigned projectFace(const float d[3], double uv[3]) {
    const int axes[6][2] = {{-3,-2},{3,-2},{1,3},{1,-3},{1,-2},{-1,-2}};
    unsigned major = 0;
    for (unsigned i = 1; i < 3; i++)
        if (__builtin_fabsf(d[i]) > __builtin_fabsf(d[major])) major = i;
    unsigned face = 2*major + (d[major] < 0);
    for (unsigned i = 0; i < 2; i++) {
        int a = axes[face][i];
        double v = a > 0 ? d[a-1] : -d[-a-1];
        uv[i] = 0.5 + 0.5*v/__builtin_fabsf(d[major]);
    }
    uv[2] = 0.5;
    return face;
}

static int cubeOrientation(M device, M queue, M lib) {
    // All denominators are powers of two. Neither a nearest tie nor a
    // bilinear footprint crossing a face boundary is part of this test.
    const float directions[][3] = {
        {16,3,-9},{16,-7,5},{16,9,1}, {-16,-5,9},{-16,7,-1},{-16,-3,-7},
        {5,16,-7},{-9,16,3},{1,16,9}, {-3,-16,9},{7,-16,-5},{-9,-16,-1},
        {-7,5,16},{9,-3,16},{1,9,16}, {3,-9,-16},{-5,7,-16},{9,1,-16}
    };
    enum { Rays = sizeof directions / sizeof directions[0], Samples = 2*Rays };
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:RGBA32F
                                   width:16 height:16 mipmapped:YES];
    d.textureType = 5;
    d.mipmapLevelCount = 3;
    d.usage = 1|16;
    M parent = [device newTextureWithDescriptor:d], view = sliceView(parent,5,1,2,0,6);
    CHECK(view && [view width] == 8 && [view mipmapLevelCount] == 2);
    Channels data[2][6][64];
    for (unsigned m = 0; m < 2; m++) for (unsigned f = 0; f < 6; f++) {
        unsigned side = 8 >> m;
        for (unsigned y = 0; y < side; y++) for (unsigned x = 0; x < side; x++) {
            Channels mark = {f+0.25f, m+0.125f, (x+11*y)/128.0f, (3*x*x+5*y+x*y)/256.0f};
            memcpy(data[m][f][y*side+x],mark,sizeof mark);
        }
        [parent replaceRegion:(Box){0,0,0,{side,side,1}} mipmapLevel:m+1 slice:f
                     withBytes:data[m][f] bytesPerRow:side*sizeof(Channels) bytesPerImage:side*side*sizeof(Channels)];
    }
    Channels rays[Samples];
    for (unsigned i = 0; i < Samples; i++) {
        memcpy(rays[i],directions[i%Rays],sizeof directions[0]);
        rays[i][3] = i/Rays;
    }
    NSError *error = nil;
    M pipe = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"rayCube"] error:&error];
    M input = [device newBufferWithLength:sizeof rays options:0];
    M output = [device newBufferWithLength:(Samples+2)*sizeof(Channels) options:0];
    Channels *out = [output contents];
    CHECK(pipe && [input contents] && out);
    memcpy([input contents],rays,sizeof rays);
    for (unsigned linear = 0; linear <= 1; linear++) {
        M config = [NSClassFromString(@"MTLSamplerDescriptor") new];
        [config setMinFilter:linear];
        [config setMagFilter:linear];
        [config setMipFilter:1];
        M sampler = [device newSamplerStateWithDescriptor:config];
        CHECK(sampler);
        memset(out,0x55,(Samples+2)*sizeof(Channels));
        M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
        [enc setComputePipelineState:pipe];
        [enc setTexture:view atIndex:0];
        [enc setSamplerState:sampler atIndex:0];
        [enc setBuffer:input offset:0 atIndex:0];
        [enc setBuffer:output offset:sizeof(Channels) atIndex:1];
        [enc dispatchThreads:(Extent){Samples,1,1} threadsPerThreadgroup:(Extent){6,1,1}];
        [enc endEncoding];
        CHECK(complete(commands));
        Channels guard;
        memset(guard,0x55,sizeof guard);
        CHECK(!memcmp(out[0],guard,sizeof guard) && !memcmp(out[Samples+1],guard,sizeof guard));
        CHECK(!memcmp([input contents],rays,sizeof rays));
        for (unsigned i = 0; i < Samples; i++) {
            double uv[3];
            unsigned f = projectFace(rays[i],uv), m = i/Rays, side = 8 >> m;
            CHECK(f == (i%Rays)/3);
            for (unsigned a = 0; a < 2; a++)
                CHECK(uv[a]*side > 0.5 && uv[a]*side < side-0.5);
            unsigned nearest = (unsigned)(uv[1]*side)*side + (unsigned)(uv[0]*side);
            for (unsigned c = 0; c < 4; c++) {
                double wanted = linear ? filtered(data[m][f],(Extent){side,side,1},uv,c)
                                       : data[m][f][nearest][c];
                if (out[i+1][c] != wanted) {
                    fprintf(stderr,"FAIL cube face=%u mip=%u ray=%u linear=%u c=%u actual=%g expected=%g\n",
                            f,m,i,linear,c,out[i+1][c],wanted);
                    return 1;
                }
            }
        }
    }
    printf("PASS cube orientation 6 faces, 2 levels, 36 nearest and 36 linear samples, guards intact\n");
    return 0;
}

// The first blit copies a 2x2 patch from layer 2, mip 2 to layer 3, mip 3.
// Subsequent mip generation filters the linear pattern from mip 1.
static Pixel sliceColor(unsigned step, unsigned layer, unsigned mip, float x, float y) {
    if (step == 1 && layer == 3 && mip == 3) {
        layer = 2;
        mip = 2;
        x += 1;
        y += 1;
    } else if (step >= 2 && mip >= 2 && mip <= 3 && (step == 3 || (layer >= 1 && layer <= 4))) {
        float factor = 1u << (mip-1);
        x = (x+0.5f)*factor-0.5f;
        y = (y+0.5f)*factor-0.5f;
        mip = 1;
    }
    return (Pixel){layer+0.25f, mip+0.125f, x/16, y/32};
}

static int sliceViews(M device, M queue, M lib, BOOL cube) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:RGBA32F
                                   width:16 height:16 mipmapped:YES];
    d.textureType = cube ? 5 : 3;
    d.arrayLength = cube ? 1 : 6;
    d.mipmapLevelCount = 5;
    d.usage = 1|16;
    M parent = [device newTextureWithDescriptor:d];
    M faces = cube ? sliceView(parent,5,1,3,0,6) : nil;
    M outer = sliceView(parent,3,1,3,1,4), child = sliceView(outer,3,1,2,1,2);
    CHECK(parent && [parent mipmapLevelCount] == 5 && [parent arrayLength] == (cube ? 1 : 6));
    CHECK(outer && [outer width] == 8 && [outer height] == 8 && [outer arrayLength] == 4 &&
          [outer mipmapLevelCount] == 3 && [outer parentRelativeSlice] == 1);
    CHECK(child && [child width] == 4 && [child height] == 4 && [child arrayLength] == 2 &&
          [child mipmapLevelCount] == 2 && [child parentRelativeSlice] == 1 &&
          [child parentRelativeLevel] == 1 && [child parentTexture] == outer && [child rootResource] == parent);
    M single = sliceView(child,2,1,1,1,1);
    CHECK(single && [single width] == 2 && [single height] == 2 && [single arrayLength] == 1 &&
          [single mipmapLevelCount] == 1 && [single parentRelativeSlice] == 1 &&
          [single parentRelativeLevel] == 1 && [single rootResource] == parent);
    CHECK(!sliceView(child,2,0,1,0,2));
    CHECK(!sliceView(outer,3,2,2,0,1) && !sliceView(outer,3,1,1,3,2));
    if (cube) {
        CHECK(faces && [faces width] == 8 && [faces height] == 8 && [faces arrayLength] == 1 &&
              [faces mipmapLevelCount] == 3);
        CHECK(!sliceView(parent,5,1,1,0,7) && !sliceView(parent,5,1,1,0,5));
    }
    CHECK(!sliceView(parent,3,0,1,1ULL<<32,1));

    M config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setMinFilter:1];
    [config setMagFilter:1];
    [config setMipFilter:2];
    M sampler = [device newSamplerStateWithDescriptor:config];
    NSError *error = nil;
    M arrayPipe = [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"readSlices"] error:&error];
    M cubePipe = cube ? [device newComputePipelineStateWithFunction:[lib newFunctionWithName:@"readFaces"] error:&error] : nil;
    if (cube && !cubePipe) fprintf(stderr,"Cube pipeline %s\n",error.localizedDescription.UTF8String);
    CHECK(sampler && arrayPipe && (!cube || cubePipe));
    M views[] = {outer,child,faces};
    unsigned layers[] = {4,2,6}, first[] = {1,2,0}, mip[] = {1,2,1}, levels[] = {3,2,3};
    M result = [device newBufferWithLength:20*sizeof(Pixel) options:0];
    Pixel *out = [result contents], pattern[256], actual[256];
    CHECK(out);
    for (unsigned step = 0; step <= (cube ? 3 : 2); step++) {
        if (step) {
            M commands = [queue commandBuffer], blit = [commands blitCommandEncoder];
            if (step == 1)
                [blit copyFromTexture:outer sourceSlice:1 sourceLevel:1 sourceOrigin:(Origin){1,1,0}
                     sourceSize:(Extent){2,2,1} toTexture:child destinationSlice:1 destinationLevel:1
                     destinationOrigin:(Origin){0,0,0}];
            else [blit generateMipmapsForTexture:step == 2 ? outer : faces];
            [blit endEncoding];
            CHECK(complete(commands));
        }
        for (unsigned l = 0; l < 6; l++) for (unsigned m = 0; m < 5; m++) {
            unsigned side = 16 >> m, row = side*sizeof(Pixel);
            Box region = {0,0,0,{side,side,1}};
            for (unsigned y = 0; y < side; y++) for (unsigned x = 0; x < side; x++)
                pattern[y*side+x] = sliceColor(step,l,m,x,y);
            if (!step) [parent replaceRegion:region mipmapLevel:m slice:l withBytes:pattern
                                   bytesPerRow:row bytesPerImage:side*row];
            memset(actual,0x55,sizeof actual);
            [parent getBytes:actual bytesPerRow:row bytesPerImage:side*row fromRegion:region mipmapLevel:m slice:l];
            CHECK(!memcmp(actual,pattern,side*row));
            if (l == 3 && m == 3) {
                memset(actual,0x55,sizeof actual);
                [single getBytes:actual bytesPerRow:row fromRegion:region mipmapLevel:0];
                CHECK(!memcmp(actual,pattern,side*row));
            }
        }
        for (unsigned v = 0; v < (cube ? 3 : 2); v++) {
            memset(out,0x55,20*sizeof(Pixel));
            M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
            [enc setComputePipelineState:v == 2 ? cubePipe : arrayPipe];
            [enc setTexture:views[v] atIndex:0];
            [enc setSamplerState:sampler atIndex:0];
            [enc setBuffer:result offset:sizeof(Pixel) atIndex:0];
            [enc dispatchThreads:(Extent){layers[v],levels[v],1} threadsPerThreadgroup:(Extent){2,1,1}];
            [enc endEncoding];
            CHECK(complete(commands));
            Pixel expected[20];
            memset(expected,0x55,sizeof expected);
            for (unsigned l = 0; l < layers[v]; l++) for (unsigned m = 0; m < levels[v]; m++) {
                float center = ((16 >> (mip[v]+m))-1)*0.5f;
                expected[1+m*6+l] = sliceColor(step,first[v]+l,mip[v]+m,center,center);
            }
            CHECK(!memcmp(out,expected,sizeof expected));
        }
    }
    printf("PASS %s mip views 6 slices, 5 levels, nested blit, sampling and mip guards\n",
           cube ? "cube" : "2D array");
    return 0;
}

static int cube(M device, M queue, M library, unsigned format, const char *name) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                  width:4 height:4 mipmapped:NO];
    d.textureType = 7; // MTLTextureType3D
    d.depth = 4;
    d.usage = 1;
    M src = [device newTextureWithDescriptor:d];
    d.mipmapLevelCount = 3;
    d.usage = 3;
    HeapSize layout = [device heapTextureSizeAndAlignWithDescriptor:d];
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.storageMode = 0;
    desc.size = layout.size;
    M heap = [device newHeapWithDescriptor:desc];
    M dst = [heap newTextureWithDescriptor:d];
    CHECK(src && dst && [dst mipmapLevelCount] == 3 && [heap usedSize] == layout.size);

    const unsigned bytes = stride(format), row = 5*bytes, plane = 5*row;
    uint8_t input[4*5*5*16], output[sizeof input], expected[sizeof input];
    memset(input,0x55,sizeof input);
    for (unsigned z = 0; z < 4; z++) for (unsigned y = 0; y < 4; y++) for (unsigned x = 0; x < 4; x++) {
        Pixel p = colorAt(x,y,z);
        pack(input + z*plane + y*row + x*bytes,format,(Pixel){p.b,p.g,p.r,p.a});
    }
    [src replaceRegion:(Box){0,0,0,{4,4,4}} mipmapLevel:0 slice:0
             withBytes:input bytesPerRow:row bytesPerImage:plane];

    NSError *error = nil;
    M convert = [device newComputePipelineStateWithFunction:[library newFunctionWithName:@"convertCube"] error:&error];
    M sample = [device newComputePipelineStateWithFunction:[library newFunctionWithName:@"sampleCube"] error:&error];
    M config = [NSClassFromString(@"MTLSamplerDescriptor") new];
    [config setMipFilter:1];
    [config setMinFilter:1];
    [config setMagFilter:1];
    M sampler = [device newSamplerStateWithDescriptor:config];
    M result = [device newBufferWithLength:37*sizeof(Pixel) options:0];
    CHECK(convert && sample && sampler && [result contents]);
    memset([result contents],0xff,37*sizeof(Pixel));
    M commands = [queue commandBuffer], enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:convert];
    [enc setTexture:src atIndex:0];
    [enc setTexture:dst atIndex:1];
    [enc dispatchThreads:(Extent){4,4,4} threadsPerThreadgroup:(Extent){2,2,2}];
    [enc endEncoding];
    enc = [commands blitCommandEncoder];
    [enc generateMipmapsForTexture:dst];
    [enc endEncoding];
    enc = [commands computeCommandEncoder];
    [enc setComputePipelineState:sample];
    [enc setTexture:dst atIndex:0];
    [enc setSamplerState:sampler atIndex:0];
    [enc setBuffer:result offset:0 atIndex:0];
    [enc dispatchThreads:(Extent){3,3,3} threadsPerThreadgroup:(Extent){3,1,1}];
    [enc endEncoding];
    CHECK(complete(commands));

    for (unsigned level = 0; level < 3; level++) {
        unsigned side = 4 >> level, step = 1 << level;
        float center = (step-1)*0.5f;
        memset(output,0x5a,sizeof output);
        memset(expected,0x5a,sizeof expected);
        [dst getBytes:output bytesPerRow:row bytesPerImage:plane
           fromRegion:(Box){0,0,0,{side,side,side}} mipmapLevel:level slice:0];
        for (unsigned z = 0; z < side; z++) for (unsigned y = 0; y < side; y++)
            for (unsigned x = 0; x < side; x++)
                pack(expected + z*plane + y*row + x*bytes,format,
                     colorAt(x*step+center, y*step+center, z*step+center));
        // Include padding between rows and planes in the comparison.
        if (memcmp(output,expected,sizeof output)) {
            fprintf(stderr, "%s cube mismatch at level %u\n",name,level);
            return 1;
        }
    }
    const Pixel *samples = [result contents];
    for (unsigned z = 0; z < 3; z++) for (unsigned y = 0; y < 3; y++) for (unsigned x = 0; x < 3; x++) {
        Pixel p = colorAt(x+0.5f,y+0.5f,z+0.5f);
        CHECK(!memcmp(samples + x + 3*y + 9*z,&p,sizeof p));
    }
    for (unsigned i = 0; i < 8; ++i) {
        Pixel p = colorAt(0.5f + 2*(i&1),0.5f + (i&2),0.5f + (i>>2)*2);
        CHECK(!memcmp(samples+27+i,&p,sizeof p));
    }
    Pixel center = colorAt(1.5f,1.5f,1.5f);
    CHECK(!memcmp(samples+35,&center,sizeof center));
    for (unsigned i = 36*4; i < 37*4; i++) CHECK(((uint32_t *)samples)[i] == UINT32_MAX);
    printf("PASS 3D LUT %s 27 trilinear and 9 explicit mip samples, 73 voxels across 3 mip levels with padding\n",name);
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
        status |= placement(device,queue,adjust,RGBA16F,"RGBA16Float");
        status |= placement(device,queue,adjust,RGBA32F,"RGBA32Float");
        status |= volumeCases(device,queue,lib);
        status |= cube(device,queue,lib,RGBA16F,"RGBA16Float");
        status |= cube(device,queue,lib,RGBA32F,"RGBA32Float");
        status |= oddMips(device,queue,lib,RGBA16F,"RGBA16Float");
        status |= oddMips(device,queue,lib,RGBA32F,"RGBA32Float");
        status |= partialBlits(device,queue,RGBA16F,"RGBA16Float");
        status |= partialBlits(device,queue,RGBA32F,"RGBA32Float");
        status |= mipViews(device,queue,lib,RGBA16F,"RGBA16Float");
        status |= mipViews(device,queue,lib,RGBA32F,"RGBA32Float");
        status |= sliceViews(device,queue,lib,NO);
        status |= sliceViews(device,queue,lib,YES);
        status |= cubeOrientation(device,queue,lib);
        status |= render(device, queue, lib, 1);
        status |= render(device, queue, lib, 4);
        return status;
    }
}
