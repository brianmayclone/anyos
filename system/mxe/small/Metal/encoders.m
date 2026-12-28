// Queues, command buffers and the encoders that fill them.
#import "mtl.h"
@interface NSObject (Drawable)
- (void)present; - (id)texture;
@end

@implementation MXECommandQueue
- (void)dealloc { if (_after) dispatch_release(_after); if (_before) dispatch_release(_before); [super dealloc]; } - (id)commandBuffer { return [[[MXECommandBuffer alloc] initWithQueue:self] autorelease]; } - (id)commandBufferWithUnretainedReferences { return [self commandBuffer]; } - (id)commandBufferWithDescriptor:(id)d { return [self commandBuffer]; } - (void)insertDebugCaptureBoundary { }
@end
@interface MXEEventStep : NSObject {
@public
  MXEEvent *event;
  uint64_t value, commands;
  BOOL signal;
}
@end
@implementation MXEEventStep
- (void)dealloc {
  if (commands) CALL(FREE, commands, 0, 0, 0);
  [event release];
  [super dealloc];
}
@end

@implementation MXECommandBuffer
- (id)initWithQueue:(MXECommandQueue *)q { if ((self = [super initWith:CALL(COMMANDS, 0, 0, 0, 0) device:q->_device])) { _queue = [q retain]; _kept = [NSMutableArray new]; _scheduled = [NSMutableArray new]; _completed = [NSMutableArray new]; _shown = [NSMutableArray new]; _done = dispatch_group_create(); dispatch_group_enter(_done); } return self; }
- (void)dealloc { if (_status < 2) dispatch_group_leave(_done); dispatch_release(_done); [_queue release]; [_scheduled release]; [_completed release]; [_shown release]; [_steps release]; [_surfaces release]; if (handle) CALL(FREE, handle, 0, 0, 0); handle = 0; [_kept release]; [super dealloc]; }
- (void)keep:(id)o { if (o && [_kept lastObject] != o) [_kept addObject:o]; } - (id)commandQueue { return _queue; } - (BOOL)retainedReferences { return YES; } - (NSUInteger)status { return _status; } - (NSError *)error { return _status == 5 ? MXEMetalError(@"MTLCommandBufferErrorDomain", 1, @"The graphics driver did not accept every command.") : nil; }
- (void)addScheduledHandler:(void (^)(id))h { h = [h copy]; [_scheduled addObject:h]; [h release]; } - (void)addCompletedHandler:(void (^)(id))h { h = [h copy]; [_completed addObject:h]; [h release]; } - (void)presentDrawable:(id)d { if (d) [_shown addObject:d]; } - (void)presentDrawable:(id)d atTime:(CFTimeInterval)t { [self presentDrawable:d]; } - (void)presentDrawable:(id)d afterMinimumDuration:(CFTimeInterval)t { [self presentDrawable:d]; }
- (void)enqueue { if (!_status) _status = 1; }
// An event belongs between encoders. Finish the preceding Vulkan work
// before publishing its signal. Never put an unsatisfied wait on the one
// Vulkan queue shared by all Metal queues: another queue may signal it.
- (void)_event:(MXEEvent *)event value:(uint64_t)value signal:(BOOL)signal {
  if (!event || _status >= 2 || _failed) return;
  if (!_steps) _steps = [NSMutableArray new];
  MXEEventStep *step = [MXEEventStep new];
  step->event = [event retain];
  step->value = value;
  step->signal = signal;
  // A signal also orders previously submitted buffers on this queue.
  // A leading wait needs no empty submit.
  if (_open || signal) {
    uint64_t next = CALL(COMMANDS, 0, 0, 0, 0);
    if (!next) { _failed = YES; [step release]; return; }
    step->commands = handle;
    handle = next;
    _open = NO;
  }
  [_steps addObject:step];
  [step release];
}
- (void)encodeSignalEvent:(id)e value:(uint64_t)v { [self _event:e value:v signal:YES]; }
- (void)encodeWaitForEvent:(id)e value:(uint64_t)v { [self _event:e value:v signal:NO]; }

