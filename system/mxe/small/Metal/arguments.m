// SPDX-License-Identifier: MIT
// CPU encoding for flat Metal argument tables containing GPU addresses and values.
#import "mtl.h"

enum { SlotCount = 256, TextureType = 58, SamplerType = 59, PointerType = 60 };
// Low two bits of a reflected field kind. Higher bits select the binding.
enum { Value, Address, Image, Sampler };
@interface MTLArgumentDescriptor : NSObject <NSCopying>
@property NSUInteger index, dataType, arrayLength, access, constantBlockAlignment, textureType;
@end
@implementation MTLArgumentDescriptor
+ (id)argumentDescriptor { return [[[self alloc] init] autorelease]; }
- (id)init { if ((self = [super init])) _arrayLength = 1; return self; }
- (id)copyWithZone:(NSZone *)zone {
  MTLArgumentDescriptor *d = [MTLArgumentDescriptor new];
  d.index = _index; d.dataType = _dataType; d.arrayLength = _arrayLength;
  d.access = _access; d.constantBlockAlignment = _constantBlockAlignment; d.textureType = _textureType;
  return d;
}
@end

typedef struct { NSUInteger offset, size; NSUInteger kind; } Argument;
@interface MXEArgumentEncoder : MXEMetalObject {
@public
  Argument slots[SlotCount];
  NSUInteger length, alignment;
  NSDictionary *children;
  NSString *path;
  MXEBuffer *table;
  char *base;
}
@end
static MXEArgumentEncoder *fromLayout(id device, NSArray *row);
@implementation MXEArgumentEncoder
- (id)newArgumentEncoderForBufferAtIndex:(NSUInteger)i {
  if (i >= SlotCount || slots[i].kind != Address) return nil;
  if (!children) return nil;
  NSString *key = [NSString stringWithFormat:@"%@.%lu", path, (unsigned long)i];
  MXEArgumentEncoder *child = fromLayout(_device, [children objectForKey:key]);
  if (child) {
    child->children = [children retain];
    child->path = [key copy];
  }
  return child;
}
- (void)dealloc { [children release]; [path release]; [table release]; [super dealloc]; }
- (NSUInteger)encodedLength { return length; }
- (NSUInteger)alignment { return alignment; }
- (void)setArgumentBuffer:(MXEBuffer *)b offset:(NSUInteger)o {
  [b retain]; [table release]; table = b;
  base = b && b->_bytes && o % alignment == 0 && o <= b->_length && length <= b->_length - o
       ? (char *)b->_bytes + o : NULL;
}
- (void)setArgumentBuffer:(MXEBuffer *)b startOffset:(NSUInteger)o arrayElement:(NSUInteger)i {
  if (i > (NSUIntegerMax - o) / length) [self setArgumentBuffer:nil offset:0];
  else [self setArgumentBuffer:b offset:o + i * length];
}
- (void *)constantDataAtIndex:(NSUInteger)i {
  return base && i < SlotCount && slots[i].size && slots[i].kind == Value ? base + slots[i].offset : NULL;
}
- (void)setBuffer:(MXEBuffer *)b offset:(NSUInteger)o atIndex:(NSUInteger)i {
  if (!base || i >= SlotCount || slots[i].kind != Address) return;
  uint64_t address = b && b->_address && o < b->_length && o <= UINT64_MAX - b->_address ? b->_address + o : 0;
  memcpy(base + slots[i].offset, &address, sizeof address);
}
// Never put host pointers in Metal buffer bytes. Resource ownership stays
// with this buffer until replaced, and submissions retain their own snapshot.
- (void)putResource:(MXEMetalObject *)r kind:(NSUInteger)kind index:(NSUInteger)i {
  if (!base || i >= SlotCount || slots[i].kind != kind) return;
  if (r && ![r isKindOfClass:kind == Image ? [MXETexture class] : [MXESampler class]]) return;
  NSNumber *key = @((NSUInteger)(base - (char *)table->_bytes) + slots[i].offset);
  if (!table->_resources) table->_resources = [NSMutableDictionary new];
  if (r) [table->_resources setObject:r forKey:key];
  else [table->_resources removeObjectForKey:key];
}
- (void)setTexture:(MXETexture *)t atIndex:(NSUInteger)i { [self putResource:t kind:Image index:i]; }
- (void)setSamplerState:(MXEMetalObject *)s atIndex:(NSUInteger)i { [self putResource:s kind:Sampler index:i]; }
- (void)setTextures:(const id *)textures withRange:(NSRange)r {
  if (!textures || r.location >= SlotCount || r.length > SlotCount - r.location) return;
  for (NSUInteger i = 0; i < r.length; i++) [self setTexture:textures[i] atIndex:r.location + i];
}
- (void)setSamplerStates:(const id *)states withRange:(NSRange)r {
  if (!states || r.location >= SlotCount || r.length > SlotCount - r.location) return;
  for (NSUInteger i = 0; i < r.length; i++) [self setSamplerState:states[i] atIndex:r.location + i];
}
- (void)setBuffers:(const id *)buffers offsets:(const NSUInteger *)offsets withRange:(NSRange)r {
  if (!buffers || r.location >= SlotCount || r.length > SlotCount - r.location) return;
  for (NSUInteger i = 0; i < r.length; i++)
    [self setBuffer:buffers[i] offset:offsets ? offsets[i] : 0 atIndex:r.location + i];
}
@end

