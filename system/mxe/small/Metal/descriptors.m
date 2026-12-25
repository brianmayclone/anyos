// What programs fill in before they ask the device for something.
#import "mtl.h"
#include <objc/runtime.h>

// A copy has the same values. Objects are kept as their property says.
static id copy_of(id from) {
  id to = [[[from class] alloc] init]; for (Class c = [from class]; c != [NSObject class]; c = class_getSuperclass(c)) { unsigned n; objc_property_t *all = class_copyPropertyList(c, &n);
    for (unsigned i = 0; i < n; i++) { NSString *name = @(property_getName(all[i])); char *way = property_copyAttributeValue(all[i], "R"); if (!way) [to setValue:[from valueForKey:name] forKey:name]; free(way); } free(all); } return to;
}
#define COPIES - (id)copyWithZone:(NSZone *)z { return copy_of(self); }

// colorAttachments, attributes and the like: made when first asked for.
@interface MXEList : NSObject { @public Class _of; NSMutableDictionary *_all; }
@end
@implementation MXEList
- (id)initOf:(Class)c { if ((self = [super init])) { _of = c; _all = [NSMutableDictionary new]; } return self; } - (void)dealloc { [_all release]; [super dealloc]; }
- (id)objectAtIndexedSubscript:(NSUInteger)i { NSNumber *k = @(i); id o = [_all objectForKey:k]; if (!o) { o = [_of new]; [_all setObject:o forKey:k]; [o release]; } return o; }
- (void)setObject:(id)o atIndexedSubscript:(NSUInteger)i { NSNumber *k = @(i); if (o) { id c = [o copy]; [_all setObject:c forKey:k]; [c release]; } else [_all removeObjectForKey:k]; }
- (void)take:(MXEList *)l { for (NSNumber *k in l->_all) [self setObject:[l->_all objectForKey:k] atIndexedSubscript:[k unsignedIntegerValue]]; } - (void)reset { [_all removeAllObjects]; }
@end
#define LIST(c) @interface c : MXEList @end @implementation c @end
LIST(MTLRenderPassColorAttachmentDescriptorArray) LIST(MTLRenderPipelineColorAttachmentDescriptorArray) LIST(MTLVertexAttributeDescriptorArray) LIST(MTLVertexBufferLayoutDescriptorArray) LIST(MTLPipelineBufferDescriptorArray)

