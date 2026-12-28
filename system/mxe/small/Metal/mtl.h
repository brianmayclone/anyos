// Shared by the files of Metal. References are counted by hand. The numbers are those of Metal,
// the work is done by the graphics part of mxe-host, see ../../metal/metal.h.
#pragma once
#import <Foundation/Foundation.h>
#include "../../metal/metal.h"
#include <stdatomic.h>
extern uint64_t _mxe_metal(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e);
#define CALL(c, x, y, z, w) _mxe_metal(MXE_METAL_##c, (uint64_t)(x), (uint64_t)(y), (uint64_t)(z), (uint64_t)(w), 0)
typedef struct { NSUInteger width, height, depth; } MTLSize;
typedef struct { NSUInteger x, y, z; } MTLOrigin;
typedef struct { MTLOrigin origin; MTLSize size; } MTLRegion;
typedef struct { double originX, originY, width, height, znear, zfar; } MTLViewport;
typedef struct { NSUInteger x, y, width, height; } MTLScissorRect;
typedef struct { double red, green, blue, alpha; } MTLClearColor;
typedef struct { uint8_t red, green, blue, alpha; } MTLTextureSwizzleChannels;

@interface MTLTextureDescriptor : NSObject <NSCopying>
@property NSUInteger textureType, pixelFormat, width, height, depth, mipmapLevelCount, sampleCount, arrayLength, resourceOptions, cpuCacheMode, storageMode, hazardTrackingMode, usage, compressionType, placementSparsePageSize; @property BOOL allowGPUOptimizedContents; @property MTLTextureSwizzleChannels swizzle;
@end
@interface MTLSamplerDescriptor : NSObject <NSCopying>
@property NSUInteger minFilter, magFilter, mipFilter, maxAnisotropy, sAddressMode, tAddressMode, rAddressMode, borderColor, compareFunction; @property BOOL normalizedCoordinates, lodAverage, supportArgumentBuffers; @property float lodMinClamp, lodMaxClamp, lodBias; @property (copy) NSString *label;
@end
@interface MTLStencilDescriptor : NSObject <NSCopying>
@property NSUInteger stencilCompareFunction, stencilFailureOperation, depthFailureOperation, depthStencilPassOperation; @property uint32_t readMask, writeMask;
@end
@interface MTLDepthStencilDescriptor : NSObject <NSCopying>
@property NSUInteger depthCompareFunction; @property (getter=isDepthWriteEnabled) BOOL depthWriteEnabled; @property (copy) MTLStencilDescriptor *frontFaceStencil, *backFaceStencil; @property (copy) NSString *label;
@end
@interface MTLRenderPassAttachmentDescriptor : NSObject <NSCopying>
@property (retain) id texture, resolveTexture; @property NSUInteger level, slice, depthPlane, resolveLevel, resolveSlice, resolveDepthPlane, loadAction, storeAction, storeActionOptions; @property MTLClearColor clearColor; @property double clearDepth; @property uint32_t clearStencil; @property NSUInteger depthResolveFilter, stencilResolveFilter;
@end
@interface MTLRenderPassColorAttachmentDescriptor : MTLRenderPassAttachmentDescriptor
@end
@interface MTLRenderPassDepthAttachmentDescriptor : MTLRenderPassAttachmentDescriptor
@end
@interface MTLRenderPassStencilAttachmentDescriptor : MTLRenderPassAttachmentDescriptor
@end
@interface MTLRenderPassDescriptor : NSObject <NSCopying>
@property (readonly) id colorAttachments; @property (copy) id depthAttachment, stencilAttachment; @property NSUInteger renderTargetArrayLength, renderTargetWidth, renderTargetHeight, defaultRasterSampleCount, imageblockSampleLength, threadgroupMemoryLength, tileWidth, tileHeight; @property (retain) id visibilityResultBuffer, rasterizationRateMap; @property (readonly) id sampleBufferAttachments;
@end
@interface MTLRenderPipelineColorAttachmentDescriptor : NSObject <NSCopying>
@property NSUInteger pixelFormat, sourceRGBBlendFactor, destinationRGBBlendFactor, rgbBlendOperation, sourceAlphaBlendFactor, destinationAlphaBlendFactor, alphaBlendOperation, writeMask; @property (getter=isBlendingEnabled) BOOL blendingEnabled;
@end
@interface MTLVertexAttributeDescriptor : NSObject <NSCopying>
@property NSUInteger format, offset, bufferIndex;
@end
@interface MTLVertexBufferLayoutDescriptor : NSObject <NSCopying>
@property NSUInteger stride, stepFunction, stepRate;
@end
@interface MTLVertexDescriptor : NSObject <NSCopying>
@property (readonly) id attributes, layouts;
@end
@interface MTLPipelineBufferDescriptor : NSObject <NSCopying>
@property NSUInteger mutability;
@end
@interface MTLRenderPipelineDescriptor : NSObject <NSCopying>
@property (copy) NSString *label; @property (retain) id vertexFunction, fragmentFunction; @property (copy) MTLVertexDescriptor *vertexDescriptor; @property (readonly) id colorAttachments, vertexBuffers, fragmentBuffers; @property NSUInteger sampleCount, rasterSampleCount, depthAttachmentPixelFormat, stencilAttachmentPixelFormat, inputPrimitiveTopology, maxVertexAmplificationCount, maxTessellationFactor, tessellationPartitionMode, tessellationFactorFormat, tessellationControlPointIndexType, tessellationFactorStepFunction, tessellationOutputWindingOrder;
@property (getter=isAlphaToCoverageEnabled) BOOL alphaToCoverageEnabled; @property (getter=isAlphaToOneEnabled) BOOL alphaToOneEnabled; @property (getter=isRasterizationEnabled) BOOL rasterizationEnabled; @property (getter=isTessellationFactorScaleEnabled) BOOL tessellationFactorScaleEnabled; @property BOOL supportIndirectCommandBuffers; @property (copy) NSArray *binaryArchives;
@end
@interface MTLTileRenderPipelineColorAttachmentDescriptor : NSObject <NSCopying>
@property NSUInteger pixelFormat;
@end
@interface MTLTileRenderPipelineDescriptor : NSObject <NSCopying>
@property (copy) NSString *label; @property (retain) id tileFunction; @property NSUInteger rasterSampleCount, maxTotalThreadsPerThreadgroup, maxCallStackDepth; @property BOOL threadgroupSizeMatchesTileSize, supportAddingBinaryFunctions; @property (readonly) id colorAttachments, tileBuffers; @property (copy) NSArray *binaryArchives, *preloadedLibraries; @property (copy) id linkedFunctions;
@end
@interface MTLStageInputOutputDescriptor : NSObject <NSCopying>
@property (readonly) id attributes, layouts; @property NSUInteger indexType, indexBufferIndex;
@end
@interface MTLComputePipelineDescriptor : NSObject <NSCopying>
@property (copy) NSString *label; @property (retain) id computeFunction; @property BOOL threadGroupSizeIsMultipleOfThreadExecutionWidth, supportIndirectCommandBuffers; @property NSUInteger maxTotalThreadsPerThreadgroup, maxCallStackDepth; @property (copy) id stageInputDescriptor; @property (readonly) id buffers; @property (copy) NSArray *binaryArchives, *insertLibraries;
@end