@implementation MXEDevice (Arguments)
- (id)newArgumentEncoderWithArguments:(NSArray *)args {
  if (![args count]) return nil;
  MXEArgumentEncoder *e = [MXEArgumentEncoder new];
  e->_device = [self retain];
  for (MTLArgumentDescriptor *d in args) {
    NSUInteger kind = d.dataType == TextureType ? Image : d.dataType == SamplerType ? Sampler :
                      d.dataType == PointerType ? Address : Value;
    NSUInteger n = kind != Value ? 8 : MXEDataSize(d.dataType);
    if (!n || !d.arrayLength || d.index >= SlotCount || d.arrayLength > SlotCount - d.index) goto fail;
    for (NSUInteger i = d.index; i < d.index + d.arrayLength; i++) {
      if (e->slots[i].size) goto fail;
      e->slots[i] = (Argument){0, n, kind};
    }
    if (n > e->alignment) e->alignment = n;
  }
  for (NSUInteger i = 0; i < SlotCount; i++) {
    NSUInteger n = e->slots[i].size;
    if (!n) continue;
    e->slots[i].offset = (e->length + n - 1) & ~(n - 1);
    e->length = e->slots[i].offset + n;
  }
  e->length = (e->length + e->alignment - 1) & ~(e->alignment - 1);
  return e;
fail:
  [e release]; return nil;
}
@end

static MXEArgumentEncoder *fromLayout(id device, NSArray *row) {
  if ([row count] < 8 || [row count] % 4) return nil;
  MXEArgumentEncoder *e = [MXEArgumentEncoder new];
  e->_device = [device retain];
  e->length = [[row objectAtIndex:2] integerValue];
  e->alignment = [[row objectAtIndex:3] integerValue];
  if (!e->alignment || !e->length) goto fail;
  for (NSUInteger j = 4; j < [row count]; j += 4) {
    NSUInteger i = [[row objectAtIndex:j] integerValue], off = [[row objectAtIndex:j+1] integerValue];
    NSUInteger n = [[row objectAtIndex:j+2] integerValue];
    NSUInteger kind = [[row objectAtIndex:j+3] integerValue] & 3;
    if (i >= SlotCount || e->slots[i].size || !n || off > e->length || n > e->length - off || (kind != Value && n != 8)) goto fail;
    e->slots[i] = (Argument){off, n, kind};
  }
  return e;
fail:
  [e release]; return nil;
}

@implementation MXEFunction (Arguments)
- (id)newArgumentEncoderWithBufferIndex:(NSUInteger)index {
  MXEArgumentEncoder *e = fromLayout(_device, [_arguments objectForKey:@(index)]);
  if (e && _children) {
    e->children = [_children retain];
    e->path = [[NSString stringWithFormat:@"%lu", (unsigned long)index] copy];
  }
  return e;
}
@end

// Build the binding plan once. Only pipelines containing a resource table
// require a scratch copy of the encoder state at draw/dispatch time.
typedef struct {
  NSUInteger buffer, offset, kind, slot;
  NSUInteger depth, pointer[2];
} Binding;

