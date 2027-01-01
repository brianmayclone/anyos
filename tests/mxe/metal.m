// Metal as a program uses it: metal LIBRARY. The shaders are in metal/shaders.ll.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
typedef struct { NSUInteger w, h, d; } Extent; typedef struct { NSUInteger x, y, z; Extent size; } Box; typedef struct { double r, g, b, a; } Clear;
extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (id)newHeapWithDescriptor:(id)d; - (NSUInteger)usedSize; - (id)heap; - (id)newSharedEvent; - (uint64_t)signaledValue; - (void)setSignaledValue:(uint64_t)v; - (void)encodeWaitForEvent:(id)e value:(uint64_t)v; - (void)encodeSignalEvent:(id)e value:(uint64_t)v; - (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)t; - (void)notifyListener:(id)l atValue:(uint64_t)v block:(void (^)(id, uint64_t))b;
- (id)newBufferWithBytesNoCopy:(void *)p length:(NSUInteger)n options:(NSUInteger)o deallocator:(void (^)(void *, NSUInteger))f; - (id)name; - (NSUInteger)index; - (NSUInteger)type; - (BOOL)supportsFamily:(NSInteger)f; - (id)newCommandQueue; - (id)commandBuffer; - (void)commit; - (void)waitUntilCompleted; - (void)addCompletedHandler:(void (^)(id))h; - (id)error; - (NSUInteger)status;
- (id)newFunctionWithName:(NSString *)n constantValues:(id)c error:(NSError **)e; - (NSDictionary *)functionConstantsDictionary; - (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e; - (id)newLibraryWithURL:(NSURL *)u error:(NSError **)e; - (id)newLibraryWithData:(id)d error:(NSError **)e; - (id)newFunctionWithName:(NSString *)n; - (id)functionNames; - (NSUInteger)functionType;
- (id)newRenderPipelineStateWithDescriptor:(id)d error:(NSError **)e; - (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o; - (id)newBufferWithBytes:(const void *)p length:(NSUInteger)n options:(NSUInteger)o; - (void *)contents; - (NSUInteger)length;
- (NSUInteger)minimumLinearTextureAlignmentForPixelFormat:(NSUInteger)f; - (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)o bytesPerRow:(NSUInteger)r; - (NSUInteger)bufferOffset; - (NSUInteger)bufferBytesPerRow; - (id)buffer;
- (id)newTextureWithDescriptor:(id)d; - (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l; - (void)replaceRegion:(Box)g mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)r; - (id)newSamplerStateWithDescriptor:(id)d;
- (id)renderCommandEncoderWithDescriptor:(id)d; - (id)computeCommandEncoder; - (id)blitCommandEncoder; - (void)endEncoding; - (void)setRenderPipelineState:(id)p; - (void)setComputePipelineState:(id)p;
- (void)setVertexBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i; - (void)setVertexBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i; - (void)setFragmentBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i; - (void)setFragmentBytes:(const void *)b length:(NSUInteger)n atIndex:(NSUInteger)i; - (void)setFragmentTexture:(id)t atIndex:(NSUInteger)i; - (void)setFragmentSamplerState:(id)s atIndex:(NSUInteger)i; - (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n; - (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t indexBuffer:(id)b indexBufferOffset:(NSUInteger)o;
- (void)setBytes:(const void *)b length:(NSUInteger)n atIndex:(NSUInteger)i; - (void)setSamplerState:(id)s atIndex:(NSUInteger)i; - (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i; - (void)setTexture:(id)t atIndex:(NSUInteger)i; - (void)setThreadgroupMemoryLength:(NSUInteger)n atIndex:(NSUInteger)i; - (void)dispatchThreadgroups:(Extent)n threadsPerThreadgroup:(Extent)g; - (void)copyFromBuffer:(id)a sourceOffset:(NSUInteger)o toBuffer:(id)b destinationOffset:(NSUInteger)p size:(NSUInteger)n;
@end
@interface MTLFunctionConstantValues : NSObject
- (void)setConstantValue:(const void *)p type:(NSUInteger)t atIndex:(NSUInteger)i; - (void)setConstantValue:(const void *)p type:(NSUInteger)t withName:(NSString *)n;
@end
@interface MTLHeapDescriptor : NSObject
@property NSUInteger size;
@end
@interface MTLSharedEventListener : NSObject
@end
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m; @property NSUInteger usage, mipmapLevelCount, textureType, sampleCount, storageMode;
@end
@interface MTLRenderPassAttachmentDescriptor : NSObject
@property (strong) id texture; @property NSUInteger loadAction, storeAction; @property Clear clearColor;
@end
@interface MTLRenderPassDescriptor : NSObject <NSCopying>
+ (id)renderPassDescriptor; @property (readonly) NSArray *colorAttachments;
@end
@interface MTLRenderPipelineColorAttachmentDescriptor : NSObject
@property NSUInteger pixelFormat, writeMask;
@end
@interface MTLRenderPipelineDescriptor : NSObject <NSCopying>
@property (strong) id vertexFunction, fragmentFunction; @property (readonly) NSArray *colorAttachments; @property (copy) NSString *label;
@end
@interface MTLSamplerDescriptor : NSObject
@property NSUInteger compareFunction;
@property NSUInteger magFilter;
@end
// Many programs bring their shaders as text and have them compiled when they run.
static NSString *const text = @R"(
#include <metal_stdlib>
using namespace metal;
struct Uniforms { float4x4 turn; float4 tint; };
struct Out { float4 at [[position]]; float2 uv; };
constant float2 corners[4] = {{-1, -1}, {-1, 1}, {1, -1}, {1, 1}};
vertex Out corner(uint n [[vertex_id]], constant Uniforms &u [[buffer(0)]]) {
  Out o; o.at = u.turn * float4(corners[n], 0, 1); o.uv = corners[n] * .5 + .5; return o;
}
fragment half4 tinted(Out in [[stage_in]], constant Uniforms &u [[buffer(0)]]) {
  return half4(in.uv.x < .5 ? u.tint : float4(1) - u.tint);
}
kernel void squares(device uint *out [[buffer(0)]], constant uint &more [[buffer(1)]], uint i [[thread_position_in_grid]]) {
  out[i] = i * i + more;
}
constant bool twice [[function_constant(0)]];
constant uint2 plus [[function_constant(4)]];
constant uint sum = is_function_constant_defined(plus) ? plus.x + plus.y : 1;
kernel void chosen(device uint *out [[buffer(0)]], constant uint *extra [[buffer(1), function_constant(twice)]], uint i [[thread_position_in_grid]]) {
  out[i] = twice ? 2 * i + extra[0] : i + sum;
}
)";
static int bad, all; static void check(bool y, const char *what) { all++; if (!y) { bad++; printf("FAIL %s\n", what); } }
// metal --attribute: the location belongs to the link between the two stages.
typedef struct { uint32_t pixel, compute; uint64_t elapsed; } CardResult;
static void attribute(id<Metal> d, CardResult *result) {
  NSString *source = @R"(
#include <metal_stdlib>
using namespace metal;
struct Tile { float4 point [[position]]; float2 uv [[attribute(0)]]; };
vertex Tile tile(uint i [[vertex_id]]) {
  Tile t;
  t.point = float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1);
  t.uv = float2(i & 1 ? 1 : 0, i & 2 ? 0 : 1);
  return t;
}
fragment float4 paint(Tile t [[stage_in]]) {
  return float4(t.uv.x > .5f ? 1 : 0, t.uv.y > .5f ? 1 : 0, 0, 1);
}
)";
  NSError *error = nil;
  // Keep the driver probe usable on hosts predating the annotated stage link.
  if (result) source = [source stringByReplacingOccurrencesOfString:@"[[attribute(0)]]" withString:@""];
  id<Metal> library = [d newLibraryWithSource:source options:nil error:&error];
  check(library != nil, "attribute library");
  if (!library) { if (error) puts(error.localizedDescription.UTF8String); return; }
  MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new];
  p.vertexFunction = [library newFunctionWithName:@"tile"];
  p.fragmentFunction = [library newFunctionWithName:@"paint"];
  ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 70;
  id state = [d newRenderPipelineStateWithDescriptor:p error:&error];
  check(state != nil, "attribute pipeline");
  if (!state) { if (error) puts(error.localizedDescription.UTF8String); return; }
  MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:16 height:16 mipmapped:NO];
  desc.usage = 5;
  id<Metal> texture = [d newTextureWithDescriptor:desc], queue = [d newCommandQueue];
  check(texture && queue, "attribute resources");
  if (!texture || !queue) return;
  MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
  MTLRenderPassAttachmentDescriptor *a = pass.colorAttachments[0];
  a.texture = texture; a.loadAction = 2; a.storeAction = 1; a.clearColor = (Clear){0, 0, 1, 1};
  id<Metal> out = nil, more = nil;
  id kernel = nil;
  uint64_t start = 0;
  if (result) {
    id<Metal> math = [d newLibraryWithSource:text options:nil error:&error];
    id squares = [math newFunctionWithName:@"squares"];
    if (squares) kernel = [d newComputePipelineStateWithFunction:squares error:&error];
    check(kernel != nil, "squares pipeline");
    if (!kernel) { if (error) puts(error.localizedDescription.UTF8String); return; }
    uint32_t five = 5;
    more = [d newBufferWithBytes:&five length:sizeof five options:0];
    out = [d newBufferWithLength:32 * sizeof(uint32_t) options:0];
    check(more && out && [out contents], "squares buffers");
    if (bad) return;
    // Measure encoding, submission, completion and readback, not shader compilation.
    start = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
  }
  id<Metal> c = [queue commandBuffer], x = [c renderCommandEncoderWithDescriptor:pass];
  if (!x) { check(false, "render encoder"); return; }
  [x setRenderPipelineState:state]; [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x endEncoding];
  if (result) {
    x = [c computeCommandEncoder];
    if (!x) { check(false, "compute encoder"); return; }
    [x setComputePipelineState:kernel]; [x setBuffer:out offset:0 atIndex:0]; [x setBuffer:more offset:0 atIndex:1];
    [x dispatchThreadgroups:(Extent){8, 1, 1} threadsPerThreadgroup:(Extent){4, 1, 1}]; [x endEncoding];
  }
  [c commit]; [c waitUntilCompleted];
  check([c status] == 4 && ![c error], "attribute completion");
  if (bad) return;
  uint32_t pixels[16][16] = {0};
  [texture getBytes:pixels bytesPerRow:sizeof pixels[0] fromRegion:(Box){0, 0, 0, {16, 16, 1}} mipmapLevel:0];
  if (result) {
    const uint32_t *values = [out contents];
    if (!values) { check(false, "squares readback"); return; }
    result->pixel = pixels[3][12];
    result->compute = values[31];
    uint64_t end = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    check(start && end > start, "card clock");
    if (start && end > start) result->elapsed = (end - start) / 1000;
    for (uint32_t i = 0; i < 32; ++i) check(values[i] == i * i + 5, "card squares");
  }
  check(pixels[3][3] == 0xff000000 && pixels[3][12] == 0xff0000ff, "attribute upper row");
  check(pixels[12][3] == 0xff00ff00 && pixels[12][12] == 0xff00ffff, "attribute lower row");
}
// What programs for films use: numbers of 16 bits, numbers taken apart, the names of simd.h, sums of all threads.
static NSString *const films = @R"(
#include <metal_stdlib>
#include <simd/simd.h>
using namespace metal;
union Both { uint bits; float real; };
struct Place { vector_float2 at; vector_float4 all; };
struct Rows { float a, b, c, d; };
static void grow(device atomic_uint *sum, float by) { Both was, now; was.bits = atomic_load_explicit(sum, memory_order_relaxed); do { now.real = was.real + by; } while (!atomic_compare_exchange_weak_explicit(sum, &was.bits, now.bits, memory_order_relaxed, memory_order_relaxed)); }
kernel void media(device float *out [[buffer(0)]], constant Rows &m [[buffer(1)]], constant vector_float2 *p [[buffer(2)]], device atomic_uint *sum [[buffer(3)]], uint i [[thread_position_in_grid]]) {
  grow(sum, 0.5f); threadgroup_barrier(mem_flags::mem_device); if (i) return;
  float4 x = float4(m.a, m.b, m.c, m.d); half4 h = (half4)x; half2 g = (half2)x.xy; int4 n = (int4)(x * 2); out[0] = h.x + g.y; out[1] = n.w;
  bfloat b = (bfloat)m.d; thread bfloat *q = (thread bfloat *)&x; out[2] = b; out[3] = q[3];
  int e0, e1, e2; float4 f = float4(frexp(x.x, e0), frexp(-x.z, e1), frexp(0.0f, e2), 0); out[4] = f.x; out[5] = e0; out[6] = f.y; out[7] = e1; out[8] = e2; out[9] = ldexp(f.y, e1 + 1); int3 e3; out[10] = ldexp(frexp(x.xyz * 0x1p-120f, e3), e3 + 120).y;
  float4 k = select(select(0.0f, 1.0f - (x / 8.0f), (x < 4.0f) && (x > 1.0f)), 1.0f, x <= 1.0f); out[11] = k.x; out[12] = k.y; out[13] = k.w;
  float4x4 t = float4x4({m.a, m.b, m.c, m.d}, {m.b, 0, 0, 1}, {0, m.c, 1, 0}, {0, 0, 0, m.d}); out[14] = (t * vector_float4(1, 1, 1, 1)).x; out[15] = t[2][1]; Place l; l.at = p[1]; out[16] = l.at.y;
}
namespace parts { struct Given { float x; }; kernel void inside(device float *o [[buffer(0)]], constant Given &g [[buffer(1)]]) { o[0] = g.x; } }
)";
static void media(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:films options:nil error:&e]; check(l != nil, "text for films"); check([l newFunctionWithName:@"parts::inside"] != nil, "function in a namespace"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> k = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"media"] error:&e], c, x; check(k != nil, "kernel for films"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  float rows[] = {1, 2, 3, 6}, places[] = {7, 8, 9, 10}; id<Metal> b[] = {[d newBufferWithLength:256 options:0], [d newBufferWithBytes:rows length:16 options:0], [d newBufferWithBytes:places length:16 options:0], [d newBufferWithLength:4 options:0]};
  c = [queue commandBuffer]; x = [c computeCommandEncoder]; [x setComputePipelineState:k]; for (int i = 0; i < 4; i++) [x setBuffer:b[i] offset:0 atIndex:i]; [x dispatchThreadgroups:(Extent){64, 1, 1} threadsPerThreadgroup:(Extent){1, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const float *f = [b[0] contents], want[] = {3, 12, 6, 2, .5, 1, -.75, 2, 0, -6, 2, 1, .75, 0, 3, 3, 10}; for (int i = 0; i < 17; i++) { if (f[i] != want[i]) printf("value %d: %g, not %g\n", i, f[i], want[i]); check(f[i] == want[i], "value for films"); }
  check(*(float *)[b[3] contents] == 32, "sum of all threads");
}
// Textures, samplers and buffers that come together in a structure or an array.
static NSString *const bundled = @R"(
#include <metal_stdlib>
using namespace metal;
struct Sources { texture2d<float> a [[texture(0)]]; texture2d<float, access::write> out [[texture(3)]]; sampler s [[sampler(1)]]; constant float *gain [[buffer(2)]]; array<texture2d<float>, 2> more [[texture(1)]]; };
kernel void grouped(Sources in, uint2 at [[thread_position_in_grid]]) { in.out.write(in.a.read(at) * in.gain[0] + in.more[0].read(at) + in.more[1].sample(in.s, float2(.25)), at); }
kernel void listed(array<texture2d<float>, 3> all [[texture(0)]], texture2d<float, access::write> out [[texture(3)]], uint2 at [[thread_position_in_grid]]) { float4 v = 0; for (int i = 0; i < 3; i++) v += all[i].read(at); out.write(v, at); }
kernel void chosen(array<texture2d<float>, 3> all [[texture(0)]], texture2d<float, access::write> out [[texture(3)]], uint2 at [[thread_position_in_grid]]) { out.write(all[at.x + 1].read(at), at); }
)";
static void bundles(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:bundled options:nil error:&e]; check(l != nil, "text with bundles"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:125 width:2 height:2 mipmapped:NO]; t.usage = 3; id<Metal> x[4]; for (int i = 0; i < 4; i++) { float v[16]; for (int k = 0; k < 16; k++) v[k] = i + 1; x[i] = [d newTextureWithDescriptor:t]; [x[i] replaceRegion:(Box){0, 0, 0, {2, 2, 1}} mipmapLevel:0 withBytes:v bytesPerRow:32]; }
  float gain = 10; id<Metal> s = [d newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]]; NSString *names[] = {@"grouped", @"listed", @"chosen"}; float want[][2] = {{15, 15}, {6, 6}, {2, 3}};
  for (int n = 0; n < 3; n++) {
    id<Metal> k = [d newComputePipelineStateWithFunction:[l newFunctionWithName:names[n]] error:&e], c = [queue commandBuffer], y = [c computeCommandEncoder]; check(k != nil, "kernel with bundles"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; } [y setComputePipelineState:k];
    for (int i = 0; i < 4; i++) [y setTexture:x[i] atIndex:i]; [y setSamplerState:s atIndex:1]; [y setBytes:&gain length:4 atIndex:2]; [y dispatchThreadgroups:(Extent){2, 2, 1} threadsPerThreadgroup:(Extent){1, 1, 1}]; [y endEncoding]; [c commit]; [c waitUntilCompleted];
    float out[16] = {0}; [x[3] getBytes:out bytesPerRow:32 fromRegion:(Box){0, 0, 0, {2, 2, 1}} mipmapLevel:0]; if (out[0] != want[n][0] || out[15] != want[n][1]) printf("%g %g, not %g %g\n", out[0], out[15], want[n][0], want[n][1]); check(out[0] == want[n][0] && out[15] == want[n][1], "value from a bundle");
  }
}
// The parts of a picture of a film as textures.
extern int CVPixelBufferCreate(CFAllocatorRef, size_t, size_t, uint32_t, CFDictionaryRef, CFTypeRef *), CVMetalTextureCacheCreate(CFAllocatorRef, CFDictionaryRef, id, CFDictionaryRef, CFTypeRef *), CVMetalTextureCacheCreateTextureFromImage(CFAllocatorRef, CFTypeRef, CFTypeRef, CFDictionaryRef, NSUInteger, size_t, size_t, size_t, CFTypeRef *);
extern void *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef, size_t); extern size_t CVPixelBufferGetBytesPerRowOfPlane(CFTypeRef, size_t); extern id CVMetalTextureGetTexture(CFTypeRef); extern void CVMetalTextureCacheFlush(CFTypeRef, uint64_t); extern CFTypeID CVMetalTextureGetTypeID(void);
static NSString *const unpacks = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void unpack(texture2d<float> y [[texture(0)]], texture2d<float, access::sample> c [[texture(1)]], device float4 *out [[buffer(0)]], uint2 at [[thread_position_in_grid]]) { constexpr sampler s(coord::pixel, filter::nearest); out[at.y * 102 + at.x] = float4(y.read(at).x, c.sample(s, float2(at / 2) + .5f).xy, 1); }
)";
// Memory of a group and a buffer may have the same number.
static NSString *const shares = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void share(device uint *out [[buffer(0)]], constant uint &more [[buffer(1)]], threadgroup uint *a [[threadgroup(0)]], threadgroup uint *b [[threadgroup(1)]], uint at [[thread_position_in_grid]], uint own [[thread_index_in_threadgroup]]) {
  a[own] = at; b[own] = at * 10; threadgroup_barrier(mem_flags::mem_threadgroup); out[at] = a[7 - own] + b[7 - own] + more; }
)";
static void groups(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:shares options:nil error:&e] newFunctionWithName:@"share"] error:&e], out = [d newBufferWithLength:64 options:0]; check(k != nil, "kernel with memory of the group"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; uint32_t more = 1000; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setBytes:&more length:4 atIndex:1]; [x setThreadgroupMemoryLength:32 atIndex:0]; [x setThreadgroupMemoryLength:32 atIndex:1]; [x dispatchThreadgroups:(Extent){2, 1, 1} threadsPerThreadgroup:(Extent){8, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const uint32_t *n = [out contents]; check(n[0] == 1077 && n[7] == 1000 && n[8] == 1165, "buffers and memory of the group with the same numbers");
}
// The compiler shortens these with functions of its own, which have to be written out again.
static NSString *const shorts = @R"(
#include <metal_stdlib>
using namespace metal;
struct Out { float sign; uint words[12]; short small; ushort few; uint wide; };
kernel void shorten(device const float2 *f [[buffer(0)]], device const uint2 *n [[buffer(1)]], device Out *out [[buffer(2)]], uint i [[thread_position_in_grid]]) {
  float a = f[i].x; uint x = n[i].x, y = n[i].y; device Out &o = out[i]; o.sign = as_type<int>(a) < 0 ? -1.5f : 1.5f;
  o.words[0] = clz(x); o.words[1] = ctz(x); o.words[2] = popcount(x); o.words[3] = reverse_bits(x); o.words[4] = rotate(x, y); o.words[5] = x + y < x ? 0xffffffffu : x + y; o.words[6] = x > y ? x - y : 0;
  o.words[7] = uint(int(x) < int(y) ? -1 : int(x) > int(y)); o.words[8] = (x << 24) | ((x << 8) & 0xff0000) | ((x >> 8) & 0xff00) | (x >> 24); o.words[9] = isinf(f[i].y) || isnan(f[i].y); uint p = x * y; o.words[10] = x && p / x != y; ushort xs = ushort(x), ys = ushort(y), ps = ushort(xs * ys); o.words[11] = xs && ps / xs != ys;
  o.small = short(max(min(int(short(x)) + int(short(y)), 32767), -32768)); o.few = ushort(popcount(ushort(x)) * 256 + clz(ushort(x))); o.wide = uint(popcount(ulong(x) << 20 | y));
}
volatile constexpr constant uint nothing = 0u;
volatile constant uint steps[] = {3, 5, 8, 13};
kernel void careful(device uint *out [[buffer(0)]], uint i [[thread_position_in_grid]]) {
  uint n = 0; while (true) { if (nothing == 0u) { if (n == i) break; } n++; }
  out[i] = n + steps[i & 3] * 100 + steps[2] * 10000;
}
)";
static void careful(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:shorts options:nil error:&e] newFunctionWithName:@"careful"] error:&e], out = [d newBufferWithLength:16 options:0]; check(k != nil, "kernel with volatile constants"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){1, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const uint32_t *o = [out contents]; check(o[0] == 80300 && o[1] == 80501 && o[2] == 80802 && o[3] == 81303, "volatile constants");
}
static void shortened(id<Metal> d, id<Metal> queue) {
  typedef struct { float sign; uint32_t words[12]; int16_t small; uint16_t few; uint32_t wide; } Out;
  float f[][2] = {{-0.f, INFINITY}, {3, NAN}, {-7, 1}, {0, -INFINITY}, {1, 0}}; uint32_t n[][2] = {{0, 5}, {0x80000001u, 0x80000001u}, {0x12345678, 31}, {0xffffffff, 1}, {0x7fff, 0x7fff}};
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:shorts options:nil error:&e] newFunctionWithName:@"shorten"] error:&e], out = [d newBufferWithLength:sizeof(Out) * 5 options:0]; check(k != nil, "kernel that the compiler shortens"); careful(d, queue); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBytes:f length:sizeof f atIndex:0]; [x setBytes:n length:sizeof n atIndex:1]; [x setBuffer:out offset:0 atIndex:2]; [x dispatchThreadgroups:(Extent){5, 1, 1} threadsPerThreadgroup:(Extent){1, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const Out *o = [out contents]; for (int i = 0; i < 5; i++) {
    uint32_t a = n[i][0], b = n[i][1], turned = 0; for (int j = 0; j < 32; j++) turned |= (a >> j & 1) << (31 - j); int16_t half = (int16_t)a; int sum = half + (int16_t)b; uint16_t low = (uint16_t)a;
    uint32_t want[] = {a ? __builtin_clz(a) : 32, a ? __builtin_ctz(a) : 32, __builtin_popcount(a), turned, b % 32 ? a << b % 32 | a >> (32 - b % 32) : a, a + b < a ? ~0u : a + b, a > b ? a - b : 0, (uint32_t)((int32_t)a < (int32_t)b ? -1 : (int32_t)a > (int32_t)b), __builtin_bswap32(a), isinf(f[i][1]) || isnan(f[i][1]), (uint64_t)a * b >> 32 != 0, (uint32_t)low * (uint16_t)b >> 16 != 0};
    bool right = o[i].sign == (signbit(f[i][0]) ? -1.5f : 1.5f) && o[i].small == (sum > 32767 ? 32767 : sum < -32768 ? -32768 : sum) && o[i].few == __builtin_popcount(low) * 256 + (low ? __builtin_clz(low) - 16 : 16) && o[i].wide == __builtin_popcountll((uint64_t)a << 20 | b);
    for (int j = 0; j < 12; j++) if (o[i].words[j] != want[j]) { right = false; printf("row %d, word %d: %x, not %x\n", i, j, o[i].words[j], want[j]); }
    if (!right) printf("row %d: %g %d %d %d\n", i, o[i].sign, o[i].small, o[i].few, o[i].wide); check(right, "numbers of the shortened kernel");
  }
}
// Neighbours in the memory of the group: each thread writes its own bytes, and none may take away those of another.
static NSString *const neighbours = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void neighbour(device uint *wrong [[buffer(0)]], threadgroup uchar *a [[threadgroup(0)]], threadgroup ushort *b [[threadgroup(1)]], threadgroup packed_uchar3 *c [[threadgroup(2)]], uint own [[thread_index_in_threadgroup]], uint group [[threadgroup_position_in_grid]]) {
  uint bad = 0;
  for (uint n = 0; n < 8; n++) {
    a[own] = uchar(own * 7 + n + group); b[own] = ushort(own * 771 + n + group); c[own] = packed_uchar3(uchar(own + n), uchar(own * 3 + n), uchar(own * 5 + n)); threadgroup_barrier(mem_flags::mem_threadgroup);
    uint at = 255 - own; if (a[at] != uchar(at * 7 + n + group)) bad |= 1; if (b[at] != ushort(at * 771 + n + group)) bad |= 2; if (any(uchar3(c[at]) != uchar3(at + n, at * 3 + n, at * 5 + n))) bad |= 4; threadgroup_barrier(mem_flags::mem_threadgroup);
  }
  wrong[group * 256 + own] = bad;
}
)";
static void together(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:neighbours options:nil error:&e] newFunctionWithName:@"neighbour"] error:&e], out = [d newBufferWithLength:256 * 64 * 4 options:0]; check(k != nil, "kernel with bytes in the memory of the group"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; } memset([out contents], 255, 256 * 64 * 4);
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setThreadgroupMemoryLength:256 atIndex:0]; [x setThreadgroupMemoryLength:512 atIndex:1]; [x setThreadgroupMemoryLength:768 atIndex:2]; [x dispatchThreadgroups:(Extent){64, 1, 1} threadsPerThreadgroup:(Extent){256, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const uint32_t *w = [out contents]; int bad[3] = {0}; for (int i = 0; i < 256 * 64; i++) for (int j = 0; j < 3; j++) bad[j] += w[i] >> j & 1; if (bad[0] || bad[1] || bad[2]) printf("lost by threads: %d bytes, %d halves, %d triples\n", bad[0], bad[1], bad[2]); check(!bad[0] && !bad[1] && !bad[2], "threads that write neighbouring bytes of the group");
}
// Private buffers: the program does not see them, they begin empty, also those made again, and single bytes are quick.
static NSString *const single = @R"(
#include <metal_stdlib>
using namespace metal;
kernel void single(device uchar *out [[buffer(0)]], uint at [[thread_position_in_grid]]) { out[at] = uchar(out[at] + at * 7 + 1); }
)";
static void only_card(id<Metal> d, id<Metal> queue) {
  enum { N = 1 << 22, ODD = N + 3 };
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:single options:nil error:&e] newFunctionWithName:@"single"] error:&e], seen = [d newBufferWithLength:ODD options:0];
  bool hidden = true, empty = true, right = true; double took[2] = {0};
  for (int round = 0; round < 3; round++) @autoreleasepool {
    id<Metal> own = [d newBufferWithLength:ODD options:2 << 4]; hidden &= own != nil && [own contents] == NULL; memset([seen contents], 255, ODD);
    id<Metal> c = [queue commandBuffer], b = [c blitCommandEncoder]; [b copyFromBuffer:own sourceOffset:0 toBuffer:seen destinationOffset:0 size:ODD]; [b endEncoding]; [c commit]; [c waitUntilCompleted];
    const uint8_t *p = [seen contents]; for (int i = 0; i < ODD; i++) empty &= !p[i];
    c = [queue commandBuffer]; id<Metal> x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:own offset:0 atIndex:0]; [x dispatchThreadgroups:(Extent){1 << 16, 1, 1} threadsPerThreadgroup:(Extent){64, 1, 1}]; [x endEncoding];
    b = [c blitCommandEncoder]; [b copyFromBuffer:own sourceOffset:0 toBuffer:seen destinationOffset:0 size:ODD]; [b endEncoding]; [c commit]; [c waitUntilCompleted];
    for (int i = 0; i < ODD; i++) right &= p[i] == (i < N ? (uint8_t)(i * 7 + 1) : 0);
  }
  check(hidden, "a private buffer has no contents for the program"); check(empty, "a private buffer begins empty"); check(right, "single bytes in a private buffer");
  for (int kind = 0; kind < 2; kind++) @autoreleasepool {
    id<Metal> o = [d newBufferWithLength:N options:kind ? 2 << 4 : 0]; for (int i = 0; i < 4; i++) { id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:o offset:0 atIndex:0]; [x dispatchThreadgroups:(Extent){1 << 16, 1, 1} threadsPerThreadgroup:(Extent){64, 1, 1}]; [x endEncoding]; CFAbsoluteTime t = CFAbsoluteTimeGetCurrent(); [c commit]; [c waitUntilCompleted]; if (i) took[kind] += (CFAbsoluteTimeGetCurrent() - t) * 1000 / 3; }
  }
  printf("4 million single bytes: %.1f ms in memory for all, %.1f ms in private memory\n", took[0], took[1]);
  uint8_t some[5] = {1, 2, 3, 4, 5}; id<Metal> made = [d newBufferWithBytes:some length:5 options:2 << 4]; check(made && [made length] == 5, "a private buffer with bytes");
}
// Smaller functions of Metal, each with the answer it must give.
static NSString *const smalls = @R"(
#include <metal_stdlib>
using namespace metal;
#define IS(x) { if (!(x)) wrong[n / 32] |= 1u << n % 32; n++; }
kernel void small(device uint *wrong [[buffer(0)]], constant int &one [[buffer(1)]]) {
  uint n = 0; const float f = one; const int i = one; const uint u = uint(i);
  IS(clz(uchar(u)) == 7) IS(ctz(uchar(u * 8)) == 3) IS(ctz(ushort(u - 1)) == 16) IS(clz(short(-i)) == 0) IS(clz(ulong(u)) == 63) IS(ctz(ulong(u) << 40) == 40) IS(all(clz(uint2(u, 0)) == uint2(31, 32)))
  IS(addsat(uchar(u * 200), uchar(100)) == 255) IS(subsat(u, 2u) == 0) IS(addsat(int(2147483647), i) == 2147483647) IS(subsat(short(-32768), short(i)) == -32768) IS(hadd(uchar(u * 255), uchar(254)) == 254) IS(rhadd(uchar(u * 255), uchar(254)) == 255) IS(madhi(u * 0x80000000u, 4u, 5u) == 7)
  IS(fmax3(f, 2.f, 3.f) == 3) IS(fmin3(f, 2.f, 3.f) == 1) IS(fmedian3(f, 5.f, 3.f) == 3) IS(isunordered(f, NAN)) IS(isordered(f, 2.f)) IS(signbit(-f) && !signbit(f)) IS(signbit(as_type<float>(u * 0x80000000u))) IS(isnormal(f) && !isnormal(f * 0)) IS(ilogb(f * 9) == 3) IS(ilogb(half(f * .25f)) == -2) IS(divide(f, 4.f) == .25f)
  IS(copysign(f, -2.f) == -1) IS(copysign(half(f), half(-2)) == -1) IS(pack_float_to_unorm565(float3(f, 0, 1)) == 0xf81f) IS(unpack_unorm565_to_float(ushort(0x7e0 * u)).y == 1) IS(pack_float_to_unorm10a2(float4(f, 0, 0, 1)) == 0xc00003ffu) IS(unpack_unorm10a2_to_float(0xc00003ffu * u).w == 1)
  IS(pack_float_to_srgb_unorm4x8(float4(f * .5f, 0, 1, 1)) == 0xffff00bcu) IS(fabs(unpack_unorm4x8_srgb_to_float(0xbcu * u).x - .5f) < .003f) IS(reverse_bits(u) == 0x80000000u) IS(popcount(uchar(u * 255)) == 8)
  // Numbers beyond the range stay at its end, and what is no number is 0.
  IS(uchar(f * 256) == 255) IS(uchar(f * 337.5f) == 255) IS(uchar(-f) == 0) IS(char(f * 200) == 127) IS(char(f * -200) == -128) IS(ushort(f * 70000) == 65535) IS(short(f * -40000) == -32768) IS(uchar(half(f) * 300) == 255)
  IS(all(uchar4(float4(f * 256, f * 255, -f, f * .9f)) == uchar4(255, 255, 0, 0))) IS(all(ushort3(float3(f * 65536, f * 1e9f, f * 3)) == ushort3(65535, 65535, 3))) IS(uint(-f) == 0) IS(uint(f * 1e20f) > 4294967000u) IS(int(f * -1e20f) == -2147483647 - 1)
  IS(uchar(f * 254.99f) == 254) IS(int(f * -2.7f) == -2) IS(int(as_type<float>(u * 0x7fc00000u)) == 0) IS(uchar(as_type<float>(u * 0x7fc00000u)) == 0)
  wrong[2] = n;
}
)";
static void little(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:smalls options:nil error:&e] newFunctionWithName:@"small"] error:&e], out = [d newBufferWithLength:16 options:0]; check(k != nil, "small functions"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; int one = 1; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setBytes:&one length:4 atIndex:1]; [x dispatchThreadgroups:(Extent){1, 1, 1} threadsPerThreadgroup:(Extent){1, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const uint32_t *w = [out contents]; if (w[0] || w[1]) printf("small functions with wrong answers: %x %x\n", w[0], w[1]); check(!w[0] && !w[1] && w[2] == 52, "answers of small functions");
}
// The pixels of a group: every thread writes one and reads that of its neighbour.
static NSString *const blocks = @R"(
#include <metal_stdlib>
using namespace metal;
struct Pixel { half4 color [[color(0)]]; float more; };
kernel void block(imageblock<Pixel, imageblock_layout_explicit> pixels, threadgroup uint *sum [[threadgroup(0)]], device float4 *out [[buffer(0)]], ushort2 at [[thread_position_in_threadgroup]], uint2 all [[thread_position_in_grid]]) {
  Pixel p; p.color = half4(at.x, at.y, all.x, 1); p.more = all.y; pixels.write(p, at); threadgroup_barrier(mem_flags::mem_threadgroup_imageblock);
  ushort2 to = ushort2(pixels.get_width() - 1 - at.x, pixels.get_height() - 1 - at.y); threadgroup_imageblock Pixel *q = pixels.data(to); out[all.y * 8 + all.x] = float4(q->color.xyz.x, q->color.y, q->color.z, pixels.read(to).more); }
)";
static void tiles(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:blocks options:nil error:&e] newFunctionWithName:@"block"] error:&e], out = [d newBufferWithLength:8 * 4 * 16 options:0]; check(k != nil, "kernel with an imageblock"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setThreadgroupMemoryLength:48 atIndex:0]; [x dispatchThreadgroups:(Extent){2, 2, 1} threadsPerThreadgroup:(Extent){4, 2, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  const float *v = [out contents]; BOOL y = YES; for (int j = 0; j < 4; j++) for (int i = 0; i < 8; i++) { const float *p = v + (j * 8 + i) * 4; int a = 3 - i % 4, b = 1 - j % 2; y = y && p[0] == a && p[1] == b && p[2] == i / 4 * 4 + a && p[3] == j / 2 * 2 + b; } check(y, "threads see the pixels of the others");
}
static void pictures(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> k = [d newComputePipelineStateWithFunction:[[d newLibraryWithSource:unpacks options:nil error:&e] newFunctionWithName:@"unpack"] error:&e]; check(k != nil, "kernel for a picture"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  CFTypeRef cache = NULL; check(!CVMetalTextureCacheCreate(NULL, NULL, d, NULL, &cache) && cache, "texture cache");
  for (int whole = 0; whole < 2; whole++) {
    CFTypeRef b = NULL, t[2] = {NULL, NULL}, first = NULL; NSDictionary *how = whole ? @{@"MetalCompatibility": @YES} : nil; check(!CVPixelBufferCreate(NULL, 102, 50, 0x34323076, (__bridge CFDictionaryRef)how, &b), "picture"); CFRetain(b);
    for (int i = 0; i < 2; i++) { size_t row = CVPixelBufferGetBytesPerRowOfPlane(b, i); uint8_t *p = CVPixelBufferGetBaseAddressOfPlane(b, i); check(!whole || (!(row & 255) && !((uintptr_t)p & 4095)), "rows for a graphics card"); p[row * 7 + (i ? 10 : 5)] = (uint8_t)(70 + i);
      check(!CVMetalTextureCacheCreateTextureFromImage(NULL, cache, b, NULL, i ? 30 : 10, i ? 51 : 102, i ? 25 : 50, i, &t[i]) && CFGetTypeID(t[i]) == CVMetalTextureGetTypeID(), "texture of a part"); uint8_t got[2] = {0, 0}; [(id<Metal>)CVMetalTextureGetTexture(t[i]) getBytes:got bytesPerRow:256 fromRegion:(Box){5, 7, 0, {1, 1, 1}} mipmapLevel:0]; check(got[0] == 70 + i, "sees the picture"); } first = t[1];
    @autoreleasepool { id<Metal> out = [d newBufferWithLength:102 * 50 * 16 options:0], c = [queue commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; for (int i = 0; i < 2; i++) [x setTexture:CVMetalTextureGetTexture(t[i]) atIndex:i]; [x setBuffer:out offset:0 atIndex:0]; [x dispatchThreadgroups:(Extent){51, 25, 1} threadsPerThreadgroup:(Extent){2, 2, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; const float *v = [out contents]; check(fabsf(v[(7 * 102 + 5) * 4] * 255 - 70) < .01f && fabsf(v[(14 * 102 + 11) * 4 + 1] * 255 - 71) < .01f, "a function sees the picture"); }
    usleep(200000); // the finished commands let go of the textures on another thread
    check(CVMetalTextureCacheCreateTextureFromImage(NULL, cache, b, NULL, 10, 102, 51, 0, &t[1]) && !t[1], "higher than the picture"); @autoreleasepool { CFIndex held = CFGetRetainCount(b); id x = CVMetalTextureGetTexture(t[0]); CFRelease(t[0]); CFRelease(first); CVMetalTextureCacheFlush(cache, 0); check(x && CFGetRetainCount(b) == held - 1, "picture stays with the texture"); x = nil; } @autoreleasepool { CVMetalTextureCacheFlush(cache, 0); } check(CFGetRetainCount(b) == 2, "picture is free again"); CFRelease(b); CFRelease(b);
  }
  CFRelease(cache);
}
// A function that goes on from the colour that a target has.
static NSString *const going = @R"(
#include <metal_stdlib>
using namespace metal;
vertex float4 all(uint i [[vertex_id]]) { return float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1); }
struct Two { half4 a [[color(0)]]; float b [[color(1)]]; };
fragment Two onward(half4 before [[color(0)]], float other [[color(1)]]) { Two o; o.a = before + half4(.25h, 0, 0, 0); o.b = other * 2 + float(before.r); return o; }
)";
static void targets(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:going options:nil error:&e]; check(l != nil, "text that reads a target"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:@"all"]; p.fragmentFunction = [l newFunctionWithName:@"onward"]; NSUInteger kinds[] = {125, 55}; id<Metal> t[2]; MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor];
  for (int i = 0; i < 2; i++) { ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[i]).pixelFormat = kinds[i]; MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:kinds[i] width:32 height:32 mipmapped:NO]; x.usage = 5; t[i] = [d newTextureWithDescriptor:x]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[i]; a.texture = t[i]; a.loadAction = 2; a.storeAction = 1; a.clearColor = (Clear){.25, .5, .75, 1}; }
  id s = [d newRenderPipelineStateWithDescriptor:p error:&e]; check(s != nil, "pipeline that reads a target"); if (!s) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c renderCommandEncoderWithDescriptor:r]; [x setRenderPipelineState:s]; for (int i = 0; i < 3; i++) [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  static float a[32 * 32 * 4], b[32 * 32]; [t[0] getBytes:a bytesPerRow:512 fromRegion:(Box){0, 0, 0, {32, 32, 1}} mipmapLevel:0]; [t[1] getBytes:b bytesPerRow:128 fromRegion:(Box){0, 0, 0, {32, 32, 1}} mipmapLevel:0]; bool right = true; for (int i = 0; i < 1024; i++) right &= a[i * 4] == 1 && a[i * 4 + 1] == .5 && a[i * 4 + 2] == .75 && b[i] == 4.75; check(right, "colours go on"); if (!right) printf("%g %g %g, %g\n", a[0], a[1], a[2], b[0]);
  // The highest index ends a strip. As a vertex it would be the fourth corner here.
  static const uint16_t corners[] = {0, 1, 2, 0xffff}; id<Metal> i = [d newBufferWithBytes:corners length:sizeof corners options:0]; c = [queue commandBuffer]; x = [c renderCommandEncoderWithDescriptor:r]; [x setRenderPipelineState:s]; [x drawIndexedPrimitives:4 indexCount:4 indexType:0 indexBuffer:i indexBufferOffset:0]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
  [t[0] getBytes:a bytesPerRow:512 fromRegion:(Box){0, 0, 0, {32, 32, 1}} mipmapLevel:0]; check(a[(28 * 32 + 3) * 4] == .5, "strip with an end"); check(a[(3 * 32 + 28) * 4] == .25, "end of a strip");
}
// A function that reads a picture from a buffer, with the numbers of all arguments left to the compiler.
static NSString *const mixed = @R"(
#include <metal_stdlib>
using namespace metal;
struct main0_out { float4 color [[color(0)]]; };
struct main0_in { float2 place [[user(locn0)]]; };
struct V { float4 at [[position]]; float2 place [[user(locn0)]]; };
vertex V corners(uint i [[vertex_id]]) { V v; v.at = float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1); v.place = v.at.xy * .5f + .5f; return v; }
fragment main0_out main0(main0_in in [[stage_in]], texture2d<float> picture [[texture(0)]], texture1d<float> one [[texture(1)]], texture1d<float> two [[texture(2)]], sampler s [[sampler(0)]], sampler t [[sampler(1)]], sampler u [[sampler(2)]]) {
  main0_out out = {}; out.color = picture.sample(s, in.place); out.color.x += one.sample(t, in.place.x).x; out.color.y += two.sample(u, in.place.y).x; return out; }