- (BOOL)_submit:(uint64_t)commands {
  BOOL sent = !_failed && CALL(COMMIT, commands, 0, 0, 0) != 0;
  if (_status == 2) {
    _status = 3;
    for (void (^h)(id) in _scheduled) h(self);
  }
  return sent;
}
- (void)_step:(MXEEventStep *)step {
  if (_failed) return;
  if (step->commands && (![self _submit:step->commands] || CALL(WAIT, step->commands, UINT64_MAX, 0, 0) != 1)) {
    _failed = YES;
    return;
  }
  if (step->signal) {
    [step->event setSignaledValue:step->value];
  } else if ([step->event signaledValue] < step->value) {
    // The listener rechecks the value under the event lock. Suspending
    // this serial queue leaves workers available to run the producer.
    dispatch_queue_t pending = _queue->_before;
    dispatch_suspend(pending);
    [step->event notifyListener:[MTLSharedEventListener sharedListener] atValue:step->value
                         block:^(id event, uint64_t value) { dispatch_resume(pending); }];
  }
}
- (void)commit {
  if (_status >= 2) return; _status = 2; [self retain];
  for (id o in _kept) if ([o isKindOfClass:[MXETexture class]]) { MXETexture *t = o; while (t->_parent) t = t->_parent; if (t->_buffer && t->_buffer->_surface) { if (!_surfaces) _surfaces = [NSMutableArray new]; if ([_surfaces indexOfObjectIdenticalTo:t->_buffer] == NSNotFound) [_surfaces addObject:t->_buffer]; } }
  if (_surfaces) MXESurfacesBegin(_surfaces);
  @synchronized(_queue) {
    if ([_steps count] && !_queue->_before) _queue->_before = dispatch_queue_create("anyos.mxe.metal.wait", NULL);
    if (!_queue->_before) { [self _send]; return; }
    // Append every step together so later commits cannot pass a wait.
    for (MXEEventStep *step in _steps)
      dispatch_async(_queue->_before, ^{ @autoreleasepool { [self _step:step]; } });
    dispatch_async(_queue->_before, ^{ @autoreleasepool { [self _send]; } });
  }
}
- (void)_send {
  BOOL sent = [self _submit:handle];
  dispatch_async(_queue->_after, ^{
    NSAutoreleasePool *p = [NSAutoreleasePool new];
    uint64_t r = sent ? CALL(WAIT, handle, UINT64_MAX, 0, 0) : 2;
    if (_surfaces) MXESurfacesEnd(_surfaces);
    for (id d in _shown) [d present];
    _status = r == 1 ? 4 : 5;
    for (void (^h)(id) in _completed) h(self);
    [_completed removeAllObjects];
    dispatch_group_leave(_done);
    [p release];
    [self release];
  });
}
- (void)waitUntilScheduled { } - (void)waitUntilCompleted { if (_status >= 2) dispatch_group_wait(_done, DISPATCH_TIME_FOREVER); } - (CFTimeInterval)GPUStartTime { return 0; } - (CFTimeInterval)GPUEndTime { return 0; } - (CFTimeInterval)kernelStartTime { return 0; } - (CFTimeInterval)kernelEndTime { return 0; } - (void)pushDebugGroup:(NSString *)s { } - (void)popDebugGroup { }
- (id)renderCommandEncoderWithDescriptor:(MTLRenderPassDescriptor *)p { return [[[MXERenderEncoder alloc] initWithCommands:self pass:p] autorelease]; } - (id)computeCommandEncoder { return [[[MXEComputeEncoder alloc] initWithCommands:self] autorelease]; } - (id)computeCommandEncoderWithDispatchType:(NSUInteger)t { return [self computeCommandEncoder]; } - (id)computeCommandEncoderWithDescriptor:(id)d { return [self computeCommandEncoder]; } - (id)blitCommandEncoder { return [[[MXEBlitEncoder alloc] initWithCommands:self] autorelease]; } - (id)blitCommandEncoderWithDescriptor:(id)d { return [self blitCommandEncoder]; }
@end