static void collectBindings(MXEFunction *f, NSMutableData *plan, NSArray *row, NSString *path, Binding b) {
  for (NSUInteger j = 4; j + 3 < [row count]; j += 4) {
    NSUInteger code = [[row objectAtIndex:j+3] integerValue];
    b.offset = [[row objectAtIndex:j+1] integerValue];
    b.kind = code & 3;
    b.slot = code >> 2;
    if (b.kind == Address && b.depth < 2 && f->_children) {
      NSString *child = [NSString stringWithFormat:@"%@.%@", path, [row objectAtIndex:j]];
      NSArray *fields = [f->_children objectForKey:child];
      if (!fields) continue;
      Binding next = b;
      next.pointer[next.depth++] = b.offset;
      collectBindings(f, plan, fields, child, next);
    } else if (b.kind >= Image && b.slot < (b.kind == Image ? 128 : 16)) {
      [plan appendBytes:&b length:sizeof b];
    }
  }
}

NSData *MXEArgumentBindings(MXEFunction *f) {
  if (!f || !f->_arguments) return nil;
  NSMutableData *plan = [NSMutableData data];
  for (NSNumber *key in f->_arguments) {
    Binding b = {.buffer = [key unsignedIntegerValue]};
    if (b.buffer < 31) collectBindings(f, plan, [f->_arguments objectForKey:key], [key stringValue], b);
  }
  return [plan length] ? plan : nil;
}

// The shader sees GPU addresses. On the CPU match them only against buffers
// retained by the command buffer (bindings, useResource or useHeap). Never
// convert a shader address directly into an Objective-C or CPU pointer.
static MXEMetalObject *resourceAt(MXECommandBuffer *commands, MXEBuffer *table, NSUInteger relative, Binding b) {
  for (NSUInteger i = 0; i < b.depth; i++) {
    if (!table->_bytes || relative > table->_length || b.pointer[i] > table->_length - relative ||
        table->_length - relative - b.pointer[i] < sizeof(uint64_t)) return nil;
    uint64_t address;
    memcpy(&address, (char *)table->_bytes + relative + b.pointer[i], sizeof address);
    if (!address) return nil;
    MXEBuffer *target = nil;
    for (MXEBuffer *candidate in commands->_kept) {
      if (![candidate isKindOfClass:[MXEBuffer class]] || !candidate->_address ||
          address < candidate->_address || address - candidate->_address >= candidate->_length) continue;
      target = candidate;
      if (target->_resources) break;
    }
    if (!target) return nil;
    table = target;
    relative = address - target->_address;
  }
  if (relative > table->_length || b.offset >= table->_length - relative) return nil;
  return [table->_resources objectForKey:@(relative + b.offset)];
}

MXEMetalState *MXEBoundState(MXEStateEncoder *e, MXEMetalState *scratch) {
  MXEPipelineState *p = e->_args.pipeline;
  if (!p || (!p->_bindings[0] && !p->_bindings[1])) return &e->_state;
  *scratch = e->_state;
  for (NSUInteger stage = 0; stage < 2; stage++) {
    NSData *plan = p->_bindings[stage];
    const Binding *bindings = [plan bytes];
    for (NSUInteger j = 0; j < [plan length] / sizeof(Binding); j++) {
      Binding b = bindings[j];
      MXEBuffer *table = e->_args.buffers[stage][b.buffer];
      MXEMetalSlot slot = scratch->stages[stage].buffers[b.buffer];
      MXEMetalObject *resource = nil;
      if (table && slot.object == table->handle && slot.offset >= table->_heapOffset) {
        NSUInteger relative = slot.offset - table->_heapOffset;
        resource = resourceAt(e->_commands, table, relative, b);
      }
      // Different encoders may interpret the same bytes differently. Never
      // forward a texture handle as a sampler or a sampler as an image.
      if (![resource isKindOfClass:b.kind == Image ? [MXETexture class] : [MXESampler class]]) resource = nil;
      [e->_commands keep:resource];
      uint64_t handle = resource ? resource->handle : 0;
      if (b.kind == Image) scratch->stages[stage].textures[b.slot] = handle;
      else scratch->stages[stage].samplers[b.slot] = handle;
    }
  }
  return scratch;
}
