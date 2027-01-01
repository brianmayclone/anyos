// A layer that a program fills with Metal. It lends out a few pictures in turn.
// A finished one is copied into memory that the window can show.
#import "layer.h"
#include <IOSurface/IOSurface.h>
#include <math.h>
#include <stdatomic.h>

@interface CATransaction : NSObject
+ (void)begin; + (void)commit; + (void)setDisableActions:(BOOL)y;
@end
typedef struct { NSUInteger x, y, z, width, height, depth; } Region;
@protocol MXETexture
- (id)newTextureWithDescriptor:(id)d; - (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Region)g mipmapLevel:(NSUInteger)l;
@end
@interface MXETextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m; @property NSUInteger usage;
@end
enum { BGRA8 = 80, BGRA8_SRGB = 81, RGB10A2 = 90, BGR10A2 = 94, RGBA16F = 115, USE_READ = 1, USE_WRITE = 2, USE_TARGET = 4, MOST = 3 };

// One picture: what the program draws into and what the window shows.
@interface MXEMetalFrame : NSObject { @public id<MXETexture> texture; IOSurfaceRef shown; size_t width, height; NSUInteger format; BOOL lent; }
@end
@implementation MXEMetalFrame
- (void)dealloc { [(id)texture release]; if (shown) CFRelease(shown); [super dealloc]; }
@end

static uint8_t bits8(float v) { return v > 0 ? v < 1 ? (uint8_t)(v * 255 + .5f) : 255 : 0; }
// A number of half precision between 0 and 1 as 8 bits. Not every processor reads these numbers.
static uint8_t half8(uint16_t h) { int e = h >> 10 & 31; return h & 0x8000 || (e == 31 && h & 1023) ? 0 : bits8(e ? ldexpf((h & 1023) + 1024, e - 25) : ldexpf(h & 1023, -24)); }
static void line(uint8_t *to, const uint8_t *from, size_t n, NSUInteger format) {
  if (format == RGBA16F) { for (size_t i = 0; i < n; i++, from += 8, to += 4) { uint16_t f[4]; memcpy(f, from, 8); to[0] = half8(f[2]); to[1] = half8(f[1]); to[2] = half8(f[0]); to[3] = half8(f[3]); } return; }
  int red = format == RGB10A2 ? 0 : 20, blue = 20 - red; for (size_t i = 0; i < n; i++, to += 4) { uint32_t v; memcpy(&v, from + i * 4, 4); to[0] = (uint8_t)(v >> (blue + 2)); to[1] = (uint8_t)(v >> 12); to[2] = (uint8_t)(v >> (red + 2)); to[3] = (uint8_t)((v >> 30) * 85); }
}
// The only place where a picture goes from the graphics card to the window.
static void hand_over(MXEMetalFrame *f) {
  uint8_t *to = IOSurfaceGetBaseAddress(f->shown); size_t row = IOSurfaceGetBytesPerRow(f->shown); Region all = {0, 0, 0, f->width, f->height, 1}; IOSurfaceLock(f->shown, 0, NULL);
  if (f->format == BGRA8 || f->format == BGRA8_SRGB) [f->texture getBytes:to bytesPerRow:row fromRegion:all mipmapLevel:0];
  else { size_t wide = f->width * (f->format == RGBA16F ? 8 : 4); uint8_t *p = malloc(wide * f->height); if (p) { [f->texture getBytes:p bytesPerRow:wide fromRegion:all mipmapLevel:0]; for (size_t y = 0; y < f->height; y++) line(to + y * row, p + y * wide, f->width, f->format); free(p); } }
  IOSurfaceUnlock(f->shown, 0, NULL);
}

// MXE_METAL=trace measures intervals between layer updates, including
// readback. The compositor may combine updates before monitor scanout.
typedef struct {
  double first, last, reported, longest;
  unsigned long count, slowest;
  BOOL enabled;
} PictureTimes;

static void report(const PictureTimes *t, void *layer) {
  if (t->last <= t->first) return;
  fprintf(stderr, "MXE Metal layer %p: %.2f pictures per second, longest picture %.3f ms at %lu of %lu in %.3f s\n",
          layer, (t->count - 1) / (t->last - t->first), t->longest * 1000, t->slowest, t->count, t->last - t->first);
}

// Called under _turn. Keep the longest interval across reporting periods.
static BOOL measure(PictureTimes *t) {
  double now = CACurrentMediaTime();
  if (!t->count) t->first = t->reported = now;
  ++t->count;
  if (t->count > 1 && now - t->last > t->longest) {
    t->longest = now - t->last;
    t->slowest = t->count;
  }
  t->last = now;
  if (now - t->reported < 1) return NO;
  t->reported = now;
  return YES;
}

@interface CAMetalLayer : CALayer { NSCondition *_turn; NSMutableArray *_frames; MXEMetalFrame *_front; CGSize _size; BOOL _sized; PictureTimes _times; }
@property (retain) id device; @property NSUInteger pixelFormat, maximumDrawableCount; @property BOOL framebufferOnly, presentsWithTransaction, displaySyncEnabled, allowsNextDrawableTimeout, wantsExtendedDynamicRangeContent; @property CGSize drawableSize; @property (nonatomic) CGColorSpaceRef colorspace; @property (copy) NSDictionary *developerHUDProperties; @property (retain) id EDRMetadata;
- (void)_give:(MXEMetalFrame *)f; - (void)_show:(MXEMetalFrame *)f;
@end

