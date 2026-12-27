// Memory for pictures that a program shares with layers and with its other
// processes. A page before the picture describes it, so a port to the memory
// is all that another process needs.
#import <Foundation/Foundation.h>
#include <IOSurface/IOSurface.h>
#include <unistd.h>
#include <mach/mach_vm.h>
#include <stdatomic.h>

#define NAME(k) const CFStringRef k = CFSTR(#k);
NAME(kIOSurfaceAllocSize) NAME(kIOSurfaceWidth) NAME(kIOSurfaceHeight) NAME(kIOSurfaceBytesPerRow) NAME(kIOSurfaceBytesPerElement)
NAME(kIOSurfaceElementWidth) NAME(kIOSurfaceElementHeight) NAME(kIOSurfaceOffset) NAME(kIOSurfacePixelFormat) NAME(kIOSurfaceIsGlobal)
NAME(kIOSurfaceName) NAME(kIOSurfaceColorSpace) NAME(kIOSurfaceCacheMode)
NAME(kIOSurfacePlaneInfo) NAME(kIOSurfacePlaneWidth) NAME(kIOSurfacePlaneHeight) NAME(kIOSurfacePlaneBytesPerRow)
NAME(kIOSurfacePlaneBytesPerElement) NAME(kIOSurfacePlaneOffset) NAME(kIOSurfacePlaneSize)

enum { MOST_PLANES = 4, MARK = 0x46525553, PAGE = 16384, BAD_ARGUMENT = (int)0xe00002c2 };
#define MOST ((size_t)1 << 30)
typedef struct { size_t width, height, row, element, offset; } Plane;
typedef struct {
  uint32_t mark, number, format, planes;
  size_t size;       // of the picture alone
  Plane whole, plane[MOST_PLANES];
  _Atomic uint32_t seed;
  _Atomic int32_t uses;
  _Atomic uint32_t begun, ended; // work of the graphics card on the picture, of all processes
} Shared;

@interface IOSurface : NSObject { @public Shared *_s; mach_port_t _port; NSMutableDictionary *_values; _Atomic BOOL _late; }
@end
static CFMutableDictionaryRef known; // the surfaces of this process by their number, not retained
#define KEY(n) ((const void *)(uintptr_t)(n))
static size_t value(NSDictionary *d, CFStringRef k, size_t other) {
  NSNumber *n = [d objectForKey:(id)k];
  if (![n isKindOfClass:[NSNumber class]]) return other;
  long long v = [n longLongValue];
  return v < 0 || (size_t)v > MOST ? MOST + 1 : (size_t)v;
}
static bool fits(const Plane *p, size_t size) {
  return p->width && p->height && p->element && p->width <= 1 << 16 && p->height <= 1 << 16 && p->element <= 16 && p->row <= MOST && p->row >= p->width * p->element
      && p->offset <= size && p->row * p->height <= size - p->offset;
}
static uint32_t new_number(void) { uint32_t n; do arc4random_buf(&n, sizeof n); while (!n || CFDictionaryGetValue(known, KEY(n))); return n; }

