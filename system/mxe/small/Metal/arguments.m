// SPDX-License-Identifier: MIT
// CPU encoding for flat Metal argument tables containing GPU addresses and values.
#import "mtl.h"

enum { SlotCount = 256, PointerType = 60 };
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

typedef struct { NSUInteger offset, size; BOOL pointer; } Argument;
@interface MXEArgumentEncoder : MXEMetalObject {
@public
  Argument slots[SlotCount];
  NSUInteger length, alignment;
  MXEBuffer *table;
  char *base;
}
@end
@implementation MXEArgumentEncoder
- (void)dealloc { [table release]; [super dealloc]; }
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
  return base && i < SlotCount && slots[i].size && !slots[i].pointer ? base + slots[i].offset : NULL;
}
- (void)setBuffer:(MXEBuffer *)b offset:(NSUInteger)o atIndex:(NSUInteger)i {
  if (!base || i >= SlotCount || !slots[i].pointer) return;
  uint64_t address = b && b->_address && o < b->_length && o <= UINT64_MAX - b->_address ? b->_address + o : 0;
  memcpy(base + slots[i].offset, &address, sizeof address);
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
    BOOL pointer = d.dataType == PointerType;
    NSUInteger n = pointer ? 8 : MXEDataSize(d.dataType);
    if (!n || !d.arrayLength || d.index >= SlotCount || d.arrayLength > SlotCount - d.index) goto fail;
    for (NSUInteger i = d.index; i < d.index + d.arrayLength; i++) {
      if (e->slots[i].size) goto fail;
      e->slots[i] = (Argument){0, n, pointer};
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

@implementation MXEFunction (Arguments)
- (id)newArgumentEncoderWithBufferIndex:(NSUInteger)index {
  NSArray *row = [_arguments objectForKey:@(index)];
  if ([row count] < 8 || [row count] % 4) return nil;
  MXEArgumentEncoder *e = [MXEArgumentEncoder new];
  e->_device = [_device retain];
  e->length = [[row objectAtIndex:2] integerValue];
  e->alignment = [[row objectAtIndex:3] integerValue];
  if (!e->alignment || !e->length) goto fail;
  for (NSUInteger j = 4; j < [row count]; j += 4) {
    NSUInteger i = [[row objectAtIndex:j] integerValue], off = [[row objectAtIndex:j+1] integerValue];
    NSUInteger n = [[row objectAtIndex:j+2] integerValue];
    BOOL pointer = [[row objectAtIndex:j+3] integerValue] != 0;
    if (i >= SlotCount || e->slots[i].size || !n || off > e->length || n > e->length - off || (pointer && n != 8)) goto fail;
    e->slots[i] = (Argument){off, n, pointer};
  }
  return e;
fail:
  [e release]; return nil;
}
@end
