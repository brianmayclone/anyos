// SPDX-License-Identifier: MIT
// CPU-recorded render and compute ICBs. Expand commands while encoding, so changing a
// slot later does not change submissions already sent to the Vulkan backend.
#import "mtl.h"

enum { Draw = 1, Indexed = 2, Groups = 1 << 5, Threads = 1 << 6, MaxBindings = 31 };
@interface MTLIndirectCommandBufferDescriptor : NSObject <NSCopying>
@property NSUInteger commandTypes, maxKernelBufferBindCount, maxVertexBufferBindCount, maxFragmentBufferBindCount;
@property BOOL inheritPipelineState, inheritBuffers;
@end
@implementation MTLIndirectCommandBufferDescriptor
- (id)copyWithZone:(NSZone *)zone {
  MTLIndirectCommandBufferDescriptor *d = [MTLIndirectCommandBufferDescriptor new];
  d.commandTypes = _commandTypes; d.maxKernelBufferBindCount = _maxKernelBufferBindCount;
  d.maxVertexBufferBindCount = _maxVertexBufferBindCount; d.maxFragmentBufferBindCount = _maxFragmentBufferBindCount;
  d.inheritPipelineState = _inheritPipelineState; d.inheritBuffers = _inheritBuffers;
  return d;
}
@end

@interface MXEIndirectCommand : NSObject {
@public
  MTLIndirectCommandBufferDescriptor *descriptor;
  MXEPipelineState *pipeline;
}
- (void)reset;
@end
@implementation MXEIndirectCommand
- (void)reset { [pipeline release]; pipeline = nil; }
- (void)dealloc { [self reset]; [descriptor release]; [super dealloc]; }
@end

@interface MXEIndirectComputeCommand : MXEIndirectCommand {
@public
  MXEBuffer *buffers[MaxBindings];
  NSUInteger offsets[MaxBindings], dispatch;
  MTLSize grid, group;
}
@end
@implementation MXEIndirectComputeCommand
- (void)reset {
  [super reset]; dispatch = 0;
  for (NSUInteger i = 0; i < MaxBindings; i++) {
    [buffers[i] release]; buffers[i] = nil; offsets[i] = 0;
  }
}
- (void)setComputePipelineState:(MXEPipelineState *)p {
  if (descriptor.inheritPipelineState) return;
  [p retain]; [pipeline release]; pipeline = p;
}
- (void)setKernelBuffer:(MXEBuffer *)b offset:(NSUInteger)o atIndex:(NSUInteger)i {
  if (descriptor.inheritBuffers || i >= descriptor.maxKernelBufferBindCount || (b && o >= b->_length)) return;
  [b retain]; [buffers[i] release]; buffers[i] = b; offsets[i] = o;
}
- (void)concurrentDispatchThreadgroups:(MTLSize)n threadsPerThreadgroup:(MTLSize)g {
  dispatch = descriptor.commandTypes & Groups; grid = n; group = g;
}
- (void)concurrentDispatchThreads:(MTLSize)n threadsPerThreadgroup:(MTLSize)g {
  dispatch = descriptor.commandTypes & Threads; grid = n; group = g;
}
@end