@implementation MXEEncoder
- (id)initWithCommands:(MXECommandBuffer *)c { if ((self = [super init])) { c->_open = YES; _commands = [c retain]; _device = [c->_device retain]; } return self; } - (void)dealloc { [_commands release]; [super dealloc]; }
- (void)endEncoding { } - (void)insertDebugSignpost:(NSString *)s { } - (void)pushDebugGroup:(NSString *)s { } - (void)popDebugGroup { }
- (void)updateFence:(id)f {
  if (f) { [_commands keep:f]; CALL(FENCE, 0, _commands->handle, f, 1); }
}
- (void)waitForFence:(id)f {
  if (f) { [_commands keep:f]; CALL(FENCE, 0, _commands->handle, f, 0); }
}
- (void)useResource:(id)r usage:(NSUInteger)u { [_commands keep:r]; } - (void)useResources:(const id *)r count:(NSUInteger)n usage:(NSUInteger)u { for (NSUInteger i = 0; i < n; i++) [_commands keep:r[i]]; }
- (void)useHeap:(MXEHeap *)heap {
  if (![heap isKindOfClass:[MXEHeap class]] || heap->_device != _device) return;
  // Nested argument tables can reference resources with no direct binding.
  // Keep the live views for address lookup and through command completion.
  for (MXEMetalObject *resource in [heap _liveResources])
    if (!resource->_aliasable) [_commands keep:resource];
}
- (void)useHeaps:(const id *)heaps count:(NSUInteger)n {
  for (NSUInteger i = 0; heaps && i < n; i++) [self useHeap:heaps[i]];
}
- (void)memoryBarrierWithScope:(NSUInteger)s { } - (void)memoryBarrierWithResources:(const id *)r count:(NSUInteger)n { }
@end

