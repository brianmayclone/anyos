// SPDX-License-Identifier: MIT
// CPU-recorded compute ICBs. Expand commands while encoding, so changing a
// slot later does not change submissions already sent to the Vulkan backend.
#import "mtl.h"

enum { Groups = 1 << 5, Threads = 1 << 6, MaxBindings = 31 };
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

@interface MXEIndirectComputeCommand : NSObject {
@public
  MTLIndirectCommandBufferDescriptor *descriptor;
  MXEPipelineState *pipeline;
  MXEBuffer *buffers[MaxBindings];
  NSUInteger offsets[MaxBindings], dispatch;
  MTLSize grid, group;
}
@end
@implementation MXEIndirectComputeCommand
- (void)reset {
  dispatch = 0;
  [pipeline release]; pipeline = nil;
  for (NSUInteger i = 0; i < MaxBindings; i++) {
    [buffers[i] release]; buffers[i] = nil; offsets[i] = 0;
  }
}
- (void)dealloc { [self reset]; [descriptor release]; [super dealloc]; }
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

@interface MXEIndirectCommandBuffer : MXEMetalObject {
@public
  MTLIndirectCommandBufferDescriptor *descriptor;
  MXEIndirectComputeCommand **commands;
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
  if (i >= count) return nil;
  if (!commands[i]) {
    MXEIndirectComputeCommand *c = [MXEIndirectComputeCommand new];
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
  if (!d.commandTypes || (d.commandTypes & ~(NSUInteger)(Groups | Threads)) ||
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
  if (d.inheritPipelineState && !_indirect) return;
  MXEMetalState saved = _state;
  BOOL indirect = _indirect;
  for (NSUInteger i = range.location; i < NSMaxRange(range); i++) {
    MXEIndirectComputeCommand *c = b->commands[i];
    if (!c || !c->dispatch || !c->group.width || !c->group.height || !c->group.depth) continue;
    if (!d.inheritPipelineState) {
      if (!c->pipeline || !c->pipeline->_indirect) continue;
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
  _state = saved; _indirect = indirect;
}
@end
