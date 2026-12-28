// Memory, textures and compiled functions.
#import "mtl.h"

@implementation MXEMetalObject
- (id)heap { return _heap; }
- (NSUInteger)heapOffset { return _heapOffset; }
- (BOOL)isAliasable { return _aliasable; }
- (void)makeAliasable {
  if (!_heap || [(MXEHeap *)_heap type] != 0) return;
  @synchronized (self) {
    if (!_taken) return;
    [_heap _back:_taken at:_heapOffset];
    _taken = 0;
    _aliasable = YES;
  }
}
- (id)initWith:(uint64_t)h device:(id)d { if (!h) { [self release]; return nil; } if ((self = [super init])) { handle = h; _device = [d retain]; } return self; }
- (void)dealloc { if (handle && !_borrowed) CALL(FREE, handle, 0, 0, 0); if (_taken) [_heap _back:_taken at:_heapOffset]; [_heap release]; [_device release]; [_label release]; [super dealloc]; } - (id)device { return _device; }
@end
@implementation MXEBuffer
- (void)dealloc { [_resources release]; void (^done)(void *, NSUInteger) = _done; void *p = _theirs; NSUInteger n = _length; [super dealloc]; if (done) { done(p, n); [done release]; } } - (void *)contents { return _bytes; } - (NSUInteger)length { return _length; } - (uint64_t)gpuAddress { return _address; } - (NSUInteger)allocatedSize { return _length; } - (void)didModifyRange:(NSRange)r { }
- (NSUInteger)resourceOptions { return _options; } - (NSUInteger)storageMode { return _options >> 4 & 15; } - (NSUInteger)cpuCacheMode { return _options & 15; } - (NSUInteger)hazardTrackingMode { return _options >> 8 & 3; } - (NSUInteger)setPurgeableState:(NSUInteger)s { return 2; } - (void)addDebugMarker:(NSString *)m range:(NSRange)r { } - (void)removeAllDebugMarkers { }
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d offset:(NSUInteger)o bytesPerRow:(NSUInteger)r {
  if (_borrowed && (o >= _length || !r || [d height] > (_length - o) / r)) return nil;
  MXEMetalTexture m = MXETextureOf(d); MXETexture *t = [[MXETexture alloc] initWith:CALL(INSIDE, handle, &m, _heapOffset + o, r) device:_device]; if (!t) { NSLog(@"MXE: Metal cannot make a texture in a buffer of kind %u, format %u, %u x %u, at %lu, %lu bytes per row", m.type, m.format, m.width, m.height, (unsigned long)o, (unsigned long)r); return nil; }
  t->made = m; t->_options = _options; t->_buffer = [self retain]; t->_offset = o; t->_row = r; return t;
}
@end
@implementation MXESampler
@end
@implementation MXETexture
- (void)dealloc { [_parent release]; [_buffer release]; [super dealloc]; }
- (NSUInteger)textureType { return made.type; } - (NSUInteger)pixelFormat { return made.format; } - (NSUInteger)width { return made.width; } - (NSUInteger)height { return made.height; } - (NSUInteger)depth { return made.depth; } - (NSUInteger)mipmapLevelCount { return made.mipmaps; } - (NSUInteger)sampleCount { return made.samples; } - (NSUInteger)arrayLength { return made.layers; } - (NSUInteger)usage { return made.usage; }
- (id)parentTexture { return _parent; } - (id)rootResource { return _parent ? [(id)_parent rootResource] : self; } - (NSUInteger)parentRelativeLevel { return _level; } - (NSUInteger)parentRelativeSlice { return _slice; } - (id)buffer { return _buffer; } - (NSUInteger)bufferOffset { return _offset; } - (NSUInteger)bufferBytesPerRow { return _row; } - (void *)iosurface { return NULL; } - (NSUInteger)iosurfacePlane { return 0; } - (BOOL)isFramebufferOnly { return NO; } - (BOOL)isShareable { return NO; } - (BOOL)allowGPUOptimizedContents { return YES; } - (MTLTextureSwizzleChannels)swizzle { return *(MTLTextureSwizzleChannels *)made.swizzle; }
- (NSUInteger)resourceOptions { return _options; } - (NSUInteger)storageMode { return _options >> 4 & 15; } - (NSUInteger)cpuCacheMode { return _options & 15; } - (NSUInteger)hazardTrackingMode { return _options >> 8 & 3; } - (NSUInteger)setPurgeableState:(NSUInteger)s { return 2; } - (NSUInteger)allocatedSize { return (NSUInteger)made.width * made.height * made.depth * made.layers * 4; }
static BOOL move(MXETexture *t, BOOL in, void *p, NSUInteger row, NSUInteger image, MTLRegion r, NSUInteger level, NSUInteger slice) {
  MXEMetalRegion m = {(uint32_t)r.origin.x, (uint32_t)r.origin.y, (uint32_t)r.origin.z, (uint32_t)r.size.width, (uint32_t)r.size.height, (uint32_t)r.size.depth, (uint32_t)level, (uint32_t)slice, p, row, image}; if (t->made.type <= 1) m.row = 0; return in ? CALL(COPY_IN, t->handle, &m, 0, 0) != 0 : CALL(COPY_OUT, t->handle, &m, 0, 0) != 0;
}
- (void)replaceRegion:(MTLRegion)r mipmapLevel:(NSUInteger)l slice:(NSUInteger)s withBytes:(const void *)p bytesPerRow:(NSUInteger)w bytesPerImage:(NSUInteger)i { if (!move(self, YES, (void *)p, w, i, r, l, s)) NSLog(@"MXE: a texture did not take its pixels"); } - (void)replaceRegion:(MTLRegion)r mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)w { [self replaceRegion:r mipmapLevel:l slice:0 withBytes:p bytesPerRow:w bytesPerImage:0]; }
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)w bytesPerImage:(NSUInteger)i fromRegion:(MTLRegion)r mipmapLevel:(NSUInteger)l slice:(NSUInteger)s { if (!move(self, NO, p, w, i, r, l, s)) NSLog(@"MXE: a texture did not hand out its pixels"); } - (void)getBytes:(void *)p bytesPerRow:(NSUInteger)w fromRegion:(MTLRegion)r mipmapLevel:(NSUInteger)l { [self getBytes:p bytesPerRow:w bytesPerImage:0 fromRegion:r mipmapLevel:l slice:0]; }
- (id)newTextureViewWithPixelFormat:(NSUInteger)f textureType:(NSUInteger)t levels:(NSRange)l slices:(NSRange)s swizzle:(MTLTextureSwizzleChannels)w {
  BOOL cube = t == 5 || t == 6; MXEMetalTexture m = made;
  BOOL parentCube = made.type == 5 || made.type == 6;
  if (t == 7 || t == 3 || cube || (t == 2 && (parentCube || made.type == 3))) {
    // Check NSRange before narrowing. A cube has six addressable slices per array entry.
    NSUInteger slices = (NSUInteger)made.layers * (parentCube ? 6 : 1);
    if (l.location >= made.mipmaps || !l.length || l.length > made.mipmaps - l.location ||
        s.location >= slices || !s.length || s.length > slices - s.location) return nil;
    if ((t == 7 && (made.type != 7 || s.location || s.length != 1)) ||
        (t == 2 && s.length != 1) || (t == 5 && s.length != 6) ||
        (t == 6 && s.length % 6)) return nil;
    // The host blits from the view's relative level zero, including for nested views.
    m.width = MAX(1u, made.width >> l.location);
    m.height = MAX(1u, made.height >> l.location);
    if (t == 7) m.depth = MAX(1u, made.depth >> l.location);
  }
  m.type = (uint32_t)t; m.format = (uint32_t)f; m.first_mipmap = (uint32_t)l.location; m.mipmaps = (uint32_t)l.length; m.first_layer = (uint32_t)s.location; m.layers = (uint32_t)(cube ? s.length / 6 : s.length); memcpy(m.swizzle, &w, 4); MXETexture *v = [[MXETexture alloc] initWith:CALL(VIEW, handle, &m, 0, 0) device:_device]; if (!v) return nil;
  v->made = m; v->made.first_mipmap = v->made.first_layer = 0; v->made.width = MAX(1u, made.width >> l.location); v->made.height = MAX(1u, made.height >> l.location); v->_parent = [self retain]; v->_level = l.location; v->_slice = s.location; v->_options = _options; return v; }
