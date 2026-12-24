// A layer that a program fills with OpenGL. Each finished picture becomes its contents.
#import "layer.h"
#include "../opengl/cgl.h"
#include <mach/mach_time.h>
typedef struct { uint32_t version; int32_t videoTimeScale; int64_t videoTime; uint64_t hostTime; double rateScalar; int64_t videoRefreshPeriod; int16_t smpte[12]; uint64_t flags, reserved; } Stamp; // CVTimeStamp
@interface CAOpenGLLayer : CALayer { CGLContextObj _context; CGLPixelFormatObj _format; BOOL _follows; NSTimer *_beat; CGColorSpaceRef _space; @public CGImageRef _shown; }
- (BOOL)canDrawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s; - (void)drawInCGLContext:(CGLContextObj)c pixelFormat:(CGLPixelFormatObj)f forLayerTime:(CFTimeInterval)t displayTime:(const Stamp *)s;
- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)m; - (void)releaseCGLPixelFormat:(CGLPixelFormatObj)f; - (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)f; - (void)releaseCGLContext:(CGLContextObj)c;
@end
extern void glViewport(int x, int y, int w, int h);
extern int CGLLockContext(CGLContextObj c), CGLUnlockContext(CGLContextObj c);
extern CGImageRef _MXEImageOfPixels(const uint32_t *p, size_t w, size_t h, bool solid);
extern bool _MXEImageShows(CGImageRef i, const uint32_t *p, size_t w, size_t h, bool solid);
// Programs draw at each beat of the display, a film with 30 frames each one twice.
static void present(void *info, const uint32_t *pixels, int w, int h) {
  CAOpenGLLayer *l = info; if (l->_shown && [l _holds:(id)l->_shown] && _MXEImageShows(l->_shown, pixels, (size_t)w, (size_t)h, [l isOpaque])) return; CGImageRef i = _MXEImageOfPixels(pixels, (size_t)w, (size_t)h, [l isOpaque]); [l setContents:(id)i]; l->_shown = i; CGImageRelease(i);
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

// Draws layers into a texture. Nothing here can, so programs get none.
@interface CARenderer : NSObject
@end
@implementation CARenderer
+ (id)rendererWithCGLContext:(void *)c options:(NSDictionary *)o { return nil; }
+ (id)rendererWithMTLTexture:(id)t options:(NSDictionary *)o { return nil; }
@end