@interface MXEIndirectRenderCommand : MXEIndirectCommand {
@public
  MXEBuffer *vertices[MaxBindings], *fragments[MaxBindings], *indices;
  NSUInteger vertexOffsets[MaxBindings], fragmentOffsets[MaxBindings];
  NSUInteger primitive, start, count, instances, baseInstance, indexType, indexOffset;
  NSInteger baseVertex;
}
@end
@implementation MXEIndirectRenderCommand
- (void)reset {
  [super reset]; count = 0;
  [indices release]; indices = nil;
  for (NSUInteger i = 0; i < MaxBindings; i++) {
    [vertices[i] release]; vertices[i] = nil;
    [fragments[i] release]; fragments[i] = nil;
  }
}
- (void)setRenderPipelineState:(MXEPipelineState *)p {
  if (descriptor.inheritPipelineState) return;
  [p retain]; [pipeline release]; pipeline = p;
}
- (void)setVertexBuffer:(MXEBuffer *)b offset:(NSUInteger)o atIndex:(NSUInteger)i {
  if (descriptor.inheritBuffers || i >= descriptor.maxVertexBufferBindCount || (b && o >= b->_length)) return;
  [b retain]; [vertices[i] release]; vertices[i] = b; vertexOffsets[i] = o;
}
- (void)setFragmentBuffer:(MXEBuffer *)b offset:(NSUInteger)o atIndex:(NSUInteger)i {
  if (descriptor.inheritBuffers || i >= descriptor.maxFragmentBufferBindCount || (b && o >= b->_length)) return;
  [b retain]; [fragments[i] release]; fragments[i] = b; fragmentOffsets[i] = o;
}
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)s vertexCount:(NSUInteger)n
         instanceCount:(NSUInteger)c baseInstance:(NSUInteger)b {
  [indices release]; indices = nil;
  primitive = p; start = s; count = descriptor.commandTypes & Draw ? n : 0;
  instances = c; baseInstance = b;
}
- (void)drawIndexedPrimitives:(NSUInteger)p indexCount:(NSUInteger)n indexType:(NSUInteger)t
                 indexBuffer:(MXEBuffer *)i indexBufferOffset:(NSUInteger)o instanceCount:(NSUInteger)c
                  baseVertex:(NSInteger)v baseInstance:(NSUInteger)b {
  count = 0;
  if (!(descriptor.commandTypes & Indexed) || !i || t > 1 || o > i->_length ||
      (o % (2u << t)) || n > (i->_length - o) / (2u << t)) return;
  [i retain]; [indices release]; indices = i;
  primitive = p; count = n; indexType = t; indexOffset = o;
  instances = c; baseVertex = v; baseInstance = b;
}
@end

@interface MXEIndirectCommandBuffer : MXEMetalObject {
@public
  MTLIndirectCommandBufferDescriptor *descriptor;
  MXEIndirectCommand **commands;
  NSUInteger count, options;
}
@end
@implementation MXEIndirectCommandBuffer
- (void)dealloc {
  for (NSUInteger i = 0; i < count; i++) [commands[i] release];
  free(commands); [descriptor release]; [super dealloc];
}
- (NSUInteger)size { return count; }
- (NSUInteger)resourceOptions { return options; }
- (id)indirectComputeCommandAtIndex:(NSUInteger)i {
  if (i >= count || !(descriptor.commandTypes & (Groups | Threads))) return nil;
  if (!commands[i]) {
    MXEIndirectComputeCommand *c = [MXEIndirectComputeCommand new];
    c->descriptor = [descriptor retain]; commands[i] = c;
  }
  return commands[i];
}
- (id)indirectRenderCommandAtIndex:(NSUInteger)i {
  if (i >= count || !(descriptor.commandTypes & (Draw | Indexed))) return nil;
  if (!commands[i]) {
    MXEIndirectRenderCommand *c = [MXEIndirectRenderCommand new];
    c->descriptor = [descriptor retain]; commands[i] = c;
  }
  return commands[i];
}
- (void)resetWithRange:(NSRange)range {
  if (range.location > count || range.length > count - range.location) return;
  for (NSUInteger i = range.location; i < NSMaxRange(range); i++) [commands[i] reset];
}
@end

@implementation MXEDevice (Indirect)
- (id)newIndirectCommandBufferWithDescriptor:(MTLIndirectCommandBufferDescriptor *)d
                            maxCommandCount:(NSUInteger)n options:(NSUInteger)o {
  // A command buffer belongs to a single encoder family.
  if (!d.commandTypes || ((d.commandTypes & ~(NSUInteger)(Groups | Threads)) &&
                          (d.commandTypes & ~(NSUInteger)(Draw | Indexed))) ||
      d.maxVertexBufferBindCount > MaxBindings || d.maxFragmentBufferBindCount > MaxBindings ||
      d.maxKernelBufferBindCount > MaxBindings || !n || n > 65536) return nil;
  MXEIndirectCommandBuffer *b = [MXEIndirectCommandBuffer new];
  b->commands = calloc(n, sizeof(*b->commands));
  if (!b->commands) { [b release]; return nil; }
  b->count = n; b->options = o; b->descriptor = [d copy]; b->_device = [self retain];
  return b;
}
@end

