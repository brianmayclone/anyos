// The device: makes everything else.
#import "mtl.h"
#include <dlfcn.h>
NSError *MXEMetalError(NSString *domain, NSInteger code, NSString *text) { return [NSError errorWithDomain:domain code:code userInfo:@{NSLocalizedDescriptionKey: text}]; }

MXEMetalTexture MXETextureOf(MTLTextureDescriptor *d) {
  MXEMetalTexture m = {(uint32_t)[d textureType], (uint32_t)[d pixelFormat], (uint32_t)[d width], (uint32_t)[d height], (uint32_t)[d depth], (uint32_t)[d mipmapLevelCount], (uint32_t)[d sampleCount], (uint32_t)[d arrayLength], (uint32_t)[d usage], 0, 0, {0}}; MTLTextureSwizzleChannels s = [d swizzle]; memcpy(m.swizzle, &s, 4); if (!m.usage) m.usage = 7; return m;
}

static void surfaces(NSArray *all, const char *name) {
  void *l = dlopen("/System/Library/Frameworks/IOSurface.framework/IOSurface", RTLD_LAZY); void (*f)(void *) = l ? dlsym(l, name) : NULL; if (f) for (MXEBuffer *b in all) f(b->_surface); if (l) dlclose(l);
}
void MXESurfacesBegin(NSArray *all) { surfaces(all, "MXESurfaceBegin"); }
void MXESurfacesEnd(NSArray *all) { surfaces(all, "MXESurfaceEnd"); }
@implementation MXEDevice
- (NSString *)name {
  char text[256] = "";
  CALL(NAME, text, sizeof text, 0, 0);
  // Only strip the transport wrapper. Device names may themselves contain parentheses.
  static const char prefix[] = "Virtio-GPU Venus (";
  size_t end = strlen(text);
  if (end > sizeof prefix && !strncmp(text, prefix, sizeof prefix - 1) && text[end - 1] == ')') {
    text[end - 1] = 0;
    return @(text + sizeof prefix - 1);
  }
  return @(text);
}
- (uint64_t)mxeNumbers { uint32_t n[3] = {0}; CALL(NAME, NULL, 0, n, 0); return n[0] | (uint64_t)n[1] << 32; } - (uint64_t)registryID { return 0x100001003; /* in the registry of IOKit */ } - (BOOL)isLowPower { return NO; } - (BOOL)isHeadless { return NO; } - (BOOL)isRemovable { return NO; } - (BOOL)hasUnifiedMemory { uint32_t n[3] = {0}; CALL(NAME, NULL, 0, n, 0); return !n[2]; /* programs keep what only the card uses in private buffers, if it has memory of its own */ } - (NSUInteger)location { return 0; } - (NSUInteger)locationNumber { return 0; } - (uint64_t)maxTransferRate { return 0; } - (id)retain { return self; } - (oneway void)release { }
- (uint64_t)recommendedMaxWorkingSetSize { return [[NSProcessInfo processInfo] physicalMemory] / 2; } - (NSUInteger)maxBufferLength { return (NSUInteger)1 << 30; } - (NSUInteger)currentAllocatedSize { return 0; } - (NSUInteger)maxThreadgroupMemoryLength { return 32768; } - (MTLSize)maxThreadsPerThreadgroup { return (MTLSize){1024, 1024, 1024}; } - (NSUInteger)argumentBuffersSupport { return 0; } - (NSUInteger)readWriteTextureSupport { return 2; } - (NSUInteger)maxArgumentBufferSamplerCount { return 0; }
// Families: Mac 1 and 2, Common 1 to 3. Programs for Apple's processors also see Apple 1 to 7, as on the first of these Macs. No Mac with an Intel processor had those.
#ifdef __aarch64__
#define APPLE_FAMILIES 7
#else
#define APPLE_FAMILIES 0
#endif
- (BOOL)supportsFamily:(NSInteger)f { return (f >= 1001 && f <= 1000 + APPLE_FAMILIES) || f == 2001 || f == 2002 || (f >= 3001 && f <= 3003); } - (BOOL)supportsFeatureSet:(NSUInteger)f { return f >= 10000 && f <= 10005; } - (BOOL)supportsTextureSampleCount:(NSUInteger)n { return n == 1 || n == 4; } - (NSUInteger)minimumLinearTextureAlignmentForPixelFormat:(NSUInteger)f { return CALL(ROWS, f, 0, 0, 0); } - (NSUInteger)minimumTextureBufferAlignmentForPixelFormat:(NSUInteger)f { return 256; }
- (BOOL)isDepth24Stencil8PixelFormatSupported { return NO; } - (BOOL)areProgrammableSamplePositionsSupported { return NO; } - (BOOL)areRasterOrderGroupsSupported { return NO; } - (BOOL)areBarycentricCoordsSupported { return NO; } - (BOOL)supportsShaderBarycentricCoordinates { return NO; } - (BOOL)supports32BitFloatFiltering { return YES; } - (BOOL)supports32BitMSAA { return YES; } - (BOOL)supportsQueryTextureLOD { return NO; } - (BOOL)supportsBCTextureCompression { return YES; } - (BOOL)supportsPullModelInterpolation { return NO; } - (BOOL)supportsRaytracing { return NO; } - (BOOL)supportsFunctionPointers { return NO; } - (BOOL)supportsDynamicLibraries { return NO; } - (BOOL)supportsRenderDynamicLibraries { return NO; } - (BOOL)supportsPrimitiveMotionBlur { return NO; } - (BOOL)supportsVertexAmplificationCount:(NSUInteger)n { return n == 1; } - (BOOL)supportsRasterizationRateMapWithLayerCount:(NSUInteger)n { return NO; } - (BOOL)supportsCounterSampling:(NSUInteger)p { return NO; } - (NSArray *)counterSets { return nil; }
- (id)newCommandQueue { MXECommandQueue *q = [MXECommandQueue new]; q->_device = self; q->_after = dispatch_queue_create("anyos.mxe.metal", NULL); return q; } - (id)newCommandQueueWithMaxCommandBufferCount:(NSUInteger)n { return [self newCommandQueue]; } - (id)newCommandQueueWithDescriptor:(id)d { return [self newCommandQueue]; }
// A private buffer has no contents for the program, wherever it lies.
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o { BOOL own = (o >> 4 & 15) == 2; MXEMetalBuffer m = {n, NULL, 0}; MXEBuffer *b = [[MXEBuffer alloc] initWith:n ? CALL(BUFFER, &m, o >> 4 & 15, 0, 0) : 0 device:self]; if (b) { b->_bytes = own ? NULL : m.contents; b->_length = n; b->_address = m.address; b->_options = o; } return b; } - (id)newBufferWithBytes:(const void *)p length:(NSUInteger)n options:(NSUInteger)o { MXEBuffer *b = [self newBufferWithLength:n options:(o >> 4 & 15) == 2 ? o & 15 : o]; if (b) memcpy(b->_bytes, p, n); return b; }
// Shares the memory of the program. Nil if the driver cannot do that: better than a copy that goes stale.
- (id)newBufferWithBytesNoCopy:(void *)p length:(NSUInteger)n options:(NSUInteger)o deallocator:(void (^)(void *, NSUInteger))d {
  MXEMetalBuffer m = {(n + 4095) & ~(NSUInteger)4095, p, 0}; MXEBuffer *b = p && n ? [[MXEBuffer alloc] initWith:CALL(BUFFER, &m, 0, 0, 0) device:self] : nil; if (!b) { NSLog(@"MXE: Metal cannot share the memory at %p, %lu bytes", p, (unsigned long)n); return nil; }
  b->_bytes = p; b->_theirs = p; b->_length = n; b->_address = m.address; b->_options = o; b->_done = [d copy]; return b;
}
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d {
  MXEMetalTexture m = MXETextureOf(d);
  MXETexture *t = [[MXETexture alloc] initWith:CALL(TEXTURE, &m, 0, 0, 0) device:self]; if (t) { t->made = m; t->_options = [d resourceOptions]; } else NSLog(@"MXE: Metal cannot make a texture of kind %u, format %u, %u x %u", m.type, m.format, m.width, m.height); return t; }
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d iosurface:(void *)s plane:(NSUInteger)p {
  // The memory of a surface starts at a page, so it can be a buffer without a copy.
  static void *(*base)(void *), *(*part)(void *, size_t); static size_t (*all)(void *), (*row)(void *, size_t); static dispatch_once_t once;
  dispatch_once(&once, ^{ void *l = dlopen("/System/Library/Frameworks/IOSurface.framework/IOSurface", RTLD_LAZY); if (l) { base = dlsym(l, "IOSurfaceGetBaseAddress"); part = dlsym(l, "IOSurfaceGetBaseAddressOfPlane"); all = dlsym(l, "IOSurfaceGetAllocSize"); row = dlsym(l, "IOSurfaceGetBytesPerRowOfPlane"); } });
  if (!s || !base || !part || !all || !row) return nil; CFRetain(s); MXEBuffer *b = [self newBufferWithBytesNoCopy:base(s) length:(all(s) + 4095) & ~(NSUInteger)4095 options:0 deallocator:^(void *q, NSUInteger n) { CFRelease(s); }]; if (!b) { CFRelease(s); return nil; } b->_surface = s;
  id t = [b newTextureWithDescriptor:d offset:(NSUInteger)((char *)part(s, p) - (char *)base(s)) bytesPerRow:row(s, p)]; [b release]; return t;
}
- (id)newSamplerStateWithDescriptor:(MTLSamplerDescriptor *)d { MXEMetalSampler m = {(uint32_t)[d minFilter], (uint32_t)[d magFilter], (uint32_t)[d mipFilter], (uint32_t)[d sAddressMode], (uint32_t)[d tAddressMode], (uint32_t)[d rAddressMode], (uint32_t)[d borderColor], (uint32_t)[d compareFunction], (uint32_t)[d maxAnisotropy], ![d normalizedCoordinates], [d lodMinClamp], fminf([d lodMaxClamp], 1000)}; return [[MXEMetalObject alloc] initWith:CALL(SAMPLER, &m, 0, 0, 0) device:self]; }
static MXEMetalStencil side(MTLStencilDescriptor *s) { return (MXEMetalStencil){(uint32_t)[s stencilCompareFunction], (uint32_t)[s stencilFailureOperation], (uint32_t)[s depthFailureOperation], (uint32_t)[s depthStencilPassOperation], [s readMask], [s writeMask], 0}; } static BOOL acts(MXEMetalStencil s) { return s.compare != 7 || s.fail || s.depth_fail || s.pass; }
- (id)newDepthStencilStateWithDescriptor:(MTLDepthStencilDescriptor *)d { MXEDepthState *s = [MXEDepthState new]; s->compare = (uint32_t)[d depthCompareFunction]; s->write = [d isDepthWriteEnabled]; MTLStencilDescriptor *f = [d frontFaceStencil], *b = [d backFaceStencil]; if (!f) f = [[MTLStencilDescriptor new] autorelease]; if (!b) b = [[MTLStencilDescriptor new] autorelease]; s->front = side(f); s->back = side(b); s->tested = acts(s->front) || acts(s->back); return s; }

