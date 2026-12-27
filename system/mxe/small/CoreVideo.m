// The beat of the display: 60 calls in a second on a thread of its own.
#include <IOSurface/IOSurface.h>
#import <Foundation/Foundation.h>
#include "../foundation/type.h"
#include <CoreGraphics/CoreGraphics.h>
#include <stdlib.h>
#include <string.h>
#include <mach/mach_time.h>
#include <pthread.h>
typedef struct { int16_t subseconds, subsecondDivisor; uint32_t counter, type, flags; int16_t hours, minutes, seconds, frames; } Smpte;
typedef struct { uint32_t version; int32_t videoTimeScale; int64_t videoTime; uint64_t hostTime; double rateScalar; int64_t videoRefreshPeriod; Smpte smpte; uint64_t flags, reserved; } Stamp;
typedef struct { int64_t value; int32_t scale, flags; } Time;
@interface MXEDisplayLink : NSObject { @public pthread_mutex_t _lock; pthread_cond_t _bell; pthread_t _thread; BOOL _made, _running, _ending; int32_t (*_call)(id, const Stamp *, const Stamp *, uint64_t, uint64_t *, void *); void *_info; int32_t (^_block)(id, const Stamp *, const Stamp *, uint64_t, uint64_t *); }
@end
#define BEAT 16666667ull
static uint64_t nanoseconds(void) { mach_timebase_info_data_t t; mach_timebase_info(&t); return mach_absolute_time() * t.numer / t.denom; }
static Stamp stamp(uint64_t ns, uint64_t n) { mach_timebase_info_data_t t; mach_timebase_info(&t); Stamp s = {0}; s.videoTimeScale = 60000; s.videoTime = (int64_t)n * 1000; s.hostTime = ns * t.denom / t.numer; s.rateScalar = 1; s.videoRefreshPeriod = 1000; s.flags = 0xf; return s; }
static _Atomic long running, beats, starts;
void _MXEDisplayLinkState(long out[3]) { out[0] = running; out[1] = beats; out[2] = starts; }
static void *beat(void *x) {
  MXEDisplayLink *l = x; pthread_setname_np("CVDisplayLink"); uint64_t next = nanoseconds(), n = 0; pthread_mutex_lock(&l->_lock); while (!l->_ending) {
    if (!l->_running) { pthread_cond_wait(&l->_bell, &l->_lock); next = nanoseconds(); continue; } pthread_mutex_unlock(&l->_lock); uint64_t now = nanoseconds(); next += BEAT; if (next < now) next = now + BEAT; struct timespec w = {0, (long)(next - now)}; if (next > now) nanosleep(&w, NULL);
    @autoreleasepool { Stamp a = stamp(nanoseconds(), n), b = stamp(next + BEAT, ++n); uint64_t out = 0; if (l->_running) { beats++; if (l->_block) l->_block(l, &a, &b, 0, &out); else if (l->_call) l->_call(l, &a, &b, 0, &out, l->_info); } } pthread_mutex_lock(&l->_lock); }
  pthread_mutex_unlock(&l->_lock); return NULL;
}
@implementation MXEDisplayLink
- (id)init { if ((self = [super init])) { pthread_mutex_init(&_lock, NULL); pthread_cond_init(&_bell, NULL); } return self; }
- (void)dealloc { [self _run:NO]; if (_made) { pthread_mutex_lock(&_lock); _ending = YES; pthread_cond_signal(&_bell); pthread_mutex_unlock(&_lock); if (pthread_equal(_thread, pthread_self())) { pthread_detach(_thread); return; } pthread_join(_thread, NULL); } [_block release]; pthread_cond_destroy(&_bell); pthread_mutex_destroy(&_lock); [super dealloc]; }
- (void)_run:(BOOL)y { pthread_mutex_lock(&_lock); if (y != _running) { running += y ? 1 : -1; starts += y; } _running = y; if (y && !_made) _made = !pthread_create(&_thread, NULL, beat, self); pthread_cond_signal(&_bell); pthread_mutex_unlock(&_lock); }
@end
#define L(x) ((MXEDisplayLink *)(x))
enum { WRONG = -6661, RUNS = -6671, STOPPED = -6672 };
int32_t CVDisplayLinkCreateWithCGDisplay(uint32_t d, CFTypeRef *out) { if (!out) return WRONG; *out = (CFTypeRef)[[MXEDisplayLink alloc] init]; return 0; } int32_t CVDisplayLinkCreateWithActiveCGDisplays(CFTypeRef *out) { return CVDisplayLinkCreateWithCGDisplay(1, out); }
int32_t CVDisplayLinkSetCurrentCGDisplay(CFTypeRef l, uint32_t d) { return 0; } int32_t CVDisplayLinkSetCurrentCGDisplayFromOpenGLContext(CFTypeRef l, void *context, void *format) { return 0; } uint32_t CVDisplayLinkGetCurrentCGDisplay(CFTypeRef l) { return 1; }
int32_t CVDisplayLinkSetOutputCallback(CFTypeRef l, void *f, void *info) { if (!l) return WRONG; L(l)->_info = info; L(l)->_call = f; return 0; } int32_t CVDisplayLinkSetOutputHandler(CFTypeRef l, id b) { if (!l) return WRONG; id old = L(l)->_block; L(l)->_block = [b copy]; [old release]; return 0; }
int32_t CVDisplayLinkStart(CFTypeRef l) { if (!l) return WRONG; if (L(l)->_running) return RUNS; [L(l) _run:YES]; return 0; } int32_t CVDisplayLinkStop(CFTypeRef l) { if (!l) return WRONG; if (!L(l)->_running) return STOPPED; [L(l) _run:NO]; return 0; } Boolean CVDisplayLinkIsRunning(CFTypeRef l) { return l && L(l)->_running; }
Time CVDisplayLinkGetNominalOutputVideoRefreshPeriod(CFTypeRef l) { return (Time){1000, 60000, 0}; } double CVDisplayLinkGetActualOutputVideoRefreshPeriod(CFTypeRef l) { return 1 / 60.; }
CFTypeRef CVDisplayLinkRetain(CFTypeRef l) { return l ? CFRetain(l) : NULL; } void CVDisplayLinkRelease(CFTypeRef l) { if (l) CFRelease(l); }
uint64_t CVGetCurrentHostTime(void) { return mach_absolute_time(); } double CVGetHostClockFrequency(void) { mach_timebase_info_data_t t; mach_timebase_info(&t); return 1e9 * t.denom / t.numer; }