// Heap views share one Vulkan buffer. The public offsets are view-relative.
static MXEMetalSlot SLOT(MXEBuffer *b, NSUInteger o) {
  if (!b || (b->_borrowed && o >= b->_length)) return (MXEMetalSlot){0,0};
  return (MXEMetalSlot){b->handle, b->_heapOffset + o};
}
static BOOL fitsView(MXEBuffer *b, NSUInteger o, NSUInteger n) {
  return b && (!b->_borrowed || (o <= b->_length && n <= b->_length - o));
}
@implementation MXEBlitEncoder
static void copies(MXEEncoder *e, MXEMetalCopy m, id a, id b) { [e->_commands keep:a]; [e->_commands keep:b]; CALL(COPY, e->_commands->handle, &m, 0, 0); }
#define THREE(p, x, y, z) p[0] = (uint32_t)(x); p[1] = (uint32_t)(y); p[2] = (uint32_t)(z)
- (void)copyFromBuffer:(MXEBuffer *)a sourceOffset:(NSUInteger)o toBuffer:(MXEBuffer *)b destinationOffset:(NSUInteger)p size:(NSUInteger)n { if (!fitsView(a, o, n) || !fitsView(b, p, n)) return; MXEMetalCopy m = {MXE_COPY_BUFFER}; m.from = SLOT(a, o); m.to = SLOT(b, p); m.bytes = n; copies(self, m, a, b); } - (void)fillBuffer:(MXEBuffer *)b range:(NSRange)r value:(uint8_t)v { if (!fitsView(b, r.location, r.length)) return; MXEMetalCopy m = {MXE_COPY_FILL, v}; m.to = SLOT(b, r.location); m.bytes = r.length; copies(self, m, b, nil); }
- (void)copyFromBuffer:(MXEBuffer *)a sourceOffset:(NSUInteger)o sourceBytesPerRow:(NSUInteger)r sourceBytesPerImage:(NSUInteger)i sourceSize:(MTLSize)s toTexture:(MXETexture *)t destinationSlice:(NSUInteger)l destinationLevel:(NSUInteger)v destinationOrigin:(MTLOrigin)p options:(NSUInteger)w { MXEMetalCopy m = {MXE_COPY_IN}; m.from = SLOT(a, o); m.row = r; m.image = s.depth > 1 ? i : 0; m.to_texture = t->handle; THREE(m.size, s.width, s.height, s.depth); THREE(m.to_at, p.x, p.y, p.z); m.to_mipmap = (uint32_t)v; m.to_layer = (uint32_t)l; copies(self, m, a, t); }
- (void)copyFromBuffer:(MXEBuffer *)a sourceOffset:(NSUInteger)o sourceBytesPerRow:(NSUInteger)r sourceBytesPerImage:(NSUInteger)i sourceSize:(MTLSize)s toTexture:(MXETexture *)t destinationSlice:(NSUInteger)l destinationLevel:(NSUInteger)v destinationOrigin:(MTLOrigin)p { [self copyFromBuffer:a sourceOffset:o sourceBytesPerRow:r sourceBytesPerImage:i sourceSize:s toTexture:t destinationSlice:l destinationLevel:v destinationOrigin:p options:0]; }
- (void)copyFromTexture:(MXETexture *)t sourceSlice:(NSUInteger)l sourceLevel:(NSUInteger)v sourceOrigin:(MTLOrigin)p sourceSize:(MTLSize)s toBuffer:(MXEBuffer *)b destinationOffset:(NSUInteger)o destinationBytesPerRow:(NSUInteger)r destinationBytesPerImage:(NSUInteger)i options:(NSUInteger)w { MXEMetalCopy m = {MXE_COPY_OUT}; m.to = SLOT(b, o); m.row = r; m.image = s.depth > 1 ? i : 0; m.from_texture = t->handle; THREE(m.size, s.width, s.height, s.depth); THREE(m.from_at, p.x, p.y, p.z); m.from_mipmap = (uint32_t)v; m.from_layer = (uint32_t)l; copies(self, m, t, b); }
- (void)copyFromTexture:(MXETexture *)t sourceSlice:(NSUInteger)l sourceLevel:(NSUInteger)v sourceOrigin:(MTLOrigin)p sourceSize:(MTLSize)s toBuffer:(MXEBuffer *)b destinationOffset:(NSUInteger)o destinationBytesPerRow:(NSUInteger)r destinationBytesPerImage:(NSUInteger)i { [self copyFromTexture:t sourceSlice:l sourceLevel:v sourceOrigin:p sourceSize:s toBuffer:b destinationOffset:o destinationBytesPerRow:r destinationBytesPerImage:i options:0]; }
- (void)copyFromTexture:(MXETexture *)a sourceSlice:(NSUInteger)l sourceLevel:(NSUInteger)v sourceOrigin:(MTLOrigin)p sourceSize:(MTLSize)s toTexture:(MXETexture *)b destinationSlice:(NSUInteger)k destinationLevel:(NSUInteger)w destinationOrigin:(MTLOrigin)q { MXEMetalCopy m = {MXE_COPY_TEXTURE}; m.from_texture = a->handle; m.to_texture = b->handle; THREE(m.size, s.width, s.height, s.depth); THREE(m.from_at, p.x, p.y, p.z); THREE(m.to_at, q.x, q.y, q.z); m.from_mipmap = (uint32_t)v; m.from_layer = (uint32_t)l; m.to_mipmap = (uint32_t)w; m.to_layer = (uint32_t)k; copies(self, m, a, b); }
- (void)copyFromTexture:(MXETexture *)a toTexture:(MXETexture *)b { for (uint32_t l = 0; l < MIN(a->made.mipmaps, b->made.mipmaps); l++) for (uint32_t i = 0, n = a->made.layers * (a->made.type == 5 || a->made.type == 6 ? 6 : 1); i < n; i++) [self copyFromTexture:a sourceSlice:i sourceLevel:l sourceOrigin:(MTLOrigin){0, 0, 0} sourceSize:(MTLSize){MAX(1u, a->made.width >> l), MAX(1u, a->made.height >> l), MAX(1u, a->made.depth >> l)} toTexture:b destinationSlice:i destinationLevel:l destinationOrigin:(MTLOrigin){0, 0, 0}]; }
- (void)generateMipmapsForTexture:(MXETexture *)t { MXEMetalCopy m = {MXE_COPY_MIPMAPS}; m.to_texture = t->handle; copies(self, m, t, nil); } - (void)synchronizeResource:(id)r { } - (void)synchronizeTexture:(id)t slice:(NSUInteger)s level:(NSUInteger)l { } - (void)optimizeContentsForGPUAccess:(id)t { } - (void)optimizeContentsForCPUAccess:(id)t { }
@end