- (id)newLibraryWithData:(id)d error:(NSError **)e { __block NSMutableData *all = [NSMutableData data]; dispatch_data_apply((dispatch_data_t)d, ^bool(dispatch_data_t r, size_t o, const void *b, size_t n) { [all appendBytes:b length:n]; return true; }); return [[MXELibrary alloc] initWithBytes:all device:self error:e]; }
- (id)newLibraryWithFile:(NSString *)f error:(NSError **)e { NSData *d = [NSData dataWithContentsOfFile:f options:0 error:e]; return d ? [[MXELibrary alloc] initWithBytes:d device:self error:e] : nil; } - (id)newLibraryWithURL:(NSURL *)u error:(NSError **)e { return [self newLibraryWithFile:[u path] error:e]; }
- (id)newDefaultLibraryWithBundle:(NSBundle *)b error:(NSError **)e { NSString *f = [b pathForResource:@"default" ofType:@"metallib"]; if (f) return [self newLibraryWithFile:f error:e]; if (e) *e = MXEMetalError(@"MTLLibraryErrorDomain", 6, @"The program has no library of Metal functions."); return nil; } - (id)newDefaultLibrary { return [self newDefaultLibraryWithBundle:[NSBundle mainBundle] error:NULL]; }
- (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e { return [[MXELibrary alloc] initWithSource:s options:o device:self error:e]; }
- (void)newLibraryWithSource:(NSString *)s options:(id)o completionHandler:(void (^)(id, NSError *))h {
  h = [h copy]; s = [s copy]; o = [o copy]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ @autoreleasepool { NSError *e = nil; id l = [self newLibraryWithSource:s options:o error:&e]; h(l, e); [l release]; [h release]; [s release]; [o release]; } });
}
static MXEMetalFunction code(MXEFunction *f) { return (MXEMetalFunction){[f->_code bytes], [f->_code length], [f->_name UTF8String]}; }
static id pipeline(MXEDevice *v, MXEMetalPipeline *m, NSError **e) { char t[512] = ""; MXEPipelineState *p = [[MXEPipelineState alloc] initWith:CALL(PIPELINE, m, t, sizeof t, 0) device:v]; if (!p) { NSLog(@"MXE: a Metal pipeline was not made: %s", t); if (e) *e = MXEMetalError(@"MTLRenderPipelineErrorDomain", 3, @(t)); } return p; }
- (id)newRenderPipelineStateWithDescriptor:(MTLRenderPipelineDescriptor *)d error:(NSError **)e {
  MXEFunction *f = [d vertexFunction], *g = [d fragmentFunction]; if (!f) { if (e) *e = MXEMetalError(@"MTLRenderPipelineErrorDomain", 3, @"The pipeline has no vertex function."); return nil; } MXEMetalPipeline m = {0}; m.draws = 1; m.first = code(f); if (g) m.fragment = code(g); m.samples = (uint32_t)[d rasterSampleCount]; m.depth = (uint32_t)[d depthAttachmentPixelFormat]; m.stencil = (uint32_t)[d stencilAttachmentPixelFormat]; m.alpha_to_coverage = [d isAlphaToCoverageEnabled];
  id all = [d colorAttachments]; for (NSUInteger i = 0; i < 8; i++) { MTLRenderPipelineColorAttachmentDescriptor *c = all[i]; m.targets[i] = (MXEMetalTarget){(uint32_t)[c pixelFormat], [c isBlendingEnabled], (uint32_t)[c sourceRGBBlendFactor], (uint32_t)[c destinationRGBBlendFactor], (uint32_t)[c rgbBlendOperation], (uint32_t)[c sourceAlphaBlendFactor], (uint32_t)[c destinationAlphaBlendFactor], (uint32_t)[c alphaBlendOperation], (uint32_t)[c writeMask]}; }
  MTLVertexDescriptor *x = [d vertexDescriptor]; if (x) { id a = [x attributes], l = [x layouts]; for (NSUInteger i = 0; i < 31; i++) { MTLVertexAttributeDescriptor *b = a[i]; m.attributes[i] = (MXEMetalAttribute){(uint32_t)[b format], (uint32_t)[b offset], (uint32_t)[b bufferIndex]}; MTLVertexBufferLayoutDescriptor *o = l[i]; m.layouts[i] = (MXEMetalLayout){(uint32_t)[o stride], (uint32_t)[o stepFunction], (uint32_t)[o stepRate]}; } }
  id p = pipeline(self, &m, e); [p setLabel:[d label]]; return p; }
