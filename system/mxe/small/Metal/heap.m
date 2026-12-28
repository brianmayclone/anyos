// MXE heap allocations use 64 KiB pages. A buffer view borrows the heap's
// Vulkan handle and keeps the heap alive until its last command completes.
#import "mtl.h"
typedef struct { NSUInteger size, align; } MTLSizeAndAlign;
enum { PAGE = 65536, Placement = 1 };
static NSUInteger up(NSUInteger n) {
  return n > NSUIntegerMax - (PAGE-1) ? 0 : (n + PAGE-1) & ~(NSUInteger)(PAGE-1);
}
@interface MTLHeapDescriptor : NSObject <NSCopying>
@property NSUInteger size, storageMode, cpuCacheMode, hazardTrackingMode, resourceOptions, type, sparsePageSize;
@end
@implementation MTLHeapDescriptor
- (id)init { if ((self = [super init])) _storageMode = 2; return self; }
- (NSUInteger)resourceOptions { return (_hazardTrackingMode << 8) | (_storageMode << 4) | _cpuCacheMode; }
- (void)setResourceOptions:(NSUInteger)o {
  _cpuCacheMode = o & 15;
  _storageMode = (o >> 4) & 15;
  _hazardTrackingMode = (o >> 8) & 3;
}
- (id)copyWithZone:(NSZone *)z { MTLHeapDescriptor *d = [MTLHeapDescriptor new]; d.size = _size; d.storageMode = _storageMode; d.cpuCacheMode = _cpuCacheMode; d.hazardTrackingMode = _hazardTrackingMode; d.type = _type; d.sparsePageSize = _sparsePageSize; return d; }
@end
@interface MXEDevice (Heap)
- (NSUInteger)maxBufferLength;
- (MTLSizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(MTLTextureDescriptor *)d;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o;
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d;
@end

// Linear, single-layer color images supported by MXE's buffer texture path.
static NSUInteger pitch(MTLTextureDescriptor *d) {
  if (d.textureType != 2 || d.mipmapLevelCount != 1 || d.sampleCount != 1 ||
      d.arrayLength != 1 || d.depth != 1 || !d.width || !d.height ||
      d.width > 16384 || d.height > 16384) return 0;
  NSUInteger bytes;
  switch (d.pixelFormat) {
    case 70: case 71: case 80: case 81: bytes = 4; break;
    case 115: bytes = 8; break;
    case 125: bytes = 16; break;
    default: return 0;
  }
  NSUInteger align = CALL(ROWS, d.pixelFormat, 0, 0, 0);
  return align ? (d.width * bytes + align-1) / align * align : 0;
}

@implementation MXEHeap
- (void)dealloc { [_members release]; [_backing release]; free(_references); [_made release]; [super dealloc]; }
- (NSUInteger)size { return [_made size]; }
- (NSUInteger)usedSize { @synchronized (self) { return _used; } }
- (NSUInteger)currentAllocatedSize { return [self size]; }
- (NSUInteger)type { return [(MTLHeapDescriptor *)_made type]; }
- (NSUInteger)storageMode { return [_made storageMode]; }
- (NSUInteger)cpuCacheMode { return [_made cpuCacheMode]; }
- (NSUInteger)hazardTrackingMode { return [_made hazardTrackingMode]; }
- (NSUInteger)resourceOptions { return [_made resourceOptions]; }
- (NSUInteger)setPurgeableState:(NSUInteger)s { return 2; }
- (NSUInteger)maxAvailableSizeWithAlignment:(NSUInteger)a {
  NSUInteger best = 0, start = 0;
  @synchronized (self) {
    for (NSUInteger i = 0; i < _pages; i++) {
      if (_references[i]) start = (i+1)*PAGE;
      else {
        NSUInteger end = (i+1)*PAGE;
        if (a && start % a) start += a - start % a;
        if (start < end && end - start > best) best = end - start;
      }
    }
  }
  return best;
}
// Count the union of live ranges. Placement resources may overlap, while
// automatic allocations take the first run with no remaining owners.
- (BOOL)_reserve:(NSUInteger)n offset:(NSUInteger *)at {
  if (!n || n > [self size]) return NO;
  @synchronized (self) {
    if ([self type] == Placement) {
      if (*at % PAGE || *at > [self size] - n) return NO;
    } else {
      NSUInteger run = 0;
      for (NSUInteger i = 0; i < _pages; i++) {
        run = _references[i] ? 0 : run + PAGE;
        if (run == n) { *at = (i+1)*PAGE - run; break; }
      }
      if (run != n) return NO;
    }
    for (NSUInteger i = *at / PAGE; i < (*at + n) / PAGE; i++)
      if (_references[i]++ == 0) _used += PAGE;
    return YES;
  }
}
- (void)_back:(NSUInteger)n at:(NSUInteger)at {
  @synchronized (self) {
    for (NSUInteger i = at / PAGE; i < (at + n) / PAGE; i++)
      if (--_references[i] == 0) _used -= PAGE;
  }
}
- (id)_give:(MXEMetalObject *)o size:(NSUInteger)n at:(NSUInteger)at {
  if (!o) { [self _back:n at:at]; return nil; }
  o->_heap = [self retain]; o->_taken = n; o->_heapOffset = at;
  // Views retain their heap. Keep only weak references in the reverse
  // direction so merely tracking allocations cannot prevent reuse.
  @synchronized (self) {
    if (!_members) _members = [[NSHashTable weakObjectsHashTable] retain];
    [_members addObject:o];
  }
  return o;
}
- (NSArray *)_liveResources {
  @synchronized (self) { return [_members allObjects]; }
}
- (MXEBuffer *)_storage {
  @synchronized (self) {
    if (!_backing) _backing = [_device newBufferWithLength:[self size] options:[self resourceOptions]];
    return _backing;
  }
}
- (id)_buffer:(NSUInteger)n options:(NSUInteger)o at:(NSUInteger)at {
  NSUInteger s = up(n);
  if (![self _reserve:s offset:&at]) return nil;
  MXEBuffer *storage = [self _storage];
  MXEBuffer *b = storage ? [MXEBuffer new] : nil;
  if (b) {
    b->handle = storage->handle;
    b->_borrowed = YES;
    b->_device = [_device retain];
    b->_bytes = storage->_bytes && (o >> 4 & 15) != 2 ? (char *)storage->_bytes + at : NULL;
    b->_address = storage->_address ? storage->_address + at : 0;
    b->_length = n;
    b->_options = o;
  }
  return [self _give:b size:s at:at];
}
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o {
  return [self type] == Placement ? nil : [self _buffer:n options:o at:0];
}
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)at {
  return [self type] == Placement ? [self _buffer:n options:o at:at] : nil;
}
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d {
  NSUInteger at = 0, s = [(MXEDevice *)_device heapTextureSizeAndAlignWithDescriptor:d].size;
  if ([self type] == Placement || ![self _reserve:s offset:&at]) return nil;
  return [self _give:[_device newTextureWithDescriptor:d] size:s at:at];
}
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d offset:(NSUInteger)at {
  if (d.textureType == 7) {
    if ([self type] != Placement || [self storageMode] != 0 || d.storageMode != 0) return nil;
    MTLSizeAndAlign requirement = [(MXEDevice *)_device heapTextureSizeAndAlignWithDescriptor:d];
    NSUInteger s = requirement.size;
    if (!s || at % requirement.align || ![self _reserve:s offset:&at]) return nil;
    MXEBuffer *storage = [self _storage];
    MXEMetalTexture m = MXETextureOf(d);
    MXEMetalVolume layout = {at, s};
    uint64_t image = storage ? CALL(VOLUME, 0, &m, storage->handle, &layout) : 0;
    MXETexture *t = image ? [[MXETexture alloc] initWith:image device:_device] : nil;
    if (t) {
      t->made = m;
      t->_options = d.resourceOptions;
      t->_buffer = [storage retain];
      t->_offset = at;
      t->_row = layout.row;
    }
    return [self _give:t size:s at:at];
  }
  NSUInteger row = pitch(d);
  if (!row || [self type] != Placement || [self storageMode] != d.storageMode) return nil;
  NSUInteger s = [(MXEDevice *)_device heapTextureSizeAndAlignWithDescriptor:d].size;
  if (![self _reserve:s offset:&at]) return nil;
  id texture = [[self _storage] newTextureWithDescriptor:d offset:at bytesPerRow:row];
  return [self _give:texture size:s at:at];
}
@end
@implementation MXEDevice (Heap)
- (id)newHeapWithDescriptor:(MTLHeapDescriptor *)d {
  if (!d.size || d.size > [self maxBufferLength] || d.type > Placement) return nil;
  MXEHeap *h = [MXEHeap new];
  h->_device = [self retain]; h->_made = [d copy];
  h->_pages = d.size / PAGE;
  h->_references = calloc(h->_pages, sizeof(NSUInteger));
  if (!h->_references) { [h release]; return nil; }
  return h;
}
- (MTLSizeAndAlign)heapBufferSizeAndAlignWithLength:(NSUInteger)n options:(NSUInteger)o { return (MTLSizeAndAlign){up(n), PAGE}; }
- (MTLSizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(MTLTextureDescriptor *)d {
  NSUInteger n = 16, factors[] = {d.width, d.height, d.depth, d.arrayLength, d.sampleCount,
                                 d.textureType == 5 || d.textureType == 6 ? 6 : 1};
  for (NSUInteger i = 0; i < sizeof factors/sizeof *factors; i++)
    if (__builtin_mul_overflow(n, factors[i], &n)) return (MTLSizeAndAlign){0, PAGE};
  if (d.mipmapLevelCount > 1 && __builtin_add_overflow(n, n/2, &n)) return (MTLSizeAndAlign){0, PAGE};
  if (d.textureType == 7 && d.storageMode == 0 && d.mipmapLevelCount == 1) {
    MXEMetalTexture m = MXETextureOf(d);
    MXEMetalVolume layout = {0};
    // Row padding on narrow volumes can span several additional pages.
    if (CALL(VOLUME, 0, &m, 0, &layout))
      return (MTLSizeAndAlign){up(MAX(layout.bytes, n)), MAX(layout.alignment, PAGE)};
  }
  NSUInteger row = pitch(d);
  if (row && n < row * d.height) n = row * d.height;
  return (MTLSizeAndAlign){up(n), PAGE};
}
- (id)newEvent { return [[MXEEvent alloc] initWithDevice:self]; } - (id)newSharedEvent { return [self newEvent]; } - (id)newSharedEventWithHandle:(id)h { return [h retain]; }
@end
