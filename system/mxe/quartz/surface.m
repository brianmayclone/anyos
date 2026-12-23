// Memory for pictures that a program shares with layers. It stays inside the
// program: other programs cannot open it by its number.
#import <Foundation/Foundation.h>
#include <IOSurface/IOSurface.h>
#include <stdatomic.h>
#include <sys/mman.h>
#define NAME(k) const CFStringRef k = CFSTR(#k);
NAME(kIOSurfaceAllocSize) NAME(kIOSurfaceWidth) NAME(kIOSurfaceHeight) NAME(kIOSurfaceBytesPerRow) NAME(kIOSurfaceBytesPerElement) NAME(kIOSurfaceElementWidth) NAME(kIOSurfaceElementHeight) NAME(kIOSurfaceOffset) NAME(kIOSurfacePixelFormat) NAME(kIOSurfaceIsGlobal) NAME(kIOSurfaceName) NAME(kIOSurfaceColorSpace) NAME(kIOSurfaceCacheMode)
#define MOST ((size_t)1 << 30)
@interface IOSurface : NSObject { @public size_t _width, _height, _row, _element, _size; uint32_t _format, _number; void *_memory; _Atomic uint32_t _seed; _Atomic int32_t _uses; NSMutableDictionary *_values; }
@end
static size_t value(CFDictionaryRef d, CFStringRef k, size_t other) { NSNumber *n = [(NSDictionary *)d objectForKey:(id)k]; if (![n isKindOfClass:[NSNumber class]]) return other; long long v = [n longLongValue]; return v < 0 || (size_t)v > MOST ? MOST + 1 : (size_t)v; }
@implementation IOSurface
- (id)initWithProperties:(NSDictionary *)p {
  if (!(self = [super init])) return nil; CFDictionaryRef d = (CFDictionaryRef)p; _width = value(d, kIOSurfaceWidth, 0); _height = value(d, kIOSurfaceHeight, 0); _element = value(d, kIOSurfaceBytesPerElement, 4); { NSNumber *f = [p objectForKey:(id)kIOSurfacePixelFormat]; _format = [f isKindOfClass:[NSNumber class]] ? (uint32_t)[f longLongValue] : 'BGRA'; } // four letters, not a size
 
  if (!_width || !_height || !_element || _width > 1 << 16 || _height > 1 << 16 || _element > 16) { [self release]; return nil; }
  _row = value(d, kIOSurfaceBytesPerRow, IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, _width * _element)); size_t need = _row > MOST ? MOST + 1 : _row * _height; _size = value(d, kIOSurfaceAllocSize, need); if (_row < _width * _element || need > MOST || _size < need || _size > MOST) { [self release]; return nil; }
  _memory = mmap(NULL, _size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); if (_memory == MAP_FAILED) { _memory = NULL; [self release]; return nil; } static _Atomic uint32_t last; _number = atomic_fetch_add(&last, 1) + 1; _values = [[NSMutableDictionary alloc] init]; return self;
}
- (void)dealloc { if (_memory) munmap(_memory, _size); [_values release]; [super dealloc]; }
- (NSInteger)width { return (NSInteger)_width; } - (NSInteger)height { return (NSInteger)_height; } - (NSInteger)bytesPerRow { return (NSInteger)_row; } - (void *)baseAddress { return _memory; }
@end
#define S(s) ((IOSurface *)(s))
IOSurfaceRef IOSurfaceCreate(CFDictionaryRef p) { return p ? (IOSurfaceRef)[[IOSurface alloc] initWithProperties:(NSDictionary *)p] : NULL; }
CFTypeID IOSurfaceGetTypeID(void) { static CFTypeID t; if (!t) { NSObject *o = [[NSObject alloc] init]; t = CFGetTypeID((CFTypeRef)o); [o release]; } return t; } // that of all objects
IOSurfaceID IOSurfaceGetID(IOSurfaceRef s) { return s ? S(s)->_number : 0; }
int IOSurfaceLock(IOSurfaceRef s, uint32_t o, uint32_t *seed) { if (!s) return (int)0xe00002c2; if (seed) *seed = S(s)->_seed; return 0; }
int IOSurfaceUnlock(IOSurfaceRef s, uint32_t o, uint32_t *seed) { if (!s) return (int)0xe00002c2; if (!(o & kIOSurfaceLockReadOnly)) S(s)->_seed++; if (seed) *seed = S(s)->_seed; return 0; }
uint32_t IOSurfaceGetSeed(IOSurfaceRef s) { return s ? S(s)->_seed : 0; }
size_t IOSurfaceGetWidth(IOSurfaceRef s) { return s ? S(s)->_width : 0; } size_t IOSurfaceGetHeight(IOSurfaceRef s) { return s ? S(s)->_height : 0; } size_t IOSurfaceGetBytesPerRow(IOSurfaceRef s) { return s ? S(s)->_row : 0; }
size_t IOSurfaceGetBytesPerElement(IOSurfaceRef s) { return s ? S(s)->_element : 0; } size_t IOSurfaceGetAllocSize(IOSurfaceRef s) { return s ? S(s)->_size : 0; } size_t IOSurfaceGetPlaneCount(IOSurfaceRef s) { return 0; }
size_t IOSurfaceAlignProperty(CFStringRef p, size_t v) { size_t a = p && CFEqual(p, kIOSurfaceBytesPerRow) ? 64 : p && CFEqual(p, kIOSurfaceAllocSize) ? 4096 : 1; return v > SIZE_MAX - a ? v : (v + a - 1) / a * a; }
size_t IOSurfaceGetPropertyMaximum(CFStringRef p) { return p && (CFEqual(p, kIOSurfaceWidth) || CFEqual(p, kIOSurfaceHeight)) ? 16384 : MOST; }
void *IOSurfaceGetBaseAddress(IOSurfaceRef s) { return s ? S(s)->_memory : NULL; } uint32_t IOSurfaceGetPixelFormat(IOSurfaceRef s) { return s ? S(s)->_format : 0; }
void IOSurfaceSetValue(IOSurfaceRef s, CFStringRef k, CFTypeRef v) { if (s && k && v) @synchronized(S(s)) { [S(s)->_values setObject:(id)v forKey:(id)k]; } }
void IOSurfaceRemoveValue(IOSurfaceRef s, CFStringRef k) { if (s && k) @synchronized(S(s)) { [S(s)->_values removeObjectForKey:(id)k]; } }
CFTypeRef IOSurfaceCopyValue(IOSurfaceRef s, CFStringRef k) { if (!s || !k) return NULL; @synchronized(S(s)) { return (CFTypeRef)[[S(s)->_values objectForKey:(id)k] retain]; } }
void IOSurfaceIncrementUseCount(IOSurfaceRef s) { if (s) S(s)->_uses++; } void IOSurfaceDecrementUseCount(IOSurfaceRef s) { if (s) S(s)->_uses--; } int32_t IOSurfaceGetUseCount(IOSurfaceRef s) { return s ? S(s)->_uses : 0; } Boolean IOSurfaceIsInUse(IOSurfaceRef s) { return s && S(s)->_uses > 0; }