// Everything a device hands out. `handle` is the object in mxe-host.
@interface MXEMetalObject : NSObject { @public uint64_t handle; id _device, _heap; NSUInteger _taken, _heapOffset; BOOL _borrowed, _aliasable; }
@property (copy) NSString *label;
- (id)initWith:(uint64_t)h device:(id)d; - (id)device;
@end
@interface MXEBuffer : MXEMetalObject { @public NSMutableDictionary *_resources; void *_bytes; uint64_t _length, _address; void (^_done)(void *, NSUInteger); void *_theirs, *_surface; NSUInteger _options; }
- (void *)contents; - (NSUInteger)length;
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d offset:(NSUInteger)o bytesPerRow:(NSUInteger)r;
@end
@interface MXESampler : MXEMetalObject
@end
@interface MXETexture : MXEMetalObject { @public MXEMetalTexture made; MXETexture *_parent; MXEBuffer *_buffer; NSUInteger _options, _offset, _row, _level, _slice; }
@end
@interface MTLFunctionConstantValues : NSObject <NSCopying> { @public NSMutableDictionary *_values; } // an expression for a name or for "#INDEX"
@end
extern MXEMetalTexture MXETextureOf(MTLTextureDescriptor *d);
extern void MXESurfacesBegin(NSArray *buffers), MXESurfacesEnd(NSArray *buffers); // the card works on pictures that others can see
NSUInteger MXEDataSize(NSUInteger type);
extern id MXEFunctionConstant(NSString *line);
@interface MXELibrary : MXEMetalObject { @public NSMutableDictionary *_functions; NSDictionary *_constants; NSString *_source; id _options; }
- (id)initWithBytes:(NSData *)d device:(id)v error:(NSError **)e; - (id)initWithSource:(NSString *)s options:(id)o device:(id)v error:(NSError **)e;
@end
@interface MXEFunction : MXEMetalObject { @public NSData *_code; NSString *_name; NSUInteger _type; NSDictionary *_constants; NSMutableDictionary *_arguments, *_children; }
@end
@interface MXEPipelineState : MXEMetalObject { @public MXEMetalPipeline made; NSData *_bindings[2]; BOOL _indirect; NSUInteger tiles; }  // tiles: 0 not for them, 2 with a thread for each pixel
@end
@interface MXEDepthState : MXEMetalObject { @public uint32_t compare, write, tested; MXEMetalStencil front, back; }
@end
@interface MXECommandQueue : MXEMetalObject { @public dispatch_queue_t _after, _before; }
@end
@interface MXECommandBuffer : MXEMetalObject { @public MXECommandQueue *_queue; NSMutableArray *_kept, *_scheduled, *_completed, *_shown, *_steps, *_surfaces; dispatch_group_t _done; NSUInteger _status; BOOL _open, _failed; }
- (id)initWithQueue:(MXECommandQueue *)q; - (void)keep:(id)o;
@end
@interface MXEEncoder : MXEMetalObject { @public MXECommandBuffer *_commands; }
- (id)initWithCommands:(MXECommandBuffer *)c; - (void)endEncoding;
@end
@interface MXEBlitEncoder : MXEEncoder
@end
// These unowned references live in the command buffer's retained set.
typedef struct { MXEPipelineState *pipeline; MXEBuffer *buffers[3][31]; } MXEArgumentState;
@interface MXEStateEncoder : MXEEncoder { @public MXEArgumentState _args; MXEMetalState _state; MXEMetalStage _tiles; BOOL _indirect; }  // what the functions for tiles get
@end
NSData *MXEArgumentBindings(MXEFunction *function);
MXEMetalState *MXEBoundState(MXEStateEncoder *encoder, MXEMetalState *scratch);
@interface MXERenderEncoder : MXEStateEncoder
- (void)setRenderPipelineState:(MXEPipelineState *)p;
- (void)setVertexBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setFragmentBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n instanceCount:(NSUInteger)c baseInstance:(NSUInteger)b;
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c baseVertex:(NSInteger)v baseInstance:(NSUInteger)b;
- (id)initWithCommands:(MXECommandBuffer *)c pass:(MTLRenderPassDescriptor *)p;
@end
@interface MXEComputeEncoder : MXEStateEncoder
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setComputePipelineState:(MXEPipelineState *)p;
- (void)dispatchThreadgroups:(MTLSize)n threadsPerThreadgroup:(MTLSize)g;
- (void)dispatchThreads:(MTLSize)t threadsPerThreadgroup:(MTLSize)g;
@end
@interface MTLSharedEventListener : NSObject { @public dispatch_queue_t _queue; }
+ (id)sharedListener;
@end
@interface MXEEvent : MXEMetalObject { @public NSCondition *_turn; NSMutableArray *_told; uint64_t _value; }
- (uint64_t)signaledValue;
- (void)notifyListener:(MTLSharedEventListener *)listener atValue:(uint64_t)value block:(void (^)(id, uint64_t))block;
- (id)initWithDevice:(id)d; - (void)setSignaledValue:(uint64_t)v; - (BOOL)_waitFor:(uint64_t)v until:(NSDate *)end;
@end
@interface MXEHeap : MXEMetalObject {
@public
  id _made;
  MXEBuffer *_backing;
  NSHashTable *_members;
  NSUInteger _pages, *_references, _used;
}
- (NSUInteger)type;
- (void)_back:(NSUInteger)n at:(NSUInteger)at;
- (NSArray *)_liveResources;
@end
@interface MXEDevice : NSObject
@end
NSError *MXEMetalError(NSString *domain, NSInteger code, NSString *text);