// ---- Pictures of a video: memory with a format, in one part or in several.
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kCVPixelBufferPixelFormatTypeKey, "PixelFormatType") KEY(kCVPixelBufferWidthKey, "Width") KEY(kCVPixelBufferHeightKey, "Height") KEY(kCVPixelBufferBytesPerRowAlignmentKey, "BytesPerRowAlignment") KEY(kCVPixelBufferIOSurfacePropertiesKey, "IOSurfaceProperties") KEY(kCVPixelBufferIOSurfaceOpenGLTextureCompatibilityKey, "IOSurfaceOpenGLTextureCompatibility") KEY(kCVPixelBufferIOSurfaceCoreAnimationCompatibilityKey, "IOSurfaceCoreAnimationCompatibility") KEY(kCVPixelBufferIOSurfaceOpenGLFBOCompatibilityKey, "IOSurfaceOpenGLFBOCompatibility")
KEY(kCVPixelBufferMemoryAllocatorKey, "MemoryAllocator") KEY(kCVPixelBufferExtendedPixelsLeftKey, "ExtendedPixelsLeft") KEY(kCVPixelBufferExtendedPixelsRightKey, "ExtendedPixelsRight") KEY(kCVPixelBufferExtendedPixelsTopKey, "ExtendedPixelsTop") KEY(kCVPixelBufferExtendedPixelsBottomKey, "ExtendedPixelsBottom") KEY(kCVPixelBufferPlaneAlignmentKey, "PlaneAlignment")
KEY(kCVPixelBufferCGBitmapContextCompatibilityKey, "CGBitmapContextCompatibility") KEY(kCVPixelBufferCGImageCompatibilityKey, "CGImageCompatibility") KEY(kCVPixelBufferOpenGLCompatibilityKey, "OpenGLCompatibility") KEY(kCVPixelBufferMetalCompatibilityKey, "MetalCompatibility") KEY(kCVPixelBufferPoolMinimumBufferCountKey, "MinimumBufferCount") KEY(kCVPixelBufferPoolMaximumBufferAgeKey, "MaximumBufferAge")
KEY(kCVImageBufferCleanApertureKey, "CVCleanAperture") KEY(kCVImageBufferPixelAspectRatioKey, "CVPixelAspectRatio") KEY(kCVImageBufferPixelAspectRatioHorizontalSpacingKey, "HorizontalSpacing") KEY(kCVImageBufferPixelAspectRatioVerticalSpacingKey, "VerticalSpacing") KEY(kCVImageBufferDisplayDimensionsKey, "CVDisplayDimensions") KEY(kCVImageBufferCGColorSpaceKey, "CGColorSpace") KEY(kCVImageBufferGammaLevelKey, "CVImageBufferGammaLevel")
KEY(kCVImageBufferYCbCrMatrixKey, "CVImageBufferYCbCrMatrix") KEY(kCVImageBufferYCbCrMatrix_ITU_R_709_2, "ITU_R_709_2") KEY(kCVImageBufferYCbCrMatrix_ITU_R_601_4, "ITU_R_601_4") KEY(kCVImageBufferYCbCrMatrix_SMPTE_240M_1995, "SMPTE_240M_1995") KEY(kCVImageBufferYCbCrMatrix_ITU_R_2020, "ITU_R_2020")
KEY(kCVImageBufferColorPrimariesKey, "CVImageBufferColorPrimaries") KEY(kCVImageBufferColorPrimaries_ITU_R_709_2, "ITU_R_709_2") KEY(kCVImageBufferColorPrimaries_EBU_3213, "EBU_3213") KEY(kCVImageBufferColorPrimaries_SMPTE_C, "SMPTE_C") KEY(kCVImageBufferColorPrimaries_ITU_R_2020, "ITU_R_2020") KEY(kCVImageBufferColorPrimaries_P3_D65, "P3_D65")
KEY(kCVImageBufferTransferFunctionKey, "CVImageBufferTransferFunction") KEY(kCVImageBufferTransferFunction_ITU_R_709_2, "ITU_R_709_2") KEY(kCVImageBufferTransferFunction_SMPTE_240M_1995, "SMPTE_240M_1995") KEY(kCVImageBufferTransferFunction_UseGamma, "UseGamma") KEY(kCVImageBufferTransferFunction_ITU_R_2020, "ITU_R_2020") KEY(kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ, "SMPTE_ST_2084_PQ") KEY(kCVImageBufferTransferFunction_ITU_R_2100_HLG, "ITU_R_2100_HLG") KEY(kCVImageBufferTransferFunction_sRGB, "IEC_sRGB")
KEY(kCVImageBufferFieldCountKey, "CVFieldCount") KEY(kCVImageBufferFieldDetailKey, "CVFieldDetail") KEY(kCVImageBufferChromaLocationTopFieldKey, "CVImageBufferChromaLocationTopField") KEY(kCVImageBufferChromaLocationBottomFieldKey, "CVImageBufferChromaLocationBottomField")
KEY(kCVImageBufferChromaLocation_Left, "Left") KEY(kCVImageBufferChromaLocation_Center, "Center") KEY(kCVImageBufferChromaLocation_TopLeft, "TopLeft") KEY(kCVImageBufferChromaLocation_Top, "Top") KEY(kCVImageBufferChromaLocation_BottomLeft, "BottomLeft") KEY(kCVImageBufferChromaLocation_Bottom, "Bottom") KEY(kCVImageBufferChromaLocation_DV420, "DV 4:2:0")
enum { NO_MEMORY = -6662, BAD_FORMAT = -6680, BAD_SIZE = -6681, BAD_ATTRIBUTES = -6682, FULL = -6689, SHARED = 1 };
typedef struct { size_t width, height, row, at; } Part;
// For each part: bits of a sample position, and how many pixels share it across and down.
typedef struct { uint32_t name; int parts; struct { uint8_t bits, across, down; } part[3]; } Format;
#define F(a, b, c, d) ((uint32_t)a << 24 | b << 16 | c << 8 | d)
static const Format formats[] = {
  {32, 1, {{32, 1, 1}}}, {F('B', 'G', 'R', 'A'), 1, {{32, 1, 1}}}, {F('A', 'B', 'G', 'R'), 1, {{32, 1, 1}}}, {F('R', 'G', 'B', 'A'), 1, {{32, 1, 1}}}, {24, 1, {{24, 1, 1}}}, {F('2', '4', 'B', 'G'), 1, {{24, 1, 1}}}, {16, 1, {{16, 1, 1}}}, {F('L', '5', '6', '5'), 1, {{16, 1, 1}}}, {F('L', '5', '5', '5'), 1, {{16, 1, 1}}},
  {F('L', '0', '0', '8'), 1, {{8, 1, 1}}}, {F('L', '0', '1', '6'), 1, {{16, 1, 1}}}, {F('2', 'v', 'u', 'y'), 1, {{16, 1, 1}}}, {F('y', 'u', 'v', 's'), 1, {{16, 1, 1}}}, {F('y', 'u', 'v', 'f'), 1, {{16, 1, 1}}}, {F('l', '1', '0', 'r'), 1, {{32, 1, 1}}}, {F('R', 'G', 'h', 'A'), 1, {{64, 1, 1}}}, {F('b', '6', '4', 'a'), 1, {{64, 1, 1}}}, {F('L', '0', '0', 'f'), 1, {{32, 1, 1}}}, {F('2', 'C', '0', '8'), 1, {{16, 1, 1}}},
  {F('4', '2', '0', 'v'), 2, {{8, 1, 1}, {16, 2, 2}}}, {F('4', '2', '0', 'f'), 2, {{8, 1, 1}, {16, 2, 2}}}, {F('4', '2', '2', 'v'), 2, {{8, 1, 1}, {16, 2, 1}}}, {F('4', '2', '2', 'f'), 2, {{8, 1, 1}, {16, 2, 1}}}, {F('4', '4', '4', 'v'), 2, {{8, 1, 1}, {16, 1, 1}}}, {F('4', '4', '4', 'f'), 2, {{8, 1, 1}, {16, 1, 1}}},
  {F('x', '4', '2', '0'), 2, {{16, 1, 1}, {32, 2, 2}}}, {F('x', 'f', '2', '0'), 2, {{16, 1, 1}, {32, 2, 2}}}, {F('x', '4', '2', '2'), 2, {{16, 1, 1}, {32, 2, 1}}}, {F('x', '4', '4', '4'), 2, {{16, 1, 1}, {32, 1, 1}}}, {F('y', '4', '2', '0'), 3, {{8, 1, 1}, {8, 2, 2}, {8, 2, 2}}}, {F('f', '4', '2', '0'), 3, {{8, 1, 1}, {8, 2, 2}, {8, 2, 2}}}};