- (id)newTextureViewWithPixelFormat:(NSUInteger)f textureType:(NSUInteger)t levels:(NSRange)l slices:(NSRange)s { return [self newTextureViewWithPixelFormat:f textureType:t levels:l slices:s swizzle:*(MTLTextureSwizzleChannels *)made.swizzle]; } - (id)newTextureViewWithPixelFormat:(NSUInteger)f { return [self newTextureViewWithPixelFormat:f textureType:made.type levels:NSMakeRange(0, made.mipmaps) slices:NSMakeRange(0, made.layers * (made.type == 5 || made.type == 6 ? 6 : 1))]; }
@end

@implementation MXEFunction
- (void)dealloc { [_arguments release]; [_children release]; [_code release]; [_name release]; [_constants release]; [super dealloc]; } - (NSString *)name { return _name; } - (NSUInteger)functionType { return _type; } - (NSUInteger)options { return 0; } - (NSDictionary *)functionConstantsDictionary { return _constants ? _constants : @{}; } - (NSArray *)vertexAttributes { return nil; } - (NSArray *)stageInputAttributes { return nil; } - (NSUInteger)patchType { return 0; } - (NSInteger)patchControlPointCount { return -1; }
@end
// A .metallib: a head with the places of a list of functions and of their code.
static uint64_t number(const uint8_t *p, int n) { uint64_t v = 0; memcpy(&v, p, (size_t)n); return v; }
@implementation MXELibrary
- (id)initWithBytes:(NSData *)d device:(id)v error:(NSError **)e {
  if (!(self = [super init])) return nil; _device = [v retain]; _functions = [NSMutableDictionary new]; const uint8_t *b = [d bytes]; uint64_t size = [d length], list = 0, code = 0, bytes = 0; BOOL good = size >= 88 && !memcmp(b, "MTLB", 4);
  if (good) { list = number(b + 24, 8); code = number(b + 72, 8); bytes = number(b + 80, 8); good = list <= size - 4 && code <= size && bytes <= size - code; } uint64_t n = good ? number(b + list, 4) : 0, p = list + 4;
  for (uint64_t i = 0; good && i < n; i++) {
    if (p > size - 4) { good = NO; break; } uint64_t end = p + number(b + p, 4), q = p + 4; if (end > size || end <= q) { good = NO; break; } NSString *name = nil; uint64_t type = 0, length = 0, at = 0;
    while (q + 6 <= end && memcmp(b + q, "ENDT", 4)) { uint64_t l = number(b + q + 4, 2); const uint8_t *k = b + q, *x = b + q + 6; if (q + 6 + l > end) break; if (!memcmp(k, "NAME", 4) && l) name = [[[NSString alloc] initWithBytes:x length:strnlen((const char *)x, l) encoding:NSUTF8StringEncoding] autorelease]; else if (!memcmp(k, "TYPE", 4) && l) type = x[0]; else if (!memcmp(k, "MDSZ", 4) && l >= 8) length = number(x, 8); else if (!memcmp(k, "OFFT", 4) && l >= 24) at = number(x + 16, 8); q += 6 + l; }
    p = end; if (!name || at > bytes || length > bytes - at) { good = NO; break; } MXEFunction *f = [MXEFunction new]; f->_device = [v retain]; f->_name = [name copy]; f->_type = type + 1; f->_code = [[NSData alloc] initWithBytes:b + code + at length:length]; [_functions setObject:f forKey:name]; [f release];
  }
  if (!good) { if (e) *e = MXEMetalError(@"MTLLibraryErrorDomain", 1, @"This is not a library of Metal functions."); [self release]; return nil; } return self;
}
- (void)dealloc { [_functions release]; [_constants release]; [_source release]; [_options release]; [super dealloc]; } - (NSArray *)functionNames { return [_functions allKeys]; } - (NSUInteger)type { return 0; } - (NSString *)installName { return nil; }
- (id)newFunctionWithName:(NSString *)n {
  id f = n ? [_functions objectForKey:n] : nil; if (!f) { NSArray *all = [[_functions allKeys] sortedArrayUsingSelector:@selector(compare:)]; NSLog(@"MXE: no Metal function %@ in a library of %lu: %@", n, (unsigned long)[all count], [[all subarrayWithRange:NSMakeRange(0, MIN([all count], 12u))] componentsJoinedByString:@" "]); } return [f retain];
}
- (id)newFunctionWithName:(NSString *)n constantValues:(id)c error:(NSError **)e {
  if (e) *e = nil; if (!n || ![_functions objectForKey:n]) { if (e) *e = MXEMetalError(@"MTLLibraryErrorDomain", 5, [NSString stringWithFormat:@"There is no function %@.", n]); return nil; }
  if (_source && c) return [self _function:n values:c error:e]; return [self newFunctionWithName:n];
}
- (void)newFunctionWithName:(NSString *)n constantValues:(id)c completionHandler:(void (^)(id, NSError *))h {
  h = [h copy]; n = [n copy]; c = [c copy]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ @autoreleasepool { NSError *e = nil; id f = [self newFunctionWithName:n constantValues:c error:&e]; h(f, e); [f release]; [h release]; [n release]; [c release]; } });
}
@end
@implementation MXEPipelineState
- (void)dealloc { [_bindings[0] release]; [_bindings[1] release]; [super dealloc]; }
- (NSUInteger)maxTotalThreadsPerThreadgroup { return 1024; } - (NSUInteger)threadExecutionWidth { return 32; } - (NSUInteger)staticThreadgroupMemoryLength { return 0; } - (BOOL)supportIndirectCommandBuffers { return _indirect; } - (NSUInteger)maxTotalThreadsPerThreadgroupForTile { return 1024; } - (BOOL)threadgroupSizeMatchesTileSize { return tiles == 2; } - (NSUInteger)imageblockSampleLength { return 0; }
@end
@implementation MXEDepthState
@end
