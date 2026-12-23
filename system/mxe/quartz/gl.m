// A layer that a program fills with OpenGL. Each finished picture becomes its contents.
#import "layer.h"
#include "../opengl/cgl.h"
#include <mach/mach_time.h>
typedef struct { uint32_t version; int32_t videoTimeScale; int64_t videoTime; uint64_t hostTime; double rateScalar; int64_t videoRefreshPeriod; int16_t smpte[12]; uint64_t flags, reserved; } Stamp; // CVTimeStamp
@interface CAOpenGLLayer : CALayer { CGLContextObj _context; CGLPixelFormatObj _format; BOOL _follows; NSTimer *_beat; CGColorSpaceRef _space; }
- (BOOL)canDrawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s; - (void)drawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s;
- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)m; - (void)releaseCGLPixelFormat:(CGLPixelFormatObj)f; - (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)f; - (void)releaseCGLContext:(CGLContextObj)c;
@end
extern void glViewport(int x, int y, int w, int h);
extern int CGLLockContext(CGLContextObj c), CGLUnlockContext(CGLContextObj c);
static void given(void *info, const void *p, size_t n) { free((void *)p); }
static void present(void *info, const uint32_t *pixels, int w, int h) {
  CAOpenGLLayer *l = info; size_t n = (size_t)w * (size_t)h; uint32_t *copy = malloc(n * 4); if (!copy) return; BOOL solid = [l isOpaque]; if (solid) for (size_t i = 0; i < n; i++) copy[i] = pixels[i] | 0xff000000; else memcpy(copy, pixels, n * 4);
  CGColorSpaceRef s = CGColorSpaceCreateDeviceRGB(); CGDataProviderRef d = CGDataProviderCreateWithData(NULL, copy, n * 4, given); CGImageRef i = CGImageCreate((size_t)w, (size_t)h, 8, 32, (size_t)w * 4, s, (solid ? kCGImageAlphaNoneSkipFirst : kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little, d, NULL, false, kCGRenderingIntentDefault); CGDataProviderRelease(d); CGColorSpaceRelease(s);
  [l setContents:(id)i]; CGImageRelease(i);
}
@implementation CAOpenGLLayer
- (void)dealloc { [_beat invalidate]; if (_context) { MXEGLDrawable(_context, 0, 0, NULL, NULL); [self releaseCGLContext:_context]; } if (_format) [self releaseCGLPixelFormat:_format]; CGColorSpaceRelease(_space); [super dealloc]; }
- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)m { static const int32_t plain[] = {8, 24, 11, 8, 12, 24, 73, 0}; CGLPixelFormatObj f = NULL; int32_t n; CGLChoosePixelFormat(plain, &f, &n); return f; } - (void)releaseCGLPixelFormat:(CGLPixelFormatObj)f { CGLReleasePixelFormat(f); }
- (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)f { CGLContextObj c = NULL; CGLCreateContext(f, NULL, &c); return c; } - (void)releaseCGLContext:(CGLContextObj)c { CGLReleaseContext(c); }
- (BOOL)canDrawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s { return YES; } - (void)drawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s { }
- (void)display {
  [self _displayed]; CGFloat k = [self contentsScale]; CGSize s = [self bounds].size; int w = (int)ceil(fmin(16384, s.width * k)), h = (int)ceil(fmin(16384, s.height * k)); if (w < 1 || h < 1) return;
  if (!_format) _format = [self copyCGLPixelFormatForDisplayMask:1]; if (!_format) return; if (!_context) _context = [self copyCGLContextForPixelFormat:_format]; if (!_context) return;
  uint64_t now = mach_absolute_time(); mach_timebase_info_data_t b; mach_timebase_info(&b); double seconds = (double)now * b.numer / b.denom / 1e9; Stamp at = {0}; at.videoTimeScale = 60000; at.videoTime = (int64_t)(seconds * 60000); at.hostTime = now; at.rateScalar = 1; at.videoRefreshPeriod = 1000; at.flags = 7;
  if (![self canDrawInCGLContext:_context pixelFormat:_format forLayerTime:seconds displayTime:&at]) return;
  // The program may load pictures into the context from another thread. The lock keeps it out.
  CGLLockContext(_context); CGLContextObj before = CGLRetainContext(CGLGetCurrentContext()); MXEGLDrawable(_context, w, h, present, self); CGLSetCurrentContext(_context); glViewport(0, 0, w, h); [self drawInCGLContext:_context pixelFormat:_format forLayerTime:seconds displayTime:&at]; CGLFlushDrawable(_context); CGLSetCurrentContext(before); if (before) CGLReleaseContext(before); CGLUnlockContext(_context);
}
// An asynchronous layer asks the program at each beat of the display.
- (void)_beat:(NSTimer *)t { if (![self isHidden]) [self display]; }
- (BOOL)isAsynchronous { return _follows; } - (void)setAsynchronous:(BOOL)y { if (y == _follows) return; _follows = y; [_beat invalidate]; _beat = nil; if (y) { __block CAOpenGLLayer *me = self; _beat = [NSTimer timerWithTimeInterval:1 / 60. repeats:YES block:^(NSTimer *t) { [me _beat:t]; }]; [[NSRunLoop mainRunLoop] addTimer:_beat forMode:NSRunLoopCommonModes]; } }
- (CGColorSpaceRef)colorspace { return _space; } - (void)setColorspace:(CGColorSpaceRef)s { CGColorSpaceRetain(s); CGColorSpaceRelease(_space); _space = s; } - (BOOL)wantsExtendedDynamicRangeContent { return NO; } - (void)setWantsExtendedDynamicRangeContent:(BOOL)y { }
@end