- (id)newRenderPipelineStateWithDescriptor:(id)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e { if (r) *r = nil; return [self newRenderPipelineStateWithDescriptor:d error:e]; } - (void)newRenderPipelineStateWithDescriptor:(id)d completionHandler:(void (^)(id, NSError *))h { NSError *e = nil; id p = [self newRenderPipelineStateWithDescriptor:d error:&e]; h(p, e); [p release]; }
- (id)newRenderPipelineStateWithTileDescriptor:(MTLTileRenderPipelineDescriptor *)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e { if (r) *r = nil; MXEPipelineState *p = [self newComputePipelineStateWithFunction:[d tileFunction] error:e]; if (p) p->tiles = 1 + [d threadgroupSizeMatchesTileSize]; [p setLabel:[d label]]; return p; }
- (void)newRenderPipelineStateWithTileDescriptor:(id)d options:(NSUInteger)o completionHandler:(void (^)(id, id, NSError *))h { NSError *e = nil; id p = [self newRenderPipelineStateWithTileDescriptor:d options:o reflection:NULL error:&e]; h(p, nil, e); [p release]; }
- (id)newComputePipelineStateWithFunction:(MXEFunction *)f error:(NSError **)e { if (!f) { if (e) *e = MXEMetalError(@"MTLComputePipelineErrorDomain", 3, @"The pipeline has no function."); return nil; } MXEMetalPipeline m = {0}; m.first = code(f); return pipeline(self, &m, e); } - (id)newComputePipelineStateWithFunction:(id)f options:(NSUInteger)o reflection:(id *)r error:(NSError **)e { if (r) *r = nil; return [self newComputePipelineStateWithFunction:f error:e]; }
- (id)newComputePipelineStateWithDescriptor:(MTLComputePipelineDescriptor *)d options:(NSUInteger)o reflection:(id *)r error:(NSError **)e { if (r) *r = nil; return [self newComputePipelineStateWithFunction:[d computeFunction] error:e]; } - (void)newComputePipelineStateWithFunction:(id)f completionHandler:(void (^)(id, NSError *))h { NSError *e = nil; id p = [self newComputePipelineStateWithFunction:f error:&e]; h(p, e); [p release]; }
- (id)newFence { MXEMetalObject *f = [MXEMetalObject new]; f->_device = self; return f; } - (id)newBinaryArchiveWithDescriptor:(id)d error:(NSError **)e { if (e) *e = MXEMetalError(@"MTLBinaryArchiveDomain", 1, @"Archives of functions are not supported."); return nil; }
@end

// Not finished, so programs only see the device if the user asks for it. They draw by other means otherwise.
id MTLCreateSystemDefaultDevice(void) { static MXEDevice *one; static dispatch_once_t o; dispatch_once(&o, ^{ const char *y = getenv("MXE_METAL"); if (!(y && *y == '0') && CALL(OPEN, 0, 0, 0, 0)) one = [MXEDevice new]; }); return one; }
NSArray *MTLCopyAllDevices(void) { id d = MTLCreateSystemDefaultDevice(); return d ? [[NSArray alloc] initWithObjects:d, nil] : [[NSArray alloc] init]; }
// The set of devices never changes, so the observer is never called.
NSString *const MTLDeviceWasAddedNotification = @"MTLDeviceWasAddedNotification", *const MTLDeviceWasRemovedNotification = @"MTLDeviceWasRemovedNotification", *const MTLDeviceRemovalRequestedNotification = @"MTLDeviceRemovalRequestedNotification";
NSArray *MTLCopyAllDevicesWithObserver(id *watcher, void (^told)(id, NSString *)) { if (watcher) *watcher = [[NSObject alloc] init]; return MTLCopyAllDevices(); }
void MTLRemoveDeviceObserver(id watcher) { }