@implementation IOSurface
+ (void)initialize { if (self == [IOSurface class]) known = CFDictionaryCreateMutable(NULL, 0, NULL, NULL); }
- (BOOL)map:(size_t)size {
  mach_vm_address_t at = 0;
  if (mach_vm_map(mach_task_self(), &at, PAGE + size, 0, VM_FLAGS_ANYWHERE, _port, 0, 0, VM_PROT_READ | VM_PROT_WRITE, VM_PROT_READ | VM_PROT_WRITE, VM_INHERIT_SHARE)) return NO;
  _s = (Shared *)at; return YES;
}
- (id)initWithProperties:(NSDictionary *)p {
  if (!(self = [super init])) return nil;
  Shared s = {.mark = MARK};
  NSNumber *format = [p objectForKey:(id)kIOSurfacePixelFormat]; // four letters, not a size
  s.format = [format isKindOfClass:[NSNumber class]] ? (uint32_t)[format longLongValue] : 'BGRA';
  s.whole.width = value(p, kIOSurfaceWidth, 0); s.whole.height = value(p, kIOSurfaceHeight, 0);
  NSArray *planes = [p objectForKey:(id)kIOSurfacePlaneInfo]; size_t need = 0;
  if ([planes isKindOfClass:[NSArray class]] && [planes count]) {
    if ([planes count] > MOST_PLANES) { [self release]; return nil; }
    for (NSDictionary *d in planes) {
      Plane *q = &s.plane[s.planes++];
      q->width = value(d, kIOSurfacePlaneWidth, 0); q->height = value(d, kIOSurfacePlaneHeight, 0); q->element = value(d, kIOSurfacePlaneBytesPerElement, 1);
      q->row = value(d, kIOSurfacePlaneBytesPerRow, IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, q->width * q->element)); q->offset = value(d, kIOSurfacePlaneOffset, need);
      if (!fits(q, 2 * MOST)) { [self release]; return nil; }
      need = MAX(need, IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, q->offset + q->row * q->height));
    }
    s.whole.element = s.plane[0].element; s.whole.row = s.plane[0].row;
  } else {
    s.whole.element = value(p, kIOSurfaceBytesPerElement, 4); s.whole.row = value(p, kIOSurfaceBytesPerRow, IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, s.whole.width * s.whole.element));
    if (!fits(&s.whole, 2 * MOST)) { [self release]; return nil; }
    need = s.whole.row * s.whole.height;
  }
  s.size = value(p, kIOSurfaceAllocSize, need);
  if (!s.whole.width || !s.whole.height || s.size < need || s.size > MOST) { [self release]; return nil; }
  memory_object_size_t all = PAGE + s.size;
  if (mach_make_memory_entry_64(mach_task_self(), &all, 0, MAP_MEM_NAMED_CREATE | VM_PROT_READ | VM_PROT_WRITE, &_port, MACH_PORT_NULL) || ![self map:s.size]) { [self release]; return nil; }
  @synchronized ((id)known) { s.number = new_number(); *_s = s; CFDictionarySetValue(known, KEY(s.number), self); }
  _values = [[NSMutableDictionary alloc] init];
  return self;
}
// Takes over the port. What another process wrote there is checked.
- (id)initWithPort:(mach_port_t)port {
  if (!(self = [super init])) { mach_port_deallocate(mach_task_self(), port); return nil; }
  _port = port; if (![self map:0]) { [self release]; return nil; }
  Shared s = *_s; mach_vm_deallocate(mach_task_self(), (mach_vm_address_t)_s, PAGE); _s = NULL;
  bool good = s.mark == MARK && s.number && s.size <= MOST && s.planes <= MOST_PLANES && (s.planes || fits(&s.whole, s.size));
  for (uint32_t i = 0; good && i < s.planes; i++) good = fits(&s.plane[i], s.size);
  if (!good || ![self map:s.size]) { [self release]; return nil; }
  _values = [[NSMutableDictionary alloc] init];
  return self;
}
// Another thread may look the number up while the last reference goes.
- (oneway void)release { @synchronized ((id)known) { [super release]; } }
- (void)dealloc {
  if (_s) { if (CFDictionaryGetValue(known, KEY(_s->number)) == self) CFDictionaryRemoveValue(known, KEY(_s->number)); mach_vm_deallocate(mach_task_self(), (mach_vm_address_t)_s, PAGE + _s->size); }
  if (_port) mach_port_deallocate(mach_task_self(), _port);
  [_values release]; [super dealloc];
}
- (NSInteger)width { return (NSInteger)_s->whole.width; }
- (NSInteger)height { return (NSInteger)_s->whole.height; }
- (NSInteger)bytesPerRow { return (NSInteger)_s->whole.row; }
- (void *)baseAddress { return IOSurfaceGetBaseAddress((IOSurfaceRef)self); }
@end

#define S(s) (((IOSurface *)(s))->_s)
#define VALUES(s) (((IOSurface *)(s))->_values)
IOSurfaceRef IOSurfaceCreate(CFDictionaryRef p) { return p ? (IOSurfaceRef)[[IOSurface alloc] initWithProperties:(NSDictionary *)p] : NULL; }
IOSurfaceRef IOSurfaceLookup(IOSurfaceID n) { [IOSurface class]; @synchronized ((id)known) { return (IOSurfaceRef)[(id)CFDictionaryGetValue(known, KEY(n)) retain]; } }
mach_port_t IOSurfaceCreateMachPort(IOSurfaceRef s) {
  if (!s) return MACH_PORT_NULL;
  mach_port_t port = ((IOSurface *)s)->_port;
  return mach_port_mod_refs(mach_task_self(), port, MACH_PORT_RIGHT_SEND, 1) ? MACH_PORT_NULL : port;
}
IOSurfaceRef IOSurfaceLookupFromMachPort(mach_port_t port) {
  if (!port || mach_port_mod_refs(mach_task_self(), port, MACH_PORT_RIGHT_SEND, 1)) return NULL;
  [IOSurface class];
  @synchronized ((id)known) {
    IOSurface *new = [[IOSurface alloc] initWithPort:port]; if (!new) return NULL;
    // The process may know it already, then the values stay together.
    IOSurface *old = (IOSurface *)CFDictionaryGetValue(known, KEY(new->_s->number));
    if (old) { [old retain]; [new release]; return (IOSurfaceRef)old; }
    CFDictionarySetValue(known, KEY(new->_s->number), new);
    return (IOSurfaceRef)new;
  }
}
CFTypeID IOSurfaceGetTypeID(void) { static CFTypeID t; if (!t) { NSObject *o = [[NSObject alloc] init]; t = CFGetTypeID((CFTypeRef)o); [o release]; } return t; } // that of all objects
IOSurfaceID IOSurfaceGetID(IOSurfaceRef s) { return s ? S(s)->number : 0; }
// Who reads the picture waits for the graphics card, also when another process
// gave it the work. That one may have ended in between: after a second the
// picture is taken as it is, and from then on without waiting until all is done once.
void MXESurfaceBegin(IOSurfaceRef s) { S(s)->begun++; }
void MXESurfaceEnd(IOSurfaceRef s) { S(s)->ended++; }
BOOL MXESurfaceWait(IOSurfaceRef s) {
  uint32_t until = S(s)->begun; IOSurface *o = (IOSurface *)s;
  for (int i = 0; (int32_t)(S(s)->ended - until) < 0; i++) { if (o->_late || i == 2000) { o->_late = YES; return NO; } usleep(500); }
  o->_late = NO; return YES;
}
int IOSurfaceLock(IOSurfaceRef s, uint32_t o, uint32_t *seed) { if (!s) return BAD_ARGUMENT; MXESurfaceWait(s); if (seed) *seed = S(s)->seed; return 0; }
int IOSurfaceUnlock(IOSurfaceRef s, uint32_t o, uint32_t *seed) { if (!s) return BAD_ARGUMENT; if (!(o & kIOSurfaceLockReadOnly)) S(s)->seed++; if (seed) *seed = S(s)->seed; return 0; }
uint32_t IOSurfaceGetSeed(IOSurfaceRef s) { return s ? S(s)->seed : 0; }