fragment main0_out alone(main0_in in [[stage_in]], texture2d<float> picture [[texture(0)]], sampler s [[sampler(0)]]) { main0_out out = {}; out.color = picture.sample(s, in.place); return out; }
)";
static void mixture(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:mixed options:nil error:&e]; check(l != nil, "text with textures of two shapes"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:125 width:4 height:4 mipmapped:NO]; x.usage = 5; id<Metal> out = [d newTextureWithDescriptor:x], in = [d newTextureWithDescriptor:x], small[2]; float all[64], white[4] = {1, 1, 1, 1}; for (int i = 0; i < 64; i++) all[i] = i; [in replaceRegion:(Box){0, 0, 0, {4, 4, 1}} mipmapLevel:0 withBytes:all bytesPerRow:64];
  x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:125 width:1 height:1 mipmapped:NO]; x.textureType = 0; x.usage = 1; for (int i = 0; i < 2; i++) { small[i] = [d newTextureWithDescriptor:x]; [small[i] replaceRegion:(Box){0, 0, 0, {1, 1, 1}} mipmapLevel:0 withBytes:white bytesPerRow:16]; }
  MTLSamplerDescriptor *w = [MTLSamplerDescriptor new]; w.compareFunction = 7; id s = [d newSamplerStateWithDescriptor:w]; const char *names[] = {"main0", "alone"}; // the comparison only counts for functions that compare
  for (int k = 0; k < 2; k++) {
    MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:@"corners"]; p.fragmentFunction = [l newFunctionWithName:@(names[k])]; ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 125; id v = [d newRenderPipelineStateWithDescriptor:p error:&e]; check(v != nil, "pipeline with textures of two shapes"); if (!v) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
    MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = out; a.loadAction = 2; a.storeAction = 1;
    id<Metal> c = [queue commandBuffer], y = [c renderCommandEncoderWithDescriptor:r]; [y setRenderPipelineState:v]; [y setFragmentTexture:in atIndex:0]; for (int i = 0; i < 2; i++) [y setFragmentTexture:small[i] atIndex:i + 1]; for (int i = 0; i < 3; i++) [y setFragmentSamplerState:s atIndex:i]; [y drawPrimitives:4 vertexStart:0 vertexCount:4]; [y endEncoding]; [c commit]; [c waitUntilCompleted];
    float got[64]; [out getBytes:got bytesPerRow:64 fromRegion:(Box){0, 0, 0, {4, 4, 1}} mipmapLevel:0]; bool right = got[0] == 48 + !k && got[1] == 49 + !k && got[2] == 50 && got[3] == 51; check(right, "textures of two shapes"); if (!right) printf("%s: %g %g %g %g\n", names[k], got[0], got[1], got[2], got[3]);
  }
}
static NSString *const numbered = @R"(
#include <metal_stdlib>
using namespace metal;
struct Edge { float4 at [[position]]; float2 part; };
vertex Edge all(uint i [[vertex_id]]) { Edge e; e.at = float4(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0, 1); e.part = float2(i & 1 ? 1 : 0, i & 2 ? 0 : 1); return e; }
struct Into { float4 color [[color(0)]]; };
fragment Into unpacked(const device uint *from [[raster_order_group(0)]], constant int &width, constant int &height, constant int &row, constant int &unused, constant float &gain, texture2d<float, access::read> mask, Edge in [[stage_in]], Into before) {
  uint2 at = uint2(in.part * float2(width, height)); Into o; if (int(at.x) < width) o.color = float4(from[at.y * row + at.x] * gain, width, height, row); else o.color = before.color; return o; }
)";
static void numbers(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:numbered options:nil error:&e]; check(l != nil, "text without numbers"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:@"all"]; p.fragmentFunction = [l newFunctionWithName:@"unpacked"]; ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 125;
  id s = [d newRenderPipelineStateWithDescriptor:p error:&e]; check(s != nil, "pipeline without numbers"); if (!s) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:125 width:16 height:8 mipmapped:NO]; x.usage = 5; id<Metal> t = [d newTextureWithDescriptor:x]; MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = t; a.loadAction = 2; a.storeAction = 1;
  static uint32_t from[20 * 8]; for (int i = 0; i < 160; i++) from[i] = i + 1; int values[] = {16, 8, 20, 10}; float gain = 2; id<Metal> c = [queue commandBuffer], y = [c renderCommandEncoderWithDescriptor:r]; [y setRenderPipelineState:s]; [(id)y setFragmentBytes:from length:sizeof from atIndex:0]; for (int i = 0; i < 4; i++) [(id)y setFragmentBytes:values + i length:4 atIndex:i + 1]; [(id)y setFragmentBytes:&gain length:4 atIndex:5];
  [y drawPrimitives:4 vertexStart:0 vertexCount:4]; [y endEncoding]; [c commit]; [c waitUntilCompleted]; float got[16 * 8 * 4]; [t getBytes:got bytesPerRow:256 fromRegion:(Box){0, 0, 0, {16, 8, 1}} mipmapLevel:0]; float *g = got + (3 * 16 + 5) * 4; bool right = g[0] == 132 && g[1] == 16 && g[2] == 8 && g[3] == 20; check(right, "arguments without numbers"); if (!right) printf("%g %g %g %g\n", g[0], g[1], g[2], g[3]);
}
// A function that reads a target with several samples runs for each of them, also where an edge divides a pixel.
static NSString *const divided = @R"(
#include <metal_stdlib>
using namespace metal;
vertex float4 wide(uint i [[vertex_id]]) { return float4(i & 1 ? 3 : -1, i & 2 ? 3 : -1, 0, 1); }
vertex float4 slope(uint i [[vertex_id]]) { return float4(i & 1 ? 1 : -1, i & 2 ? 0.7 : -1, 0, 1); }
fragment float4 mark() { return float4(3, 0, 0, 1); }
fragment float4 twice(float4 before [[color(0)]]) { return float4(before.r * 2 + 1, before.g, 5, 1); }
kernel void list(texture2d_ms<float> m [[texture(0)]], device float4 *to [[buffer(0)]], uint3 at [[thread_position_in_grid]]) { to[(at.y * 8 + at.x) * 4 + at.z] = m.read(at.xy, at.z); }
)";
static void samples(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:divided options:nil error:&e]; check(l != nil, "text for samples"); if (!l) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> state[2]; for (int i = 0; i < 2; i++) {
    MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:i ? @"wide" : @"slope"]; p.fragmentFunction = [l newFunctionWithName:i ? @"twice" : @"mark"]; [(id)p setValue:@4 forKey:@"rasterSampleCount"]; ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 115;
    state[i] = [d newRenderPipelineStateWithDescriptor:p error:&e]; check(state[i] != nil, "pipeline with samples"); if (!state[i]) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  }
  MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:115 width:8 height:8 mipmapped:NO]; x.textureType = 4; x.sampleCount = 4; x.usage = 5; x.storageMode = 2; id<Metal> t = [d newTextureWithDescriptor:x], out = [d newBufferWithLength:8 * 8 * 4 * 16 options:0];
  MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = t; a.loadAction = 2; a.storeAction = 1; a.clearColor = (Clear){1, 7, 0, 1};
  id<Metal> c = [queue commandBuffer], y = [c renderCommandEncoderWithDescriptor:r]; [y setRenderPipelineState:state[0]]; [y drawPrimitives:3 vertexStart:0 vertexCount:3]; [y setRenderPipelineState:state[1]]; for (int i = 0; i < 2; i++) [y drawPrimitives:3 vertexStart:0 vertexCount:3]; [y endEncoding];
  id<Metal> k = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"list"] error:&e]; y = [c computeCommandEncoder]; [y setComputePipelineState:k]; [y setTexture:t atIndex:0]; [y setBuffer:out offset:0 atIndex:0]; [y dispatchThreadgroups:(Extent){1, 1, 1} threadsPerThreadgroup:(Extent){8, 8, 4}]; [y endEncoding]; [c commit]; [c waitUntilCompleted];
  const float *v = [out contents]; int plain = 0, marked = 0, mixed = 0, wrong = 0; for (int p = 0; p < 64; p++) { int in = 0; for (int s = 0; s < 4; s++) { const float *g = v + (p * 4 + s) * 4; if (g[0] == 15 && g[1] == 0 && g[2] == 5) in++; else if (g[0] != 7 || g[1] != 7 || g[2] != 5) wrong++; } if (!in) plain++; else if (in == 4) marked++; else mixed++; }
  check(!wrong && plain > 8 && marked > 8 && mixed > 3, "each sample of a target"); if (wrong || !mixed) printf("%d wrong, %d plain, %d marked, %d mixed: %g %g %g\n", wrong, plain, marked, mixed, v[0], v[1], v[2]);
}
// Without memory there is no buffer and no texture. Afterwards there are again.
static void scarce(id<Metal> d) {
  MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:4096 height:4096 mipmapped:NO]; x.usage = 5; x.storageMode = 2;
  struct rlimit old, none; getrlimit(RLIMIT_AS, &old); none = old; none.rlim_cur = 1 << 20; if (setrlimit(RLIMIT_AS, &none)) { printf("no limit for the memory, not tested\n"); return; }
  id<Metal> b = [d newBufferWithLength:200 << 20 options:0], t = [d newTextureWithDescriptor:x]; setrlimit(RLIMIT_AS, &old); check(!b && !t, "nothing without memory");
  b = [d newBufferWithLength:200 << 20 options:0]; t = [d newTextureWithDescriptor:x]; check(b && t && [b contents] && !*(char *)[b contents], "memory again");
}
// A kernel for the tiles of a pass, between drawing: it sees what was drawn, and what comes later sees its pixels.
static NSString *const turning = @R"(
#include <metal_stdlib>
using namespace metal;
struct Two { half4 a [[color(0)]]; float b [[color(1)]]; };
kernel void turn(imageblock<Two> tile, constant float &more [[buffer(0)]], device atomic_uint &count [[buffer(1)]], ushort2 at [[thread_position_in_threadgroup]], uint2 all [[thread_position_in_grid]]) {
  Two p = tile.read(at); p.a.r = p.a.r * 4 - 1 + all.x + more; tile.write(p, at); threadgroup_barrier(mem_flags::mem_threadgroup_imageblock);
  float other = tile.read(ushort2(tile.get_width() - 1 - at.x, at.y)).a.r; threadgroup_barrier(mem_flags::mem_threadgroup_imageblock); p.b = other; tile.write(p, at); atomic_fetch_add_explicit(&count, 1, memory_order_relaxed);
}
)";
@interface MTLTileRenderPipelineDescriptor : NSObject
@property (strong) id tileFunction; @property BOOL threadgroupSizeMatchesTileSize; @property (readonly) NSArray *colorAttachments;
@end
@protocol Tiles
- (id)newRenderPipelineStateWithTileDescriptor:(id)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e; - (NSUInteger)tileWidth; - (NSUInteger)tileHeight; - (void)dispatchThreadsPerTile:(Extent)t; - (void)setTileBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i; - (void)setTileBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
@end
static void passes(id<Metal> d, id<Metal> queue) {
  NSError *e = nil; id<Metal> l = [d newLibraryWithSource:going options:nil error:&e], k = [d newLibraryWithSource:turning options:nil error:&e]; check(l && k, "text for tiles"); if (!k) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:@"all"]; p.fragmentFunction = [l newFunctionWithName:@"onward"]; NSUInteger kinds[] = {125, 55}; id<Metal> t[2]; MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLTileRenderPipelineDescriptor *q = [MTLTileRenderPipelineDescriptor new]; q.tileFunction = [k newFunctionWithName:@"turn"]; q.threadgroupSizeMatchesTileSize = YES;
  for (int i = 0; i < 2; i++) { ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[i]).pixelFormat = kinds[i]; ((MTLRenderPipelineColorAttachmentDescriptor *)q.colorAttachments[i]).pixelFormat = kinds[i]; MTLTextureDescriptor *x = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:kinds[i] width:100 height:50 mipmapped:NO]; x.usage = 5; t[i] = [d newTextureWithDescriptor:x]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[i]; a.texture = t[i]; a.loadAction = 2; a.storeAction = 1; a.clearColor = (Clear){0, .5, .75, 1}; }
  id s = [d newRenderPipelineStateWithDescriptor:p error:&e], z = [(id<Tiles>)d newRenderPipelineStateWithTileDescriptor:q options:0 reflection:NULL error:&e]; check(s && z, "pipeline for tiles"); if (!z) { printf("%s\n", [[e localizedDescription] UTF8String]); return; }
  id<Metal> c = [queue commandBuffer], x = [c renderCommandEncoderWithDescriptor:r], count = [d newBufferWithLength:4 options:0]; id<Tiles> y = (id)x; float more = 7; NSUInteger w = [y tileWidth], h = [y tileHeight]; check(w == 32 && h == 32, "size of a tile");
  [x setRenderPipelineState:s]; [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x setRenderPipelineState:z]; [y setTileBytes:&more length:4 atIndex:0]; [y setTileBuffer:count offset:0 atIndex:1]; [y dispatchThreadsPerTile:(Extent){w, h, 1}]; [x setRenderPipelineState:s]; [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; check([c status] == 4, "commands with tiles");
  static float a[100 * 50 * 4], b[100 * 50]; [t[0] getBytes:a bytesPerRow:1600 fromRegion:(Box){0, 0, 0, {100, 50, 1}} mipmapLevel:0]; [t[1] getBytes:b bytesPerRow:400 fromRegion:(Box){0, 0, 0, {100, 50, 1}} mipmapLevel:0]; bool right = true; int bad = -1;
  // Pixels beyond the right edge read as 0 before the kernel adds to them.
  for (int i = 0; i < 5000; i++) { int at = i % 100, other = at / 32 * 32 + 31 - at % 32; float far = other + 7 - (other > 99); bool same = a[i * 4] == at + 7.25f && a[i * 4 + 1] == .5f && a[i * 4 + 2] == .75f && b[i] == far * 2 + at + 7; if (!same && bad < 0) bad = i; right &= same; }
  check(right, "a kernel changes what was drawn"); if (!right) printf("at %d: %g %g %g, %g\n", bad, a[bad * 4], a[bad * 4 + 1], a[bad * 4 + 2], b[bad]); check(*(uint32_t *)[count contents] == 4 * 2 * 1024, "threads of all tiles");
}
@protocol Card - (uint64_t)registryID; @end
// Programs of eight threads are compiled at the same time and give the numbers that they give alone.
static void many_at_once(id<Metal> d) {
  enum { ALL = 32 }; static int wrong; NSDate *from = [NSDate date];
  dispatch_apply(ALL, dispatch_get_global_queue(0, 0), ^(size_t i) { @autoreleasepool {
    NSError *e = nil; NSString *text = [NSString stringWithFormat:@"#include <metal_stdlib>\nusing namespace metal;\nconstant uint more = %d;\nstruct S%d { uint a; float b; };\nkernel void own%d(device uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { S%d s = {i * more, sqrt(float(i * i))}; o[i] = s.a + uint(s.b + 0.5); }", (int)i + 3, (int)i, (int)i, (int)i];
    id<Metal> l = [d newLibraryWithSource:text options:nil error:&e], k = l ? [d newComputePipelineStateWithFunction:[l newFunctionWithName:[NSString stringWithFormat:@"own%d", (int)i]] error:&e] : nil, out = [d newBufferWithLength:64 options:0]; bool good = k != nil;
    if (good) { id<Metal> c = [[d newCommandQueue] commandBuffer], x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){4, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; const uint32_t *n = [out contents]; for (uint32_t j = 0; j < 16; j++) good &= n[j] == j * (i + 4); }
    if (!good) { __sync_fetch_and_add(&wrong, 1); printf("own%d: %s\n", (int)i, e ? [[e description] UTF8String] : "wrong numbers"); }
  } });
  check(!wrong, "many programs at the same time"); printf("%d texts compiled in %d ms\n", ALL, (int)(-[from timeIntervalSinceNow] * 1000));
}
int main(int argc, char **argv) {
  @autoreleasepool {
    id<Metal, NSObject> d = MTLCreateSystemDefaultDevice();
    if (argc == 2 && [@(argv[1]) isEqual:@"--card"]) {
      CardResult result = {0};
      NSString *name = [d name];
      check(d && name.length, "named device");
      if (d) attribute(d, &result);
      printf("MXE_CARD name=\"%s\" pixel=%08x compute=%u elapsed_us=%llu failures=%d\n",
             name.UTF8String ?: "", result.pixel, result.compute, (unsigned long long)result.elapsed, bad);
      return bad != 0;
    }
    if (!d) { puts("no device"); return 2; } printf("%s\n", [[d name] UTF8String]);
    if (argc == 2 && [@(argv[1]) isEqual:@"--attribute"]) {
      attribute(d, NULL);
      printf("%d checks, %d failures\n", all, bad);
      return bad != 0;
    }
#ifdef __aarch64__
    check([d supportsFamily:1001], "family");
#else
    check(![d supportsFamily:1001] && [d supportsFamily:2002], "family");
#endif
    // Programs look the device up in the registry of IOKit, to learn whose it is
    {
      void *io = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", RTLD_LAZY); CFMutableDictionaryRef (*matching)(uint64_t) = dlsym(io, "IORegistryEntryIDMatching"); mach_port_t (*find)(mach_port_t, CFDictionaryRef) = dlsym(io, "IOServiceGetMatchingService"); CFTypeRef (*property)(mach_port_t, const char *, CFStringRef, CFAllocatorRef, uint32_t) = dlsym(io, "IORegistryEntrySearchCFProperty");
      mach_port_t entry = matching && find ? find(0, matching([(id<Card>)d registryID])) : 0; check(entry, "device in the registry"); NSData *maker = entry && property ? (__bridge_transfer NSData *)property(entry, "IOService", CFSTR("vendor-id"), NULL, 3) : nil; check([maker length] == 4, "its maker"); if ([maker length] == 4) printf("maker %x\n", *(const uint32_t *)[maker bytes]);
    }
     NSError *e = nil;
    id<Metal> l = [d newLibraryWithURL:[NSURL fileURLWithPath:@(argv[1])] error:&e]; check(l && [[l functionNames] count] == 5, "library"); id f = [l newFunctionWithName:@"plain"]; check([(id<Metal>)f functionType] == 2, "fragment function"); check(![l newFunctionWithName:@"none"], "unknown function");
    dispatch_data_t junk = dispatch_data_create("MTLBxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", 100, NULL, NULL); check(![d newLibraryWithData:junk error:&e] && e, "broken library");
    MTLTextureDescriptor *t = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:80 width:64 height:48 mipmapped:YES]; check(t.mipmapLevelCount == 7, "mipmaps"); t.mipmapLevelCount = 1; t.usage = 5; id<Metal> tex = [d newTextureWithDescriptor:t];
    MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new]; p.vertexFunction = [l newFunctionWithName:@"corner_from_buffer"]; p.fragmentFunction = [l newFunctionWithName:@"pictured"]; ((MTLRenderPipelineColorAttachmentDescriptor *)p.colorAttachments[0]).pixelFormat = 80; p.label = @"one"; MTLRenderPipelineDescriptor *q = [p copy]; p.vertexFunction = nil; check([q.label isEqual:@"one"] && ((MTLRenderPipelineColorAttachmentDescriptor *)q.colorAttachments[0]).pixelFormat == 80, "copy of a descriptor");
    check(![d newRenderPipelineStateWithDescriptor:p error:&e], "pipeline without a function"); id state = [d newRenderPipelineStateWithDescriptor:q error:&e]; check(state != nil, "pipeline"); if (!state) printf("%s\n", [[e description] UTF8String]);
    MTLTextureDescriptor *s = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:2 height:2 mipmapped:NO]; id<Metal> small = [d newTextureWithDescriptor:s]; uint32_t in[] = {0xff0000ff, 0xff00ff00, 0xffff0000, 0xffffffff}; [small replaceRegion:(Box){0, 0, 0, {2, 2, 1}} mipmapLevel:0 withBytes:in bytesPerRow:8];
    MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = tex; a.loadAction = 2; a.clearColor = (Clear){0, 0, 0, 1}; id<Metal> queue = [d newCommandQueue], c = [queue commandBuffer], x = [c renderCommandEncoderWithDescriptor:r];
    float at[] = {-1, -1, .5, 1, 1, 1, 1, 1, -1, 1, .5, 1, 1, 1, 1, 1, 1, -1, .5, 1, 1, 1, 1, 1, 1, 1, .5, 1, 1, 1, 1, 1}; [x setRenderPipelineState:state]; [x setVertexBytes:at length:sizeof at atIndex:0]; [x setFragmentTexture:small atIndex:1]; [x setFragmentSamplerState:[d newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]] atIndex:0]; [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x endEncoding];
    __block int told = 0; [c addCompletedHandler:^(id b) { told = (int)[(id<Metal>)b status]; }]; [c commit]; [c waitUntilCompleted]; check(told == 4 && ![c error], "completed"); static uint32_t px[64 * 48]; [tex getBytes:px bytesPerRow:256 fromRegion:(Box){0, 0, 0, {64, 48, 1}} mipmapLevel:0];
    check(px[64 * 3 + 3] == 0xffff0000, "upper left"); check(px[64 * 3 + 60] == 0xff00ff00, "upper right"); check(px[64 * 44 + 3] == 0xff0000ff, "lower left"); check(px[64 * 44 + 60] == 0xffffffff, "lower right");
    id<Metal> k = [d newComputePipelineStateWithFunction:[l newFunctionWithName:@"group_sum"] error:&e], out = [d newBufferWithLength:64 options:0], copy = [d newBufferWithLength:64 options:0]; check(k && out, "kernel"); c = [queue commandBuffer]; x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setThreadgroupMemoryLength:32 atIndex:2]; [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){8, 1, 1}]; [x endEncoding];
    x = [c blitCommandEncoder]; [x copyFromBuffer:out sourceOffset:0 toBuffer:copy destinationOffset:16 size:16]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; const uint32_t *n = [copy contents]; check(n[4] == 28 && n[5] == 92 && n[6] == 156 && n[7] == 220 && !n[0], "sums, copied");
    for (int i = 0; i < 200; i++) @autoreleasepool { id<Metal> b = [queue commandBuffer], y = [b renderCommandEncoderWithDescriptor:r]; [y setRenderPipelineState:state]; [y setVertexBytes:at length:sizeof at atIndex:0]; [y drawPrimitives:4 vertexStart:0 vertexCount:4]; [y endEncoding]; [b commit]; if (i % 50 == 49) [b waitUntilCompleted]; }
    // Text
    NSDate *from = [NSDate date]; e = nil; id<Metal> w = [d newLibraryWithSource:text options:nil error:&e]; check(w && [[w functionNames] count] == 4, "library from text"); if (!w) printf("%s\n", [[e description] UTF8String]); printf("text compiled in %d ms\n", (int)(-[from timeIntervalSinceNow] * 1000));
    k = [d newComputePipelineStateWithFunction:[w newFunctionWithName:@"squares"] error:&e]; check(k != nil, "kernel from text"); c = [queue commandBuffer]; x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; uint32_t five = 5; id more = [d newBufferWithBytes:&five length:4 options:0]; [x setBuffer:more offset:0 atIndex:1]; [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){4, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
    n = [out contents]; bool right = true; for (uint32_t i = 0; i < 16; i++) right &= n[i] == i * i + 5; check(right, "squares");
    MTLRenderPipelineDescriptor *v = [MTLRenderPipelineDescriptor new]; v.vertexFunction = [w newFunctionWithName:@"corner"]; v.fragmentFunction = [w newFunctionWithName:@"tinted"]; ((MTLRenderPipelineColorAttachmentDescriptor *)v.colorAttachments[0]).pixelFormat = 80; id painted = [d newRenderPipelineStateWithDescriptor:v error:&e]; check(painted != nil, "pipeline from text"); if (!painted) printf("%s\n", [[e description] UTF8String]);
    float u[20] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 1, 0, 0, 1}; c = [queue commandBuffer]; x = [c renderCommandEncoderWithDescriptor:r]; [x setRenderPipelineState:painted]; id tint = [d newBufferWithBytes:u length:sizeof u options:0]; [x setVertexBuffer:tint offset:0 atIndex:0]; [x setFragmentBuffer:tint offset:0 atIndex:0]; [x drawPrimitives:4 vertexStart:0 vertexCount:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; [tex getBytes:px bytesPerRow:256 fromRegion:(Box){0, 0, 0, {64, 48, 1}} mipmapLevel:0];
    check(px[64 * 20 + 5] == 0xffff0000, "tint"); check((px[64 * 20 + 60] & 0xffffff) == 0x00ffff, "other half"); if (bad) printf("%08x %08x\n", px[64 * 20 + 5], px[64 * 20 + 60]);
    many_at_once(d);
    // Function constants
    f = [w newFunctionWithName:@"chosen"]; id plus = [[f functionConstantsDictionary] objectForKey:@"plus"]; check([[f functionConstantsDictionary] count] == 2 && [plus index] == 4 && [(id<Metal>)plus type] == 34, "constants listed");
    for (int mode = 0; mode < 3; mode++) {
      MTLFunctionConstantValues *v = [MTLFunctionConstantValues new]; bool twice = mode == 1; uint32_t two[2] = {40, 2}; [v setConstantValue:&twice type:53 atIndex:0]; if (mode == 2) [v setConstantValue:two type:34 withName:@"plus"];
      f = [w newFunctionWithName:@"chosen" constantValues:v error:&e]; k = [d newComputePipelineStateWithFunction:f error:&e]; check(k != nil, "kernel with constants"); c = [queue commandBuffer]; x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; if (twice) [x setBuffer:more offset:0 atIndex:1];
      [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){4, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; right = true; for (uint32_t i = 0; i < 16; i++) right &= n[i] == (mode == 1 ? 2 * i + 5 : i + (mode ? 42 : 1)); check(right, mode == 0 ? "not given" : mode == 1 ? "with a buffer" : "by name");
    }
    // Memory of the program
    __block int freed = 0; @autoreleasepool { uint32_t *own = mmap(NULL, 16384, 3, MAP_ANON | MAP_PRIVATE, -1, 0); id<Metal> b1 = [d newBufferWithBytesNoCopy:own length:16384 options:0 deallocator:^(void *p, NSUInteger l) { freed = p == own && l == 16384; munmap(p, l); }]; own[1] = 77; c = [queue commandBuffer]; x = [c blitCommandEncoder]; [x copyFromBuffer:b1 sourceOffset:4 toBuffer:b1 destinationOffset:8192 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; check(b1 && [b1 contents] == own && own[2048] == 77, "shared memory"); c = nil; x = nil; }
    for (int i = 0; i < 100 && !freed; i++) usleep(10000); check(freed, "shared memory given back");
    // First a part of it, then all of it, and some is given back in between
    {
      enum { PART = 16384, WORDS = PART / 4 }; uint32_t *own = mmap(NULL, 4 * PART, 3, MAP_ANON | MAP_PRIVATE, -1, 0); for (int i = 0; i < 4 * WORDS; i++) own[i] = i;
      @autoreleasepool {
        id<Metal> inner = [d newBufferWithBytesNoCopy:own + WORDS length:PART options:0 deallocator:nil], all = [d newBufferWithBytesNoCopy:own length:4 * PART options:0 deallocator:nil]; check(inner && all && [inner contents] == own + WORDS && [all contents] == own, "all after a part");
        own[WORDS + 1] = 500; c = [queue commandBuffer]; x = [c blitCommandEncoder]; [x copyFromBuffer:inner sourceOffset:4 toBuffer:all destinationOffset:8 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; check(own[2] == 500, "both are the same memory");
        munmap(own + 3 * WORDS, PART); uint32_t *other = mmap(own + 3 * WORDS, PART, 3, MAP_ANON | MAP_PRIVATE | MAP_FIXED, -1, 0); other[0] = 9;
        c = [queue commandBuffer]; x = [c blitCommandEncoder]; [x copyFromBuffer:all sourceOffset:8 toBuffer:inner destinationOffset:0 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; check(own[WORDS] == 500 && other[0] == 9, "the rest stays shared"); c = nil; x = nil; inner = nil; all = nil;
      }
      // A child has the memory, though no buffer uses it now, and so has a second buffer after that.
      usleep(100000); own[3] = 33; int state = 0; pid_t child = fork(); if (!child) _exit(own[3] == 33 && own[2] == 500 ? 7 : 1); waitpid(child, &state, 0); check(WIFEXITED(state) && WEXITSTATUS(state) == 7, "a child has the memory");
      @autoreleasepool { id<Metal> again = [d newBufferWithBytesNoCopy:own length:2 * PART options:0 deallocator:nil]; check(again && [again contents] == own && own[3] == 33, "shared again"); again = nil; }
      usleep(100000); own[0] = 1; check(own[1] == 1 && own[2] == 500 && own[WORDS + 1] == 500 && own[2 * WORDS + 7] == 2 * WORDS + 7 && own[3 * WORDS] == 9, "contents afterwards"); munmap(own, 4 * PART);
    }
    // Memory with a port, as surfaces have: who maps it later sees what the card wrote
    {
      enum { SIZE = 65536 }; mach_port_t port = 0; memory_object_size_t size = SIZE; mach_vm_address_t first = 0, second = 0; check(!mach_make_memory_entry_64(mach_task_self(), &size, 0, MAP_MEM_NAMED_CREATE | 3, &port, 0) && !mach_vm_map(mach_task_self(), &first, SIZE, 0, VM_FLAGS_ANYWHERE, port, 0, 0, 3, 3, VM_INHERIT_SHARE), "memory with a port"); uint32_t *own = (uint32_t *)first; own[0] = 5;
      @autoreleasepool { id<Metal> b1 = [d newBufferWithBytesNoCopy:own length:SIZE options:0 deallocator:nil]; own[1] = 6; c = [queue commandBuffer]; x = [c blitCommandEncoder]; [x copyFromBuffer:b1 sourceOffset:4 toBuffer:b1 destinationOffset:8 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; check(b1 && own[2] == 6, "shared by the card"); c = nil; x = nil; b1 = nil; }
      check(!mach_vm_map(mach_task_self(), &second, SIZE, 0, VM_FLAGS_ANYWHERE, port, 0, 0, 3, 3, VM_INHERIT_SHARE), "mapped again"); uint32_t *other = (uint32_t *)second; own[3] = 8; check(other[0] == 5 && other[1] == 6 && other[2] == 6 && other[3] == 8, "the second place has the contents"); mach_vm_deallocate(mach_task_self(), first, SIZE); mach_vm_deallocate(mach_task_self(), second, SIZE);
    }
    // The device takes the memory of buffers again. After all of this the program and the card must see the same in it
    @autoreleasepool {
      enum { SIZE = 65536, STEP = 1024 }; id<Metal> from1 = [d newBufferWithLength:SIZE options:0]; uint32_t *in1 = [from1 contents]; for (int i = 0; i < SIZE / 4; i++) in1[i] = 1000 + i; NSMutableArray *all1 = [NSMutableArray array]; BOOL same = YES;
      for (int j = 0; j < 12; j++) { id<Metal> b1 = [d newBufferWithLength:SIZE options:0]; memset([b1 contents], 255, SIZE); [all1 addObject:b1]; c = [queue commandBuffer]; x = [c blitCommandEncoder]; [x copyFromBuffer:from1 sourceOffset:0 toBuffer:b1 destinationOffset:0 size:SIZE]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; same &= !memcmp([b1 contents], in1, SIZE); }
      for (int i = 0; i < SIZE / 4; i += STEP) same &= in1[i] == 1000 + (uint32_t)i; check(same, "buffers of the same size afterwards"); c = nil; x = nil;
    }
    // Textures in the memory of a buffer: rows as short as the device likes them, and longer ones
    for (int longer = 0; longer < 2; longer++) @autoreleasepool {
      NSUInteger step = [d minimumLinearTextureAlignmentForPixelFormat:70], row = (100 * 4 + step - 1) / step * step + (longer ? step : 0), at = 2 * step; check(step >= 16 && !(step & (step - 1)), "alignment of rows"); id<Metal> b1 = [d newBufferWithLength:at + row * 8 options:0]; uint32_t *w = [b1 contents]; w[at / 4 + row / 4 * 3 + 5] = 0xff112233;
      MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:100 height:8 mipmapped:NO]; td.usage = 7; id<Metal> in1 = [b1 newTextureWithDescriptor:td offset:at bytesPerRow:row]; check(in1 != nil && [in1 bufferOffset] == at && [in1 bufferBytesPerRow] == row && [in1 buffer] == b1, "texture in a buffer"); uint32_t got = 0;
      [in1 getBytes:&got bytesPerRow:4 fromRegion:(Box){5, 3, 0, {1, 1, 1}} mipmapLevel:0]; check(got == 0xff112233, "sees the buffer"); got = 0xff445566; [in1 replaceRegion:(Box){99, 7, 0, {1, 1, 1}} mipmapLevel:0 withBytes:&got bytesPerRow:4]; check(w[at / 4 + row / 4 * 7 + 99] == 0xff445566, "writes into the buffer");
      check(![b1 newTextureWithDescriptor:td offset:at + row bytesPerRow:row], "too large for the buffer");
    }
    // Drawing into memory of the program that ends with the last row: none of it may be passed.
    @autoreleasepool {
      const NSUInteger page = 4096, row = 1024, rows = 9 * 4 + 1, bytes = (row * rows + page - 1) / page * page, at = bytes - row * rows; uint8_t *own = mmap(NULL, bytes + page, 3, MAP_ANON | MAP_PRIVATE, -1, 0); mprotect(own + bytes, page, 0); uint32_t *w = (uint32_t *)(own + at / 256 * 256); for (NSUInteger i = 0; i < row / 4 * rows; i++) w[i] = 0xff000000u + (uint32_t)i;
      id<Metal> b1 = [d newBufferWithBytesNoCopy:own length:bytes options:0 deallocator:nil]; MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:80 width:256 height:rows mipmapped:NO]; td.usage = 5; id<Metal> t1 = [b1 newTextureWithDescriptor:td offset:at / 256 * 256 bytesPerRow:row]; check(t1 != nil, "target in tight memory");
      for (int clear = 0; clear < 2; clear++) { MTLRenderPassDescriptor *r = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *a = r.colorAttachments[0]; a.texture = t1; a.loadAction = clear ? 2 : 1; a.storeAction = 1; a.clearColor = (Clear){1, 0, 0, 1}; c = [queue commandBuffer]; [[c renderCommandEncoderWithDescriptor:r] endEncoding]; [c commit]; [c waitUntilCompleted];
        BOOL same = YES; for (NSUInteger i = 0; i < row / 4 * rows; i++) same &= w[i] == (clear ? 0xffff0000u : 0xff000000u + (uint32_t)i); check(same, clear ? "cleared in tight memory" : "kept in tight memory"); }
      c = nil; x = nil; t1 = nil; b1 = nil;
    }
    // Two queues that wait for each other and for the program
    id<Metal, NSObject> ev = [d newSharedEvent], q2 = [d newCommandQueue], one = [queue commandBuffer], two = [q2 commandBuffer]; __block uint64_t heard = 0; dispatch_semaphore_t s2 = dispatch_semaphore_create(0); [ev notifyListener:[MTLSharedEventListener new] atValue:3 block:^(id x, uint64_t v) { heard = v; dispatch_semaphore_signal(s2); }];
    [two encodeWaitForEvent:ev value:2]; [two encodeSignalEvent:ev value:3]; [two commit]; [one encodeWaitForEvent:ev value:1]; [one encodeSignalEvent:ev value:2]; [one commit]; check(![ev waitUntilSignaledValue:2 timeoutMS:50] && [ev signaledValue] == 0, "still waiting");
    [ev setSignaledValue:1]; [two waitUntilCompleted]; [one waitUntilCompleted]; check([ev signaledValue] == 3 && [one status] == 4, "one after the other"); check(!dispatch_semaphore_wait(s2, dispatch_time(0, 2000000000)) && heard == 3, "told of the event");
    @autoreleasepool { MTLHeapDescriptor *hd = [MTLHeapDescriptor new]; hd.size = 1 << 20; id<Metal, NSObject> h = [d newHeapWithDescriptor:hd]; @autoreleasepool { id<Metal> b1 = [h newBufferWithLength:100 options:0]; check(b1 && [b1 heap] == h && [h usedSize] && ![h newBufferWithLength:2 << 20 options:0], "heap"); } check([h usedSize] == 0, "heap empty again"); }
    // One function for each kind of memory, as translators write them, and a picture with several samples
    w = [d newLibraryWithSource:@"#include <metal_stdlib>\nusing namespace metal;\ntemplate <typename T, size_t N> struct Row { T e[N ? N : 1];\n"
      "thread T &operator[](size_t i) thread { return e[i]; } constexpr const thread T &operator[](size_t i) const thread { return e[i]; } device T &operator[](size_t i) device { return e[i]; } constexpr const constant T &operator[](size_t i) const constant { return e[i]; } };\n"
      "uint first(device uint *p) { return p[0]; } uint first(thread uint *p) { return p[0]; } void turn(thread Row<uint, 4> &r) { Row<uint, 4> t = r; t[1] = 7; r = t; }\n"
      "kernel void many(device uint *b [[buffer(0)]], texture2d_ms<float> m [[texture(0)]], uint i [[thread_position_in_grid]]) { Row<uint, 4> r; for (uint k = 0; k < 4; k++) r[k] = i; turn(r); b[i] = first(&r[1]) * 1000 + r[2] * 100 + m.get_num_samples() * 10 + uint(m.read(uint2(i, 0), i & 3).x * 3 + 0.5f); }" options:nil error:&e];
    check(w != nil, "functions for each kind of memory"); if (!w) printf("%s\n", [[e description] UTF8String]);
    MTLTextureDescriptor *sharp = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:16 height:4 mipmapped:NO]; sharp.textureType = 4; sharp.sampleCount = 4; sharp.usage = 5; sharp.storageMode = 2; id several = [d newTextureWithDescriptor:sharp]; check(several != nil, "several samples");
    MTLRenderPassDescriptor *fill = [MTLRenderPassDescriptor renderPassDescriptor]; MTLRenderPassAttachmentDescriptor *into = (id)fill.colorAttachments[0]; into.texture = several; into.loadAction = 2; into.storeAction = 1; into.clearColor = (Clear){1, 0, 0, 1};
    c = [queue commandBuffer]; [[c renderCommandEncoderWithDescriptor:fill] endEncoding]; k = [d newComputePipelineStateWithFunction:[w newFunctionWithName:@"many"] error:&e]; check(k != nil, "kernel with several samples"); if (!k) printf("%s\n", [[e description] UTF8String]);
    x = [c computeCommandEncoder]; [x setComputePipelineState:k]; [x setBuffer:out offset:0 atIndex:0]; [x setTexture:several atIndex:0]; [x dispatchThreadgroups:(Extent){4, 1, 1} threadsPerThreadgroup:(Extent){4, 1, 1}]; [x endEncoding]; [c commit]; [c waitUntilCompleted];
    right = true; for (uint32_t i = 0; i < 16; i++) right &= n[i] == 7000 + i * 100 + 43; check(right, "samples read"); if (!right) printf("%u %u\n", n[0], n[5]);
    media(d, queue); bundles(d, queue); targets(d, queue); numbers(d, queue); samples(d, queue); scarce(d); mixture(d, queue); groups(d, queue); tiles(d, queue); passes(d, queue); shortened(d, queue); little(d, queue); together(d, queue); only_card(d, queue); pictures(d, queue);
    e = nil; check(![d newLibraryWithSource:@"kernel void broken( { }" options:nil error:&e] && [[e localizedDescription] containsString:@"error"], "broken text"); printf("%s\n", [[e localizedDescription] UTF8String]);
  }
  printf("%d checks, %d failures\n", all, bad); return bad != 0;
}