@implementation MXEStateEncoder
static MXEMetalStage *stage(MXEStateEncoder *e, int s) { return s < 2 ? &e->_state.stages[s] : &e->_tiles; }  // vertex or kernel, fragment, tile
static void put_offset(MXEStateEncoder *e, int s, NSUInteger o, NSUInteger i) {
  if (i > 30) return;
  MXEBuffer *b = e->_args.buffers[s][i];
  if (b) stage(e, s)->buffers[i] = SLOT(b, o);
  else stage(e, s)->buffers[i].offset = o;
}
static void put_buffer(MXEStateEncoder *e, int s, MXEBuffer *b, NSUInteger o, NSUInteger i) { if (i > 30) return; [e->_commands keep:b]; e->_args.buffers[s][i] = b; stage(e, s)->buffers[i] = SLOT(b, o); }
static void put_bytes(MXEStateEncoder *e, int s, const void *p, NSUInteger n, NSUInteger i) { if (i <= 30) e->_args.buffers[s][i] = nil; if (i <= 30) CALL(BYTES, e->_commands->handle, p, n, &stage(e, s)->buffers[i]); }
static void put_texture(MXEStateEncoder *e, int s, MXETexture *t, NSUInteger i) { if (i > 127) return; [e->_commands keep:t]; stage(e, s)->textures[i] = t ? t->handle : 0; } static void put_sampler(MXEStateEncoder *e, int s, MXEMetalObject *x, NSUInteger i) { if (i > 15) return; [e->_commands keep:x]; stage(e, s)->samplers[i] = x ? x->handle : 0; }
@end
// The same calls for a kernel, a vertex function and a fragment function.
#define BINDS(Name, s) \
- (void)set##Name##Buffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i { put_buffer(self, s, b, o, i); } - (void)set##Name##BufferOffset:(NSUInteger)o atIndex:(NSUInteger)i { put_offset(self, s, o, i); } - (void)set##Name##Bytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i { put_bytes(self, s, p, n, i); } \
- (void)set##Name##Buffers:(const id *)b offsets:(const NSUInteger *)o withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_buffer(self, s, b[i], o[i], r.location + i); } - (void)set##Name##Texture:(id)t atIndex:(NSUInteger)i { put_texture(self, s, t, i); } - (void)set##Name##Textures:(const id *)t withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_texture(self, s, t[i], r.location + i); } \
- (void)set##Name##SamplerState:(id)x atIndex:(NSUInteger)i { put_sampler(self, s, x, i); } - (void)set##Name##SamplerStates:(const id *)x withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_sampler(self, s, x[i], r.location + i); } - (void)set##Name##SamplerState:(id)x lodMinClamp:(float)a lodMaxClamp:(float)b atIndex:(NSUInteger)i { put_sampler(self, s, x, i); }