@implementation MTLTextureDescriptor
COPIES
- (id)init { if ((self = [super init])) { _textureType = 2; _pixelFormat = 70; _width = _height = _depth = _mipmapLevelCount = _sampleCount = _arrayLength = 1; _usage = 1; _allowGPUOptimizedContents = YES; _swizzle = (MTLTextureSwizzleChannels){2, 3, 4, 5}; } return self; }
static NSUInteger levels(NSUInteger w, NSUInteger h) { NSUInteger n = 1, s = MAX(w, h); while (s >>= 1) n++; return n; }
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m { MTLTextureDescriptor *d = [[self new] autorelease]; d->_pixelFormat = f; d->_width = w; d->_height = h; d->_mipmapLevelCount = m ? levels(w, h) : 1; return d; }
+ (id)textureCubeDescriptorWithPixelFormat:(NSUInteger)f size:(NSUInteger)s mipmapped:(BOOL)m { MTLTextureDescriptor *d = [self texture2DDescriptorWithPixelFormat:f width:s height:s mipmapped:m]; d->_textureType = 5; return d; }
+ (id)textureBufferDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w resourceOptions:(NSUInteger)o usage:(NSUInteger)u { MTLTextureDescriptor *d = [self texture2DDescriptorWithPixelFormat:f width:w height:1 mipmapped:NO]; d->_textureType = 9; [d setResourceOptions:o]; d->_usage = u; return d; }
- (void)setResourceOptions:(NSUInteger)o { _resourceOptions = o; _storageMode = o >> 4 & 15; _cpuCacheMode = o & 15; } - (void)setStorageMode:(NSUInteger)m { _storageMode = m; _resourceOptions = (_resourceOptions & ~(NSUInteger)0xf0) | m << 4; }
@end
@implementation MTLSamplerDescriptor
COPIES
- (id)init { if ((self = [super init])) { _maxAnisotropy = 1; _normalizedCoordinates = YES; _lodMaxClamp = FLT_MAX; } return self; } - (void)dealloc { [_label release]; [super dealloc]; }
@end
@implementation MTLStencilDescriptor
COPIES
- (id)init { if ((self = [super init])) { _stencilCompareFunction = 7; _readMask = _writeMask = ~0u; } return self; }
@end
@implementation MTLDepthStencilDescriptor
COPIES
- (id)init { if ((self = [super init])) { _depthCompareFunction = 7; _frontFaceStencil = [MTLStencilDescriptor new]; _backFaceStencil = [MTLStencilDescriptor new]; } return self; } - (void)dealloc { [_frontFaceStencil release]; [_backFaceStencil release]; [_label release]; [super dealloc]; }
@end
@implementation MTLRenderPassAttachmentDescriptor
COPIES
- (id)init { if ((self = [super init])) { _clearColor = (MTLClearColor){0, 0, 0, 1}; _clearDepth = 1; _storeAction = 1; } return self; } - (void)dealloc { [_texture release]; [_resolveTexture release]; [super dealloc]; }
@end
@implementation MTLRenderPassColorAttachmentDescriptor
@end
@implementation MTLRenderPassDepthAttachmentDescriptor
- (id)init { if ((self = [super init])) { [self setLoadAction:2]; [self setStoreAction:0]; } return self; }
@end
@implementation MTLRenderPassStencilAttachmentDescriptor
- (id)init { if ((self = [super init])) { [self setLoadAction:2]; [self setStoreAction:0]; } return self; }
@end
@implementation MTLRenderPassDescriptor { MXEList *_colors; }
- (id)init { if ((self = [super init])) { _colors = [[MTLRenderPassColorAttachmentDescriptorArray alloc] initOf:[MTLRenderPassColorAttachmentDescriptor class]]; _depthAttachment = [MTLRenderPassDepthAttachmentDescriptor new]; _stencilAttachment = [MTLRenderPassStencilAttachmentDescriptor new]; } return self; }
- (void)dealloc { [_colors release]; [_depthAttachment release]; [_stencilAttachment release]; [_visibilityResultBuffer release]; [_rasterizationRateMap release]; [super dealloc]; } + (id)renderPassDescriptor { return [[self new] autorelease]; }
- (id)colorAttachments { return _colors; } - (id)sampleBufferAttachments { return nil; } - (id)copyWithZone:(NSZone *)z { MTLRenderPassDescriptor *d = copy_of(self); [d->_colors take:_colors]; return d; }
@end
@implementation MTLRenderPipelineColorAttachmentDescriptor
COPIES
- (id)init { if ((self = [super init])) { _sourceRGBBlendFactor = _sourceAlphaBlendFactor = 1; _writeMask = 15; } return self; }
@end
@implementation MTLVertexAttributeDescriptor
COPIES
@end
@implementation MTLVertexBufferLayoutDescriptor
COPIES
- (id)init { if ((self = [super init])) _stepFunction = _stepRate = 1; return self; }
@end
@implementation MTLPipelineBufferDescriptor
COPIES
@end
@implementation MTLVertexDescriptor { MXEList *_attributes, *_layouts; }
- (id)init { if ((self = [super init])) { _attributes = [[MTLVertexAttributeDescriptorArray alloc] initOf:[MTLVertexAttributeDescriptor class]]; _layouts = [[MTLVertexBufferLayoutDescriptorArray alloc] initOf:[MTLVertexBufferLayoutDescriptor class]]; } return self; } - (void)dealloc { [_attributes release]; [_layouts release]; [super dealloc]; }
+ (id)vertexDescriptor { return [[self new] autorelease]; } - (id)attributes { return _attributes; } - (id)layouts { return _layouts; } - (void)reset { [_attributes reset]; [_layouts reset]; } - (id)copyWithZone:(NSZone *)z { MTLVertexDescriptor *d = [[self class] new]; [d->_attributes take:_attributes]; [d->_layouts take:_layouts]; return d; }
@end
@implementation MTLRenderPipelineDescriptor { MXEList *_colors, *_first, *_second; }
- (id)init { if ((self = [super init])) { _colors = [[MTLRenderPipelineColorAttachmentDescriptorArray alloc] initOf:[MTLRenderPipelineColorAttachmentDescriptor class]]; _first = [[MTLPipelineBufferDescriptorArray alloc] initOf:[MTLPipelineBufferDescriptor class]]; _second = [[MTLPipelineBufferDescriptorArray alloc] initOf:[MTLPipelineBufferDescriptor class]]; _rasterSampleCount = _sampleCount = 1; _rasterizationEnabled = YES; } return self; }
- (void)dealloc { [_colors release]; [_first release]; [_second release]; [_label release]; [_vertexFunction release]; [_fragmentFunction release]; [_vertexDescriptor release]; [_binaryArchives release]; [super dealloc]; } - (void)setSampleCount:(NSUInteger)n { _sampleCount = _rasterSampleCount = n; } - (void)setRasterSampleCount:(NSUInteger)n { _sampleCount = _rasterSampleCount = n; }
- (id)colorAttachments { return _colors; } - (id)vertexBuffers { return _first; } - (id)fragmentBuffers { return _second; } - (id)copyWithZone:(NSZone *)z { MTLRenderPipelineDescriptor *d = copy_of(self); [d->_colors take:_colors]; return d; } - (void)reset { MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new]; for (NSString *k in @[@"label", @"vertexFunction", @"fragmentFunction", @"vertexDescriptor", @"sampleCount", @"depthAttachmentPixelFormat", @"stencilAttachmentPixelFormat", @"inputPrimitiveTopology", @"alphaToCoverageEnabled", @"alphaToOneEnabled", @"rasterizationEnabled"]) [self setValue:[d valueForKey:k] forKey:k]; [d release]; [_colors reset]; }
@end
@implementation MTLStageInputOutputDescriptor { MXEList *_attributes, *_layouts; }
- (id)init { if ((self = [super init])) { _attributes = [[MTLVertexAttributeDescriptorArray alloc] initOf:[MTLVertexAttributeDescriptor class]]; _layouts = [[MTLVertexBufferLayoutDescriptorArray alloc] initOf:[MTLVertexBufferLayoutDescriptor class]]; } return self; } - (void)dealloc { [_attributes release]; [_layouts release]; [super dealloc]; }
+ (id)stageInputOutputDescriptor { return [[self new] autorelease]; } - (id)attributes { return _attributes; } - (id)layouts { return _layouts; } - (void)reset { [_attributes reset]; [_layouts reset]; } - (id)copyWithZone:(NSZone *)z { MTLStageInputOutputDescriptor *d = copy_of(self); [d->_attributes take:_attributes]; [d->_layouts take:_layouts]; return d; }
@end
@implementation MTLComputePipelineDescriptor { MXEList *_buffers; }
- (id)init { if ((self = [super init])) _buffers = [[MTLPipelineBufferDescriptorArray alloc] initOf:[MTLPipelineBufferDescriptor class]]; return self; } - (void)dealloc { [_buffers release]; [_label release]; [_computeFunction release]; [_stageInputDescriptor release]; [_binaryArchives release]; [_insertLibraries release]; [super dealloc]; } - (id)buffers { return _buffers; } COPIES
@end
@interface MTLCompileOptions : NSObject <NSCopying>
@property (copy) NSDictionary *preprocessorMacros; @property BOOL fastMathEnabled, preserveInvariance, allowReferencingUndefinedSymbols; @property NSUInteger languageVersion, libraryType, optimizationLevel, mathMode, mathFloatingPointFunctions, compileSymbolVisibility, maxTotalThreadsPerThreadgroup; @property (copy) NSArray *libraries; @property (copy) NSString *installName;
@end
@implementation MTLCompileOptions
COPIES
- (id)init { if ((self = [super init])) _fastMathEnabled = YES; return self; } - (void)dealloc { [_preprocessorMacros release]; [_libraries release]; [_installName release]; [super dealloc]; }
@end
// Recording what the graphics card does is not possible here.
@interface MTLCaptureDescriptor : NSObject
@property (retain) id captureObject; @property NSInteger destination; @property (copy) NSURL *outputURL;
@end
@implementation MTLCaptureDescriptor
- (void)dealloc { [_captureObject release]; [_outputURL release]; [super dealloc]; }
@end
@interface MTLCaptureManager : NSObject
@property (retain) id defaultCaptureScope;
@end
@implementation MTLCaptureManager
+ (id)sharedCaptureManager { static id one; static dispatch_once_t o; dispatch_once(&o, ^{ one = [self new]; }); return one; } - (BOOL)isCapturing { return NO; } - (BOOL)supportsDestination:(NSInteger)d { return NO; } - (id)newCaptureScopeWithDevice:(id)d { return nil; } - (id)newCaptureScopeWithCommandQueue:(id)q { return nil; }
- (BOOL)startCaptureWithDescriptor:(id)d error:(NSError **)e { if (e) *e = MXEMetalError(@"MTLCaptureErrorDomain", 1, @"Recording is not supported."); return NO; } - (void)stopCapture { }
@end
// Named by programs before they ask for a device, not used yet.
#define NONE(c) @interface c : NSObject @end @implementation c @end
NONE(MTLResidencySetDescriptor) NONE(MTLSharedEventListener)
// Values that a program gives a function while it is made.
@interface MTLFunctionConstantValues : NSObject <NSCopying> { @public NSMutableDictionary *_values; }
@end
@implementation MTLFunctionConstantValues
- (id)init { if ((self = [super init])) _values = [NSMutableDictionary new]; return self; } - (void)dealloc { [_values release]; [super dealloc]; } - (id)copyWithZone:(NSZone *)z { MTLFunctionConstantValues *v = [MTLFunctionConstantValues new]; [v->_values setDictionary:_values]; return v; }
// Types: float 3 to 6, half 16 to 19, int 29 to 32, uint 33 to 36, short 37 to 40, ushort 41 to 44, char 45 to 48, uchar 49 to 52, bool 53 to 56.
static NSUInteger size_of(NSUInteger t) { static const struct { NSUInteger first, size; } all[] = {{53, 1}, {49, 1}, {45, 1}, {41, 2}, {37, 2}, {33, 4}, {29, 4}, {16, 2}, {3, 4}}; for (int i = 0; i < 9; i++) if (t >= all[i].first && t < all[i].first + 4) { NSUInteger n = t - all[i].first + 1; return all[i].size * (n == 3 ? 4 : n); } return 0; }
- (void)setConstantValue:(const void *)p type:(NSUInteger)t atIndex:(NSUInteger)i { [_values setObject:[NSData dataWithBytes:p length:size_of(t)] forKey:@(i)]; } - (void)setConstantValue:(const void *)p type:(NSUInteger)t withName:(NSString *)n { [_values setObject:[NSData dataWithBytes:p length:size_of(t)] forKey:n]; }
- (void)setConstantValues:(const void *)p type:(NSUInteger)t withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) [self setConstantValue:(const char *)p + i * size_of(t) type:t atIndex:r.location + i]; } - (void)reset { [_values removeAllObjects]; }
@end