@implementation MXEComputeEncoder (Indirect)
- (void)executeCommandsInBuffer:(MXEIndirectCommandBuffer *)b withRange:(NSRange)range {
  if (!b || range.location > b->count || range.length > b->count - range.location) return;
  MTLIndirectCommandBufferDescriptor *d = b->descriptor;
  if (!(d.commandTypes & (Groups | Threads)) || (d.inheritPipelineState && !_indirect)) return;
  MXEMetalState saved = _state;
  MXEArgumentState args = _args;
  BOOL indirect = _indirect;
  for (NSUInteger i = range.location; i < NSMaxRange(range); i++) {
    MXEIndirectComputeCommand *c = (id)b->commands[i];
    if (!c || !c->dispatch || !c->group.width || !c->group.height || !c->group.depth) continue;
    if (!d.inheritPipelineState) {
      if (!c->pipeline || !c->pipeline->_indirect || c->pipeline->made.draws) continue;
      [self setComputePipelineState:c->pipeline];
    }
    if (!d.inheritBuffers) {
      memset(&_state.stages[0], 0, sizeof _state.stages[0]);
      for (NSUInteger j = 0; j < d.maxKernelBufferBindCount; j++)
        if (c->buffers[j]) [self setBuffer:c->buffers[j] offset:c->offsets[j] atIndex:j];
    }
    if (c->dispatch == Threads) [self dispatchThreads:c->grid threadsPerThreadgroup:c->group];
    else [self dispatchThreadgroups:c->grid threadsPerThreadgroup:c->group];
  }
  _args = args; _state = saved; _indirect = indirect;
}
@end

@implementation MXERenderEncoder (Indirect)
- (void)executeCommandsInBuffer:(MXEIndirectCommandBuffer *)b withRange:(NSRange)range {
  if (!b || range.location > b->count || range.length > b->count - range.location) return;
  MTLIndirectCommandBufferDescriptor *d = b->descriptor;
  if (!(d.commandTypes & (Draw | Indexed)) || (d.inheritPipelineState && !_indirect)) return;
  MXEMetalState saved = _state;
  MXEArgumentState args = _args;
  BOOL indirect = _indirect;
  for (NSUInteger i = range.location; i < NSMaxRange(range); i++) {
    MXEIndirectRenderCommand *c = (id)b->commands[i];
    if (!c || !c->count || !c->instances) continue;
    if (!d.inheritPipelineState) {
      if (!c->pipeline || !c->pipeline->_indirect || !c->pipeline->made.draws) continue;
      [self setRenderPipelineState:c->pipeline];
    }
    if (!d.inheritBuffers) {
      memset(_state.stages, 0, sizeof _state.stages);
      for (NSUInteger j = 0; j < d.maxVertexBufferBindCount; j++)
        if (c->vertices[j]) [self setVertexBuffer:c->vertices[j] offset:c->vertexOffsets[j] atIndex:j];
      for (NSUInteger j = 0; j < d.maxFragmentBufferBindCount; j++)
        if (c->fragments[j]) [self setFragmentBuffer:c->fragments[j] offset:c->fragmentOffsets[j] atIndex:j];
    }
    if (c->indices)
      [self drawIndexedPrimitives:c->primitive indexCount:c->count indexType:c->indexType
                      indexBuffer:c->indices indexBufferOffset:c->indexOffset instanceCount:c->instances
                       baseVertex:c->baseVertex baseInstance:c->baseInstance];
    else
      [self drawPrimitives:c->primitive vertexStart:c->start vertexCount:c->count
             instanceCount:c->instances baseInstance:c->baseInstance];
  }
  _args = args; _state = saved; _indirect = indirect;
}
@end