@implementation MXEComputeEncoder
- (void)setBufferOffset:(NSUInteger)o atIndex:(NSUInteger)i { put_offset(self, 0, o, i); } - (NSUInteger)dispatchType { return 0; }
- (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i { put_buffer(self, 0, b, o, i); } - (void)setBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i { put_bytes(self, 0, p, n, i); } - (void)setBuffers:(const id *)b offsets:(const NSUInteger *)o withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_buffer(self, 0, b[i], o[i], r.location + i); }
- (void)setTexture:(id)t atIndex:(NSUInteger)i { put_texture(self, 0, t, i); } - (void)setTextures:(const id *)t withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_texture(self, 0, t[i], r.location + i); } - (void)setSamplerState:(id)x atIndex:(NSUInteger)i { put_sampler(self, 0, x, i); } - (void)setSamplerStates:(const id *)x withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) put_sampler(self, 0, x[i], r.location + i); }
- (void)setComputePipelineState:(MXEPipelineState *)p { _args.pipeline = p; _indirect = p && p->_indirect; [_commands keep:p]; _state.pipeline = p ? p->handle : 0; } - (void)setThreadgroupMemoryLength:(NSUInteger)n atIndex:(NSUInteger)i { if (i <= 30) _state.group_memory[i] = (uint32_t)n; }
static void run(MXEComputeEncoder *e, MTLSize t, MTLSize g, MXEBuffer *b, NSUInteger o) { MXEMetalDispatch d = {{(uint32_t)t.width, (uint32_t)t.height, (uint32_t)t.depth}, {(uint32_t)g.width, (uint32_t)g.height, (uint32_t)g.depth}, SLOT(b, o)}; [e->_commands keep:b]; MXEMetalState scratch; CALL(DISPATCH, e->_commands->handle, MXEBoundState(e, &scratch), &d, 0); }
- (void)setImageblockWidth:(NSUInteger)w height:(NSUInteger)h { _state.block[0] = (uint32_t)w; _state.block[1] = (uint32_t)h; }
- (void)dispatchThreads:(MTLSize)t threadsPerThreadgroup:(MTLSize)g { run(self, t, g, nil, 0); } - (void)dispatchThreadgroups:(MTLSize)n threadsPerThreadgroup:(MTLSize)g { run(self, (MTLSize){n.width * g.width, n.height * g.height, n.depth * g.depth}, g, nil, 0); } - (void)dispatchThreadgroupsWithIndirectBuffer:(id)b indirectBufferOffset:(NSUInteger)o threadsPerThreadgroup:(MTLSize)g { run(self, (MTLSize){1, 1, 1}, g, b, o); }
@end

