// Metal as a program uses it: metal LIBRARY. The shaders are in metal/shaders.ll.
#import <Foundation/Foundation.h>
typedef struct { NSUInteger w, h, d; } Extent; typedef struct { NSUInteger x, y, z; Extent size; } Box; typedef struct { double r, g, b, a; } Clear;
extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (id)name; - (BOOL)supportsFamily:(NSInteger)f; - (id)newCommandQueue; - (id)commandBuffer; - (void)commit; - (void)waitUntilCompleted; - (void)addCompletedHandler:(void (^)(id))h; - (id)error; - (NSUInteger)status;
- (id)newLibraryWithURL:(NSURL *)u error:(NSError **)e; - (id)newLibraryWithData:(id)d error:(NSError **)e; - (id)newFunctionWithName:(NSString *)n; - (id)functionNames; - (NSUInteger)functionType;
- (id)newRenderPipelineStateWithDescriptor:(id)d error:(NSError **)e; - (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o; - (id)newBufferWithBytes:(const void *)p length:(NSUInteger)n options:(NSUInteger)o; - (void *)contents; - (NSUInteger)length;
- (id)newTextureWithDescriptor:(id)d; - (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l; - (void)replaceRegion:(Box)g mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)r; - (id)newSamplerStateWithDescriptor:(id)d;
- (id)renderCommandEncoderWithDescriptor:(id)d; - (id)computeCommandEncoder; - (id)blitCommandEncoder; - (void)endEncoding; - (void)setRenderPipelineState:(id)p; - (void)setComputePipelineState:(id)p;
- (void)setVertexBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i; - (void)setVertexBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i; - (void)setFragmentTexture:(id)t atIndex:(NSUInteger)i; - (void)setFragmentSamplerState:(id)s atIndex:(NSUInteger)i; - (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n;
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i; - (void)setThreadgroupMemoryLength:(NSUInteger)n atIndex:(NSUInteger)i; - (void)dispatchThreadgroups:(Extent)n threadsPerThreadgroup:(Extent)g; - (void)copyFromBuffer:(id)a sourceOffset:(NSUInteger)o toBuffer:(id)b destinationOffset:(NSUInteger)p size:(NSUInteger)n;
@end
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m; @property NSUInteger usage, mipmapLevelCount;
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
@property NSUInteger magFilter;
@end
static int bad, all; static void check(bool y, const char *what) { all++; if (!y) { bad++; printf("FAIL %s\n", what); } }
int main(int argc, char **argv) {
  @autoreleasepool {
    id<Metal, NSObject> d = MTLCreateSystemDefaultDevice(); if (!d) { puts("no device"); return 2; } printf("%s\n", [[d name] UTF8String]); check([d supportsFamily:1001], "family"); NSError *e = nil;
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
  }
  printf("%d checks, %d failures\n", all, bad); return bad != 0;
}
