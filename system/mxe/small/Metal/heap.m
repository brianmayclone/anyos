// Heaps: programs take many resources out of one piece of memory. Here every resource has its own,
// the heap only counts, so none ever overlap.
#import "mtl.h"
typedef struct { NSUInteger size, align; } MTLSizeAndAlign;
enum { PAGE = 65536 };
static NSUInteger up(NSUInteger n) { return (n + PAGE - 1) / PAGE * PAGE; }
@interface MTLHeapDescriptor : NSObject <NSCopying>
@property NSUInteger size, storageMode, cpuCacheMode, hazardTrackingMode, resourceOptions, type, sparsePageSize;
@end
@implementation MTLHeapDescriptor
- (id)init { if ((self = [super init])) _storageMode = 2; return self; }
- (id)copyWithZone:(NSZone *)z { MTLHeapDescriptor *d = [MTLHeapDescriptor new]; d.size = _size; d.storageMode = _storageMode; d.cpuCacheMode = _cpuCacheMode; d.hazardTrackingMode = _hazardTrackingMode; d.resourceOptions = _resourceOptions; d.type = _type; return d; }
@end
@interface MXEDevice (Heap)
- (MTLSizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(MTLTextureDescriptor *)d;
@end
@implementation MXEHeap
- (void)dealloc { [_made release]; [super dealloc]; } - (NSUInteger)size { return [_made size]; } - (NSUInteger)usedSize { return _used; } - (NSUInteger)currentAllocatedSize { return [self size]; } - (NSUInteger)type { return [(MTLHeapDescriptor *)_made type]; } - (NSUInteger)storageMode { return [_made storageMode]; } - (NSUInteger)cpuCacheMode { return [_made cpuCacheMode]; }
- (NSUInteger)hazardTrackingMode { return [_made hazardTrackingMode]; } - (NSUInteger)resourceOptions { return [_made resourceOptions]; } - (NSUInteger)setPurgeableState:(NSUInteger)s { return 2; } - (NSUInteger)maxAvailableSizeWithAlignment:(NSUInteger)a { NSUInteger n = [self size], u = _used; return n > u ? n - u : 0; }
- (BOOL)_take:(NSUInteger)n { NSUInteger u = atomic_fetch_add(&_used, n); if (u + n <= up([self size]) || [(MTLHeapDescriptor *)_made type] == 1) return YES; atomic_fetch_sub(&_used, n); return NO; } - (void)_back:(NSUInteger)n { atomic_fetch_sub(&_used, n); }
- (id)_give:(MXEMetalObject *)o size:(NSUInteger)n { if (!o) { [self _back:n]; return nil; } o->_heap = [self retain]; o->_taken = n; return o; }
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o { NSUInteger s = up(n); return [self _take:s] ? [self _give:[_device newBufferWithLength:n options:o] size:s] : nil; } - (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)at { return [self newBufferWithLength:n options:o]; }
- (id)newTextureWithDescriptor:(MTLTextureDescriptor *)d { NSUInteger s = [(MXEDevice *)_device heapTextureSizeAndAlignWithDescriptor:d].size; return [self _take:s] ? [self _give:[_device newTextureWithDescriptor:d] size:s] : nil; } - (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)at { return [self newTextureWithDescriptor:d]; }
@end
@implementation MXEDevice (Heap)
- (id)newHeapWithDescriptor:(MTLHeapDescriptor *)d { if (![d size]) return nil; MXEHeap *h = [MXEHeap new]; h->_device = [self retain]; h->_made = [d copy]; return h; }
- (MTLSizeAndAlign)heapBufferSizeAndAlignWithLength:(NSUInteger)n options:(NSUInteger)o { return (MTLSizeAndAlign){up(n), PAGE}; }
// Room for the widest format and all smaller pictures.
- (MTLSizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(MTLTextureDescriptor *)d { NSUInteger n = [d width] * [d height] * [d depth] * [d arrayLength] * [d sampleCount] * 16, t = [d textureType]; if (t == 5 || t == 6) n *= 6; if ([d mipmapLevelCount] > 1) n += n / 2; return (MTLSizeAndAlign){up(n), PAGE}; }
- (id)newEvent { return [[MXEEvent alloc] initWithDevice:self]; } - (id)newSharedEvent { return [self newEvent]; } - (id)newSharedEventWithHandle:(id)h { return [h retain]; }
@end