@interface MXEDrawable : NSObject { @public CAMetalLayer *_layer; MXEMetalFrame *_frame; NSUInteger _number; NSMutableArray *_told; _Atomic bool _used; double _when; }
@end
@implementation MXEDrawable
- (void)dealloc { if (!_used) [_layer _give:_frame]; [_frame release]; [_layer release]; [_told release]; [super dealloc]; }
- (id)texture { return _frame->texture; } - (id)layer { return _layer; } - (NSUInteger)drawableID { return _number; } - (CFTimeInterval)presentedTime { return _when; }
- (void)addPresentedHandler:(void (^)(id))h { h = [h copy]; @synchronized(self) { if (!_told) _told = [NSMutableArray new]; [_told addObject:h]; } [h release]; }
- (void)present { if (atomic_exchange(&_used, true)) return; [_layer _show:_frame]; _when = CACurrentMediaTime(); NSArray *all; @synchronized(self) { all = [_told autorelease]; _told = nil; } for (void (^h)(id) in all) h(self); }
- (void)presentAtTime:(CFTimeInterval)t { [self present]; } - (void)presentAfterMinimumDuration:(CFTimeInterval)t { [self present]; }
@end

@implementation CAMetalLayer
- (id)init { if ((self = [super init])) { const char *mode = getenv("MXE_METAL"); _times.enabled = mode && !strcmp(mode, "trace"); _turn = [NSCondition new]; _frames = [NSMutableArray new]; _pixelFormat = BGRA8; _maximumDrawableCount = MOST; _framebufferOnly = _displaySyncEnabled = _allowsNextDrawableTimeout = YES; [self setOpaque:YES]; } return self; }
- (void)dealloc { if (_times.last > _times.reported) report(&_times, self); [_device release]; [_frames release]; [_front release]; [_turn release]; [_developerHUDProperties release]; [_EDRMetadata release]; CGColorSpaceRelease(_colorspace); [super dealloc]; }
- (void)setColorspace:(CGColorSpaceRef)s { CGColorSpaceRetain(s); CGColorSpaceRelease(_colorspace); _colorspace = s; } - (id)preferredDevice { return _device; }
- (CGSize)drawableSize { if (_sized) return _size; CGSize s = [self bounds].size; CGFloat k = [self contentsScale]; return CGSizeMake(round(s.width * k), round(s.height * k)); } - (void)setDrawableSize:(CGSize)s { _size = s; _sized = YES; }
- (void)_give:(MXEMetalFrame *)f { [_turn lock]; f->lent = NO; [_turn broadcast]; [_turn unlock]; }
- (void)_show:(MXEMetalFrame *)f {
  hand_over(f); [CATransaction begin]; [CATransaction setDisableActions:YES]; [self setContents:(id)f->shown]; [CATransaction commit];
  [_turn lock]; MXEMetalFrame *before = _front; _front = [f retain]; if (before && before != f) before->lent = NO;
  PictureTimes sample;
  BOOL due = _times.enabled && measure(&_times);
  if (due) sample = _times;
  [_turn broadcast]; [_turn unlock]; [before release];
  if (due) report(&sample, self);
}
- (MXEMetalFrame *)_frameOf:(size_t)w height:(size_t)h {
  Class c = NSClassFromString(@"MTLTextureDescriptor"); MXETextureDescriptor *d = [c texture2DDescriptorWithPixelFormat:_pixelFormat width:w height:h mipmapped:NO]; d.usage = _framebufferOnly ? USE_TARGET : USE_TARGET | USE_READ | USE_WRITE;
  MXEMetalFrame *f = [[MXEMetalFrame new] autorelease]; f->width = w; f->height = h; f->format = _pixelFormat; f->texture = [_device newTextureWithDescriptor:d];
  f->shown = IOSurfaceCreate((CFDictionaryRef)@{(id)kIOSurfaceWidth: @(w), (id)kIOSurfaceHeight: @(h), (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfacePixelFormat: @([self isOpaque] ? (uint32_t)'BGRX' : (uint32_t)'BGRA')}); return f->texture && f->shown ? f : nil;
}
- (id)nextDrawable {
  static _Atomic NSUInteger number; CGSize s = [self drawableSize]; if (!_device || !(s.width >= 1 && s.height >= 1 && s.width <= 16384 && s.height <= 16384)) { if (getenv("MXE_DEBUG")) fprintf(stderr, "MXE: no picture for a Metal layer of %g x %g, device %p\n", s.width, s.height, _device); return nil; } size_t w = (size_t)s.width, h = (size_t)s.height; NSUInteger most = _maximumDrawableCount == 2 ? 2 : MOST;
  NSDate *end = [NSDate dateWithTimeIntervalSinceNow:1]; MXEMetalFrame *free = nil; [_turn lock];
  for (NSUInteger i = [_frames count]; i--;) { MXEMetalFrame *f = [_frames objectAtIndex:i]; if (f->width != w || f->height != h || f->format != _pixelFormat) [_frames removeObjectAtIndex:i]; }
  for (;;) {
    for (MXEMetalFrame *f in _frames) if (!f->lent) { free = f; break; }
    if (!free && [_frames count] < most && (free = [self _frameOf:w height:h])) [_frames addObject:free];
    if (free || [_frames count] < most) break;
    if (_allowsNextDrawableTimeout) { if (![_turn waitUntilDate:end]) break; } else [_turn wait];
  }
  if (free) { free->lent = YES; [free retain]; } [_turn unlock]; if (!free) { if (getenv("MXE_DEBUG")) fprintf(stderr, "MXE: no picture for a Metal layer of %zu x %zu: %lu of %lu lent\n", w, h, (unsigned long)[_frames count], (unsigned long)most); return nil; }
  MXEDrawable *d = [[MXEDrawable new] autorelease]; d->_layer = [self retain]; d->_frame = free; d->_number = ++number; return d;
}
@end