@interface MXEPixelBuffer : NSObject { @public uint32_t _format; int _parts; size_t _width, _height, _size; Part _part[3]; uint8_t *_memory; void *_outside[3]; void (*_done)(void *, const void *); void (*_doneParts)(void *, const void *, size_t, size_t, const void **); void *_info; NSMutableDictionary *_notes, *_quiet; id _pool; IOSurfaceRef _surface; }
@end
@interface MXEPixelPool : NSObject { @public NSDictionary *_wanted; NSMutableArray *_free, *_surfaces; pthread_mutex_t _lock; size_t _out; }
- (void)back:(void *)memory size:(size_t)n;
- (void)backSurface:(IOSurfaceRef)s;
@end
CF_TYPE(CVPixelBuffer)
@implementation MXEPixelBuffer
TYPE_ID(CVPixelBuffer)
- (void)dealloc { if (_surface && _pool) [_pool backSurface:_surface]; if (_surface) CFRelease(_surface); if (_done) _done(_info, _outside[0]); if (_doneParts) _doneParts(_info, _memory, _size, (size_t)_parts, (const void **)_outside); else if (_memory) { if (_pool) [_pool back:_memory size:_size]; else free(_memory); } [_pool release]; [_notes release]; [_quiet release]; [super dealloc]; }
@end
@implementation MXEPixelPool
- (id)init { if ((self = [super init])) { _free = [[NSMutableArray alloc] init]; _surfaces = [[NSMutableArray alloc] init]; pthread_mutex_init(&_lock, NULL); } return self; }
- (void)dealloc { for (NSValue *v in _free) free([v pointerValue]); [_free release]; [_surfaces release]; [_wanted release]; pthread_mutex_destroy(&_lock); [super dealloc]; }
- (void)back:(void *)m size:(size_t)n { pthread_mutex_lock(&_lock); _out--; if ([_free count] < 16) [_free addObject:[NSValue valueWithPointer:m]]; else free(m); pthread_mutex_unlock(&_lock); }
// A surface that the program or another process still uses waits here until that ends.
- (void)backSurface:(IOSurfaceRef)s { pthread_mutex_lock(&_lock); _out--; if (CFGetRetainCount(s) == 1 && [_surfaces count] < 16) [_surfaces addObject:(id)s]; pthread_mutex_unlock(&_lock); }
- (IOSurfaceRef)takeSurface { IOSurfaceRef found = NULL; pthread_mutex_lock(&_lock); _out++; for (NSUInteger i = 0; !found && i < [_surfaces count]; i++) { IOSurfaceRef s = (IOSurfaceRef)[_surfaces objectAtIndex:i]; if (IOSurfaceIsInUse(s)) continue; found = (IOSurfaceRef)CFRetain(s); [_surfaces removeObjectAtIndex:i]; } pthread_mutex_unlock(&_lock); return found; }
- (void *)take { pthread_mutex_lock(&_lock); void *m = [[_free lastObject] pointerValue]; if (m) [_free removeLastObject]; _out++; pthread_mutex_unlock(&_lock); return m; }
@end
#define B(x) ((MXEPixelBuffer *)(x))
static int32_t make(size_t w, size_t h, uint32_t name, NSDictionary *d, MXEPixelPool *pool, CFTypeRef *out) {
  if (!out) return WRONG; *out = NULL; if (!w || !h || w > 1 << 16 || h > 1 << 16) return BAD_SIZE;
  const Format *f = NULL; for (size_t i = 0; i < sizeof formats / sizeof *formats; i++) if (formats[i].name == name) f = formats + i; if (!f) return BAD_FORMAT;
  size_t align = (size_t)[[d objectForKey:(id)kCVPixelBufferBytesPerRowAlignmentKey] integerValue]; if (align < 64 || align > 4096 || align & (align - 1)) align = 64;
  if (align < 256 && [[d objectForKey:(id)kCVPixelBufferMetalCompatibilityKey] boolValue]) align = 256; // rows and parts that graphics cards can use in place
  MXEPixelBuffer *b = [[MXEPixelBuffer alloc] init]; b->_format = name; b->_parts = f->parts; b->_width = w; b->_height = h;
  for (int i = 0; i < f->parts; i++) { Part *p = b->_part + i; p->width = (w + f->part[i].across - 1) / f->part[i].across; p->height = (h + f->part[i].down - 1) / f->part[i].down; p->row = (p->width * f->part[i].bits / 8 + align - 1) & ~(align - 1); if (align >= 256) b->_size = (b->_size + 4095) & ~(size_t)4095; p->at = b->_size; b->_size += p->row * p->height; }
  // Such a buffer can be the contents of a layer. Its memory belongs to the surface then.
  BOOL shared = [d objectForKey:(id)kCVPixelBufferIOSurfacePropertiesKey] || [[d objectForKey:(id)kCVPixelBufferIOSurfaceCoreAnimationCompatibilityKey] boolValue] || [[d objectForKey:(id)kCVPixelBufferIOSurfaceOpenGLTextureCompatibilityKey] boolValue];
  if (shared) {
    if (!(b->_surface = [pool takeSurface])) {
      NSMutableDictionary *p = [NSMutableDictionary dictionaryWithDictionary:@{(id)kIOSurfaceWidth: @(w), (id)kIOSurfaceHeight: @(h), (id)kIOSurfaceBytesPerElement: @(f->part[0].bits / 8), (id)kIOSurfaceBytesPerRow: @(b->_part[0].row), (id)kIOSurfacePixelFormat: @(name), (id)kIOSurfaceAllocSize: @(b->_size)}];
      NSMutableArray *planes = [NSMutableArray array]; for (int i = 0; i < f->parts && f->parts > 1; i++) { Part *q = b->_part + i; [planes addObject:@{(id)kIOSurfacePlaneWidth: @(q->width), (id)kIOSurfacePlaneHeight: @(q->height), (id)kIOSurfacePlaneBytesPerRow: @(q->row), (id)kIOSurfacePlaneOffset: @(q->at), (id)kIOSurfacePlaneBytesPerElement: @(f->part[i].bits / 8)}]; }
      if (f->parts > 1) [p setObject:planes forKey:(id)kIOSurfacePlaneInfo]; b->_surface = IOSurfaceCreate((CFDictionaryRef)p);
    }
    if (!b->_surface) { [b release]; return NO_MEMORY; } b->_pool = [pool retain]; for (int i = 0; i < f->parts; i++) b->_outside[i] = IOSurfaceGetBaseAddressOfPlane(b->_surface, (size_t)i); *out = (CFTypeRef)b; return 0;
  }
  void *m = [pool take]; if (!m && posix_memalign(&m, 4096, b->_size)) m = NULL; else if (!pool) memset(m, 0, b->_size); b->_memory = m; b->_pool = [pool retain]; if (!m) { [b release]; return NO_MEMORY; }
  *out = (CFTypeRef)b; return 0;
}
int32_t CVPixelBufferCreate(CFAllocatorRef a, size_t w, size_t h, uint32_t f, CFDictionaryRef d, CFTypeRef *out) { return make(w, h, f, (NSDictionary *)d, nil, out); }
int32_t CVPixelBufferCreateWithBytes(CFAllocatorRef a, size_t w, size_t h, uint32_t f, void *m, size_t row, void (*done)(void *, const void *), void *info, CFDictionaryRef d, CFTypeRef *out) {
  if (!out || !m) return WRONG; if (!w || !h) return BAD_SIZE; MXEPixelBuffer *b = [[MXEPixelBuffer alloc] init]; b->_format = f; b->_parts = 1; b->_width = w; b->_height = h; b->_size = row * h; b->_part[0] = (Part){w, h, row, 0}; b->_outside[0] = m; b->_done = done; b->_info = info; *out = (CFTypeRef)b; return 0;
}
int32_t CVPixelBufferCreateWithPlanarBytes(CFAllocatorRef a, size_t w, size_t h, uint32_t f, void *m, size_t size, size_t n, void *at[], size_t wide[], size_t high[], size_t row[], void (*done)(void *, const void *, size_t, size_t, const void **), void *info, CFDictionaryRef d, CFTypeRef *out) {
  if (!out || !at || !n || n > 3) return WRONG; if (!w || !h) return BAD_SIZE; MXEPixelBuffer *b = [[MXEPixelBuffer alloc] init]; b->_format = f; b->_parts = (int)n; b->_width = w; b->_height = h; for (size_t i = 0; i < n; i++) { b->_part[i] = (Part){wide[i], high[i], row[i], 0}; b->_outside[i] = at[i]; b->_size += row[i] * high[i]; } if (done) { b->_memory = m; b->_doneParts = done; b->_info = info; } *out = (CFTypeRef)b; return 0;
}
static bool planar(CFTypeRef b) { return b && (B(b)->_parts > 1); }
static void *memory(CFTypeRef b, size_t i) { return !b || i >= (size_t)B(b)->_parts ? NULL : B(b)->_outside[i] ? B(b)->_outside[i] : B(b)->_memory + B(b)->_part[i].at; }
CFTypeRef CVBufferRetain(CFTypeRef b) { return b ? CFRetain(b) : NULL; } void CVBufferRelease(CFTypeRef b) { if (b) CFRelease(b); } CFTypeRef CVPixelBufferRetain(CFTypeRef b) { return CVBufferRetain(b); } void CVPixelBufferRelease(CFTypeRef b) { CVBufferRelease(b); }
int32_t CVPixelBufferLockBaseAddress(CFTypeRef b, uint64_t f) { return !b || (B(b)->_surface && IOSurfaceLock(B(b)->_surface, f & 1, NULL)) ? WRONG : 0; } int32_t CVPixelBufferUnlockBaseAddress(CFTypeRef b, uint64_t f) { return !b || (B(b)->_surface && IOSurfaceUnlock(B(b)->_surface, f & 1, NULL)) ? WRONG : 0; }
size_t CVPixelBufferGetWidth(CFTypeRef b) { return b ? B(b)->_width : 0; } size_t CVPixelBufferGetHeight(CFTypeRef b) { return b ? B(b)->_height : 0; } uint32_t CVPixelBufferGetPixelFormatType(CFTypeRef b) { return b ? B(b)->_format : 0; } size_t CVPixelBufferGetDataSize(CFTypeRef b) { return b ? B(b)->_size : 0; }
void *CVPixelBufferGetBaseAddress(CFTypeRef b) { return memory(b, 0); } size_t CVPixelBufferGetBytesPerRow(CFTypeRef b) { return b ? B(b)->_part[0].row : 0; } Boolean CVPixelBufferIsPlanar(CFTypeRef b) { return planar(b); } size_t CVPixelBufferGetPlaneCount(CFTypeRef b) { return planar(b) ? (size_t)B(b)->_parts : 0; }
#define PART(N, x) size_t N(CFTypeRef b, size_t i) { return b && i < (size_t)B(b)->_parts ? B(b)->_part[i].x : 0; }
PART(CVPixelBufferGetWidthOfPlane, width) PART(CVPixelBufferGetHeightOfPlane, height) PART(CVPixelBufferGetBytesPerRowOfPlane, row) void *CVPixelBufferGetBaseAddressOfPlane(CFTypeRef b, size_t i) { return memory(b, i); }
void CVPixelBufferGetExtendedPixels(CFTypeRef b, size_t *l, size_t *r, size_t *t, size_t *u) { if (l) *l = 0; if (r) *r = 0; if (t) *t = 0; if (u) *u = 0; } int32_t CVPixelBufferFillExtendedPixels(CFTypeRef b) { return b ? 0 : WRONG; }
IOSurfaceRef CVPixelBufferGetIOSurface(CFTypeRef b) { return b ? B(b)->_surface : NULL; }
int32_t CVPixelBufferCreateWithIOSurface(CFAllocatorRef a, IOSurfaceRef s, CFDictionaryRef d, CFTypeRef *out) {
  if (!s || !out) return WRONG; MXEPixelBuffer *b = [[MXEPixelBuffer alloc] init]; b->_surface = (IOSurfaceRef)CFRetain(s); b->_format = IOSurfaceGetPixelFormat(s); size_t parts = IOSurfaceGetPlaneCount(s); b->_parts = parts > 3 ? 3 : parts ? (int)parts : 1; b->_width = IOSurfaceGetWidth(s); b->_height = IOSurfaceGetHeight(s); b->_size = IOSurfaceGetAllocSize(s);
  for (size_t i = 0; i < (size_t)b->_parts; i++) { b->_part[i] = (Part){IOSurfaceGetWidthOfPlane(s, i), IOSurfaceGetHeightOfPlane(s, i), IOSurfaceGetBytesPerRowOfPlane(s, i), 0}; b->_outside[i] = IOSurfaceGetBaseAddressOfPlane(s, i); } *out = (CFTypeRef)b; return 0;
}
CGSize CVImageBufferGetEncodedSize(CFTypeRef b) { return CGSizeMake(CVPixelBufferGetWidth(b), CVPixelBufferGetHeight(b)); } CGSize CVImageBufferGetDisplaySize(CFTypeRef b) { return CVImageBufferGetEncodedSize(b); } CGRect CVImageBufferGetCleanRect(CFTypeRef b) { CGSize s = CVImageBufferGetEncodedSize(b); return CGRectMake(0, 0, s.width, s.height); } Boolean CVImageBufferIsFlipped(CFTypeRef b) { return true; }
// Notes on a picture. Those with mode 1 go along to others.
void CVBufferSetAttachment(CFTypeRef b, CFStringRef k, CFTypeRef v, uint32_t mode) { if (!b || !k || !v) return; @synchronized (B(b)) { [B(b)->_notes removeObjectForKey:(id)k]; [B(b)->_quiet removeObjectForKey:(id)k]; NSMutableDictionary **d = mode == SHARED ? &B(b)->_notes : &B(b)->_quiet; if (!*d) *d = [[NSMutableDictionary alloc] init]; [*d setObject:(id)v forKey:(id)k]; } }
CFTypeRef CVBufferGetAttachment(CFTypeRef b, CFStringRef k, uint32_t *mode) { if (!b) return NULL; @synchronized (B(b)) { id v = [B(b)->_notes objectForKey:(id)k]; if (mode) *mode = v ? SHARED : 0; return (CFTypeRef)(v ? v : [B(b)->_quiet objectForKey:(id)k]); } } CFTypeRef CVBufferCopyAttachment(CFTypeRef b, CFStringRef k, uint32_t *mode) { return CVBufferRetain(CVBufferGetAttachment(b, k, mode)); }
Boolean CVBufferHasAttachment(CFTypeRef b, CFStringRef k) { return CVBufferGetAttachment(b, k, NULL) != NULL; } CFDictionaryRef CVBufferGetAttachments(CFTypeRef b, uint32_t mode) { return b ? (CFDictionaryRef)(mode == SHARED ? B(b)->_notes : B(b)->_quiet) : NULL; } CFDictionaryRef CVBufferCopyAttachments(CFTypeRef b, uint32_t mode) { @synchronized (B(b)) { return (CFDictionaryRef)[(NSDictionary *)CVBufferGetAttachments(b, mode) copy]; } }
void CVBufferSetAttachments(CFTypeRef b, CFDictionaryRef d, uint32_t mode) { for (id k in (NSDictionary *)d) CVBufferSetAttachment(b, (CFStringRef)k, (CFTypeRef)[(NSDictionary *)d objectForKey:k], mode); } void CVBufferPropagateAttachments(CFTypeRef a, CFTypeRef b) { if (a) CVBufferSetAttachments(b, (CFDictionaryRef)[[B(a)->_notes copy] autorelease], SHARED); }
void CVBufferRemoveAttachment(CFTypeRef b, CFStringRef k) { if (b) @synchronized (B(b)) { [B(b)->_notes removeObjectForKey:(id)k]; [B(b)->_quiet removeObjectForKey:(id)k]; } } void CVBufferRemoveAllAttachments(CFTypeRef b) { if (b) @synchronized (B(b)) { [B(b)->_notes removeAllObjects]; [B(b)->_quiet removeAllObjects]; } }
int32_t CVPixelBufferPoolCreate(CFAllocatorRef a, CFDictionaryRef p, CFDictionaryRef d, CFTypeRef *out) { if (!out) return WRONG; *out = NULL; if (!d) return BAD_ATTRIBUTES; MXEPixelPool *x = [[MXEPixelPool alloc] init]; x->_wanted = [(NSDictionary *)d copy]; *out = (CFTypeRef)x; return 0; }
CFTypeRef CVPixelBufferPoolRetain(CFTypeRef p) { return CVBufferRetain(p); } void CVPixelBufferPoolRelease(CFTypeRef p) { CVBufferRelease(p); } CFDictionaryRef CVPixelBufferPoolGetPixelBufferAttributes(CFTypeRef p) { return p ? (CFDictionaryRef)((MXEPixelPool *)p)->_wanted : NULL; } void CVPixelBufferPoolFlush(CFTypeRef p, uint64_t f) { }
const CFStringRef kCVPixelBufferPoolAllocationThresholdKey = CFSTR("BufferPoolAllocationThreshold");
int32_t CVPixelBufferPoolCreatePixelBufferWithAuxAttributes(CFAllocatorRef a, CFTypeRef p, CFDictionaryRef x, CFTypeRef *out) {
  if (!p) return WRONG; MXEPixelPool *q = (MXEPixelPool *)p; id most = [(NSDictionary *)x objectForKey:(id)kCVPixelBufferPoolAllocationThresholdKey]; if (most && q->_out >= (size_t)[most integerValue]) { if (out) *out = NULL; return FULL; }
  id f = [q->_wanted objectForKey:(id)kCVPixelBufferPixelFormatTypeKey]; if ([f isKindOfClass:[NSArray class]]) f = [f firstObject]; return make((size_t)[[q->_wanted objectForKey:(id)kCVPixelBufferWidthKey] integerValue], (size_t)[[q->_wanted objectForKey:(id)kCVPixelBufferHeightKey] integerValue], [f unsignedIntValue], q->_wanted, q, out);
}
int32_t CVPixelBufferPoolCreatePixelBuffer(CFAllocatorRef a, CFTypeRef p, CFTypeRef *out) { return CVPixelBufferPoolCreatePixelBufferWithAuxAttributes(a, p, NULL, out); }
int32_t CVDisplayLinkGetCurrentTime(CFTypeRef l, Stamp *out) { if (!l || !out) return WRONG; if (!L(l)->_running) return STOPPED; const uint64_t now = nanoseconds(); *out = (Stamp){.videoTimeScale = 60000, .videoTime = (int64_t)(now / 1000 * 60000 / 1000000), .hostTime = mach_absolute_time(), .rateScalar = 1, .videoRefreshPeriod = 1000, .flags = 1 | 2 | 8 | 16}; return 0; }
KEY(kCVImageBufferAmbientViewingEnvironmentKey, "AmbientViewingEnvironment") KEY(kCVPixelFormatComponentRange, "ComponentRange")
CFDictionaryRef CVPixelFormatDescriptionCreateWithPixelFormatType(CFAllocatorRef a, uint32_t format) { return NULL; }