void *IOSurfaceGetBaseAddress(IOSurfaceRef s) { return s ? (char *)S(s) + PAGE : NULL; }
uint32_t IOSurfaceGetPixelFormat(IOSurfaceRef s) { return s ? S(s)->format : 0; }
size_t IOSurfaceGetAllocSize(IOSurfaceRef s) { return s ? S(s)->size : 0; }
size_t IOSurfaceGetPlaneCount(IOSurfaceRef s) { return s ? S(s)->planes : 0; }
// Without planes, the first one is the whole picture.
static const Plane *plane(IOSurfaceRef s, size_t i) { return !s ? NULL : i < S(s)->planes ? &S(s)->plane[i] : !i ? &S(s)->whole : NULL; }
#define SIZE(WHAT, FIELD) \
  size_t IOSurfaceGet##WHAT(IOSurfaceRef s) { return s ? S(s)->whole.FIELD : 0; } \
  size_t IOSurfaceGet##WHAT##OfPlane(IOSurfaceRef s, size_t i) { const Plane *p = plane(s, i); return p ? p->FIELD : 0; }
SIZE(Width, width) SIZE(Height, height) SIZE(BytesPerRow, row) SIZE(BytesPerElement, element)
void *IOSurfaceGetBaseAddressOfPlane(IOSurfaceRef s, size_t i) { const Plane *p = plane(s, i); return p ? (char *)IOSurfaceGetBaseAddress(s) + p->offset : NULL; }

size_t IOSurfaceAlignProperty(CFStringRef p, size_t v) { size_t a = p && CFEqual(p, kIOSurfaceBytesPerRow) ? 64 : p && CFEqual(p, kIOSurfaceAllocSize) ? 4096 : 1; return v > SIZE_MAX - a ? v : (v + a - 1) / a * a; }
size_t IOSurfaceGetPropertyMaximum(CFStringRef p) { return p && (CFEqual(p, kIOSurfaceWidth) || CFEqual(p, kIOSurfaceHeight)) ? 16384 : MOST; }
// Values stay in the process that set them.
void IOSurfaceSetValue(IOSurfaceRef s, CFStringRef k, CFTypeRef v) { if (s && k && v) @synchronized (VALUES(s)) { [VALUES(s) setObject:(id)v forKey:(id)k]; } }
void IOSurfaceRemoveValue(IOSurfaceRef s, CFStringRef k) { if (s && k) @synchronized (VALUES(s)) { [VALUES(s) removeObjectForKey:(id)k]; } }
CFTypeRef IOSurfaceCopyValue(IOSurfaceRef s, CFStringRef k) { if (!s || !k) return NULL; @synchronized (VALUES(s)) { return (CFTypeRef)[[VALUES(s) objectForKey:(id)k] retain]; } }
void IOSurfaceIncrementUseCount(IOSurfaceRef s) { if (s) S(s)->uses++; }
void IOSurfaceDecrementUseCount(IOSurfaceRef s) { if (s) S(s)->uses--; }
int32_t IOSurfaceGetUseCount(IOSurfaceRef s) { return s ? S(s)->uses : 0; }
Boolean IOSurfaceIsInUse(IOSurfaceRef s) { return s && S(s)->uses > 0; }
