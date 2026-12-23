// There is no Metal device. Programs then draw by other means or say so.
#import <Foundation/Foundation.h>
id MTLCreateSystemDefaultDevice(void) { return nil; } NSArray *MTLCopyAllDevices(void) { return [[NSArray alloc] init]; }
#define NONE(c) @interface c : NSObject @end @implementation c @end
NONE(MTLCaptureDescriptor) NONE(MTLCaptureManager) NONE(MTLCompileOptions) NONE(MTLComputePipelineDescriptor) NONE(MTLDepthStencilDescriptor) NONE(MTLRenderPassDescriptor) NONE(MTLRenderPipelineDescriptor) NONE(MTLSamplerDescriptor) NONE(MTLStageInputOutputDescriptor) NONE(MTLStencilDescriptor) NONE(MTLTextureDescriptor) NONE(MTLVertexDescriptor)