@implementation MXERenderEncoder { MXEDepthState *_depth; BOOL _ended; uint32_t _refs[2], _tile[2]; uint64_t _kernel; }
static MXEMetalAttachment attachment(MXERenderEncoder *e, MTLRenderPassAttachmentDescriptor *a) {
  MXEMetalAttachment m = {0}; MXETexture *t = [a texture], *r = [a resolveTexture]; if (!t) return m; [e->_commands keep:t]; [e->_commands keep:r]; m.texture = t->handle; m.resolve = r ? r->handle : 0; m.load = (uint32_t)[a loadAction]; m.store = (uint32_t)[a storeAction]; m.mipmap = (uint32_t)[a level]; m.layer = (uint32_t)[a slice]; m.resolve_mipmap = (uint32_t)[a resolveLevel]; m.resolve_layer = (uint32_t)[a resolveSlice]; MTLClearColor c = [a clearColor]; memcpy(m.clear, &c, sizeof c); return m;
}
- (id)initWithCommands:(MXECommandBuffer *)c pass:(MTLRenderPassDescriptor *)p {
  if (!(self = [super initWithCommands:c])) return nil; MXEMetalPass m = {0}; id all = [p colorAttachments]; for (NSUInteger i = 0; i < 8; i++) m.targets[i] = attachment(self, all[i]); m.depth = attachment(self, [p depthAttachment]); m.depth.clear[0] = [[p depthAttachment] clearDepth]; m.stencil = attachment(self, [p stencilAttachment]); m.stencil.clear[0] = [(MTLRenderPassAttachmentDescriptor *)[p stencilAttachment] clearStencil];
  m.width = (uint32_t)[p renderTargetWidth]; m.height = (uint32_t)[p renderTargetHeight]; m.layers = (uint32_t)[p renderTargetArrayLength]; _tile[0] = [p tileWidth] ? (uint32_t)[p tileWidth] : 32; _tile[1] = [p tileHeight] ? (uint32_t)[p tileHeight] : 32; _state.depth_compare = 7; if (!CALL(PASS, c->handle, &m, 0, 0)) NSLog(@"MXE: Metal cannot draw into these textures"); return self;
}
- (void)endEncoding { if (_ended) return; _ended = YES; CALL(PASS_END, _commands->handle, 0, 0, 0); } - (void)dealloc { [self endEncoding]; [_depth release]; [super dealloc]; }
BINDS(Vertex, 0) BINDS(Fragment, 1) BINDS(Tile, 2)
- (NSUInteger)tileWidth { return _tile[0]; } - (NSUInteger)tileHeight { return _tile[1]; } - (void)setThreadgroupMemoryLength:(NSUInteger)n offset:(NSUInteger)o atIndex:(NSUInteger)i { if (i <= 30) _state.group_memory[i] = (uint32_t)n; }
- (void)dispatchThreadsPerTile:(MTLSize)t {
  MXEMetalState m = {0}; m.pipeline = _kernel; m.stages[0] = _tiles; memcpy(m.group_memory, _state.group_memory, sizeof m.group_memory); memcpy(m.block, _tile, sizeof m.block); uint32_t threads[] = {(uint32_t)t.width, (uint32_t)t.height}; CALL(TILES, _commands->handle, &m, threads, 0);
}
- (void)setRenderPipelineState:(MXEPipelineState *)p { [_commands keep:p]; if (p && p->tiles) _kernel = p->handle; else { _args.pipeline = p; _indirect = p && p->_indirect; _state.pipeline = p ? p->handle : 0; } } - (void)setViewport:(MTLViewport)v { memcpy(_state.viewport, &v, sizeof v); } - (void)setViewports:(const MTLViewport *)v count:(NSUInteger)n { if (n) [self setViewport:*v]; } - (void)setScissorRect:(MTLScissorRect)r { uint32_t s[] = {(uint32_t)r.x, (uint32_t)r.y, (uint32_t)r.width, (uint32_t)r.height}; memcpy(_state.scissor, s, sizeof s); } - (void)setScissorRects:(const MTLScissorRect *)r count:(NSUInteger)n { if (n) [self setScissorRect:*r]; }
- (void)setFrontFacingWinding:(NSUInteger)w { _state.winding = (uint32_t)w; } - (void)setCullMode:(NSUInteger)m { _state.cull = (uint32_t)m; } - (void)setDepthClipMode:(NSUInteger)m { _state.clamps = (uint32_t)m; } - (void)setTriangleFillMode:(NSUInteger)m { _state.lines = (uint32_t)m; } - (void)setDepthBias:(float)b slopeScale:(float)s clamp:(float)c { _state.bias = b; _state.slope = s; _state.bias_clamp = c; } - (void)setBlendColorRed:(float)r green:(float)g blue:(float)b alpha:(float)a { float c[] = {r, g, b, a}; memcpy(_state.blend, c, sizeof c); }
static void stencil(MXERenderEncoder *e) { MXEDepthState *s = e->_depth; e->_state.depth_compare = s ? s->compare : 7; e->_state.depth_write = s ? s->write : 0; e->_state.stencil_on = s ? s->tested : 0; if (s) { e->_state.front = s->front; e->_state.back = s->back; } e->_state.front.reference = e->_refs[0]; e->_state.back.reference = e->_refs[1]; }
- (void)setDepthStencilState:(MXEDepthState *)s { [s retain]; [_depth release]; _depth = s; stencil(self); } - (void)setStencilReferenceValue:(uint32_t)v { _refs[0] = _refs[1] = v; stencil(self); } - (void)setStencilFrontReferenceValue:(uint32_t)f backReferenceValue:(uint32_t)b { _refs[0] = f; _refs[1] = b; stencil(self); } - (void)setVisibilityResultMode:(NSUInteger)m offset:(NSUInteger)o { } - (void)setColorStoreAction:(NSUInteger)a atIndex:(NSUInteger)i { } - (void)setDepthStoreAction:(NSUInteger)a { } - (void)setStencilStoreAction:(NSUInteger)a { } - (void)textureBarrier { }
- (void)useHeap:(id)heap stages:(NSUInteger)stages { [self useHeap:heap]; }
- (void)useHeaps:(const id *)heaps count:(NSUInteger)n stages:(NSUInteger)stages { [self useHeaps:heaps count:n]; }
- (void)useResource:(id)r usage:(NSUInteger)u stages:(NSUInteger)s { [_commands keep:r]; } - (void)useResources:(const id *)r count:(NSUInteger)n usage:(NSUInteger)u stages:(NSUInteger)s { [self useResources:r count:n usage:u]; } - (void)memoryBarrierWithScope:(NSUInteger)s afterStages:(NSUInteger)a beforeStages:(NSUInteger)b { }
static void draws(MXERenderEncoder *e, MXEMetalDraw d, id a, id b) { [e->_commands keep:a]; [e->_commands keep:b]; MXEMetalState scratch; CALL(DRAW, e->_commands->handle, MXEBoundState(e, &scratch), &d, 0); }
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n instanceCount:(NSUInteger)c baseInstance:(NSUInteger)b { draws(self, (MXEMetalDraw){(uint32_t)p, 0, (uint32_t)s, (uint32_t)n, (uint32_t)c, (uint32_t)b, 0, 0, {0, 0}, {0, 0}}, nil, nil); } - (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n instanceCount:(NSUInteger)c { [self drawPrimitives:p vertexStart:s vertexCount:n instanceCount:c baseInstance:0]; } - (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n { [self drawPrimitives:p vertexStart:s vertexCount:n instanceCount:1 baseInstance:0]; }
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c baseVertex:(NSInteger)v baseInstance:(NSUInteger)b { draws(self, (MXEMetalDraw){(uint32_t)p, (uint32_t)t, 0, (uint32_t)n, (uint32_t)c, (uint32_t)b, (int32_t)v, 1, SLOT(i, o), {0, 0}}, i, nil); }
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c { [self drawIndexedPrimitives:p indexCount:n indexType:t indexBuffer:i indexBufferOffset:o instanceCount:c baseVertex:0 baseInstance:0]; } - (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o { [self drawIndexedPrimitives:p indexCount:n indexType:t indexBuffer:i indexBufferOffset:o instanceCount:1 baseVertex:0 baseInstance:0]; }
- (void)drawPrimitives:(NSUInteger)p indirectBuffer:(MXEBuffer *)b indirectBufferOffset:(NSUInteger)o { draws(self, (MXEMetalDraw){(uint32_t)p, 0, 0, 0, 0, 0, 0, 0, {0, 0}, SLOT(b, o)}, b, nil); } - (void)drawIndexedPrimitives:(NSUInteger)p indexType:(NSUInteger)t indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o indirectBuffer:(MXEBuffer *)b indirectBufferOffset:(NSUInteger)q { draws(self, (MXEMetalDraw){(uint32_t)p, (uint32_t)t, 0, 0, 0, 0, 0, 1, SLOT(i, o), SLOT(b, q)}, i, b); }
@end
