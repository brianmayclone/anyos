// OpenGL in views. A finished picture goes to the canvas of the view.
#import "view.h"
#include "../opengl/cgl.h"
#include <pthread.h>

@interface NSOpenGLPixelFormat : NSObject <NSCoding> { @public CGLPixelFormatObj _format; } @end
@implementation NSOpenGLPixelFormat
- (id)initWithAttributes:(const uint32_t *)a { if ((self = [super init]) && CGLChoosePixelFormat((const int32_t *)a, &_format, NULL)) { [self release]; return nil; } return self; }
- (id)initWithCGLPixelFormatObj:(CGLPixelFormatObj)f { if (!f) { [self release]; return nil; } if ((self = [super init])) _format = CGLRetainPixelFormat(f); return self; }
- (id)initWithCoder:(NSCoder *)c { static const uint32_t plain[] = {5, 12, 24, 0}; return [self initWithAttributes:plain]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (void)dealloc { CGLReleasePixelFormat(_format); [super dealloc]; } - (CGLPixelFormatObj)CGLPixelFormatObj { return _format; } - (int32_t)numberOfVirtualScreens { return 1; }
- (void)getValues:(int32_t *)v forAttribute:(uint32_t)a forVirtualScreen:(int32_t)s { int32_t x = 0; CGLDescribePixelFormat(_format, s, (int32_t)a, &x); if (v) *v = x; }
@end

@interface NSOpenGLContext : NSObject { @public CGLContextObj _context; NSOpenGLPixelFormat *_format; NSView *_view; } @end
@interface NSOpenGLView : NSView { NSOpenGLContext *_gl; NSOpenGLPixelFormat *_format; BOOL _prepared; } @end

static pthread_mutex_t shown = PTHREAD_MUTEX_INITIALIZER; // a view and its context, which draws on any thread
static void present(void *info, const uint32_t *pixels, int w, int h) {
  pthread_mutex_lock(&shown); NSView *v = ((NSOpenGLContext *)info)->_view; int32_t solid = 1; CGLGetParameter(((NSOpenGLContext *)info)->_context, 236, &solid);
  if (v && v->_canvas && surface_resize(&v->_surface, v->_canvas, w, h)) { uint32_t *to = v->_surface.pixels; size_t n = (size_t)w * (size_t)h; if (solid) for (size_t i = 0; i < n; i++) to[i] = pixels[i] | 0xff000000; else memcpy(to, pixels, n * 4); display_words(MESSAGE_FRAME, v->_canvas, 4, 0, 0, w, h); }
  pthread_mutex_unlock(&shown);
}
@implementation NSOpenGLContext
- (id)initWithFormat:(NSOpenGLPixelFormat *)f shareContext:(NSOpenGLContext *)s { if ((self = [super init])) { if (!f || CGLCreateContext(f->_format, s ? s->_context : NULL, &_context)) { [self release]; return nil; } _format = [f retain]; MXEGLSetOwner(_context, self); } return self; }
- (id)initWithCGLContextObj:(CGLContextObj)c { if (!c) { [self release]; return nil; } if ((self = [super init])) { _context = CGLRetainContext(c); _format = [[NSOpenGLPixelFormat alloc] initWithCGLPixelFormatObj:CGLGetPixelFormat(c)]; if (!MXEGLOwner(c)) MXEGLSetOwner(c, self); } return self; }
- (void)dealloc { if (_context) { [self clearDrawable]; if (MXEGLOwner(_context) == self) { if (CGLGetCurrentContext() == _context) CGLSetCurrentContext(NULL); MXEGLSetOwner(_context, NULL); } CGLReleaseContext(_context); } [_format release]; [super dealloc]; }
- (CGLContextObj)CGLContextObj { return _context; } - (NSOpenGLPixelFormat *)pixelFormat { return _format; } - (NSView *)view { return _view; }
- (void)_fit { NSView *v = _view; if (!v) return; CGFloat k = [v wantsBestResolutionOpenGLSurface] ? display.scale / 100. : 1; NSSize s = v->_frame.size; MXEGLDrawable(_context, MAX(1, (int)ceil(s.width * k)), MAX(1, (int)ceil(s.height * k)), present, self); }
- (void)setView:(NSView *)v { if (v != _view) { pthread_mutex_lock(&shown); NSView *old = _view; _view = v; pthread_mutex_unlock(&shown); if (old && old->_drawable == self) old->_drawable = nil; } if (!v) { [self clearDrawable]; return; } v->_drawable = self; if ([NSThread isMainThread]) [v _needCanvas]; else [v performSelectorOnMainThread:@selector(_needCanvas) withObject:nil waitUntilDone:NO]; [self _fit]; }
- (void)clearDrawable { pthread_mutex_lock(&shown); NSView *v = _view; _view = nil; pthread_mutex_unlock(&shown); if (v && v->_drawable == self) v->_drawable = nil; MXEGLDrawable(_context, 0, 0, NULL, NULL); }
- (void)update { [self _fit]; } - (void)flushBuffer { CGLFlushDrawable(_context); } - (void)makeCurrentContext { CGLSetCurrentContext(_context); }
+ (NSOpenGLContext *)currentContext { return MXEGLOwner(CGLGetCurrentContext()); } + (void)clearCurrentContext { CGLSetCurrentContext(NULL); }
- (void)setValues:(const int32_t *)v forParameter:(int32_t)p { CGLSetParameter(_context, p, v); } - (void)getValues:(int32_t *)v forParameter:(int32_t)p { CGLGetParameter(_context, p, v); }
- (int32_t)currentVirtualScreen { return 0; } - (void)setCurrentVirtualScreen:(int32_t)s { } - (void)setFullScreen { }
@end
@implementation NSOpenGLView
+ (NSOpenGLPixelFormat *)defaultPixelFormat { static const uint32_t plain[] = {5, 12, 24, 0}; return [[[NSOpenGLPixelFormat alloc] initWithAttributes:plain] autorelease]; }
- (id)initWithFrame:(NSRect)r pixelFormat:(NSOpenGLPixelFormat *)f { if ((self = [super initWithFrame:r])) _format = [(f ? f : [[self class] defaultPixelFormat]) retain]; return self; } - (id)initWithFrame:(NSRect)r { return [self initWithFrame:r pixelFormat:nil]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { id f = [c decodeObjectForKey:@"NSPixelFormat"]; _format = [([f isKindOfClass:[NSOpenGLPixelFormat class]] ? f : [[self class] defaultPixelFormat]) retain]; } return self; }
- (void)dealloc { [self clearGLContext]; [_format release]; [super dealloc]; } - (NSOpenGLPixelFormat *)pixelFormat { return _format; } - (void)setPixelFormat:(NSOpenGLPixelFormat *)f { [f retain]; [_format release]; _format = f; }
- (NSOpenGLContext *)openGLContext { if (!_gl && _format) { _gl = [[NSOpenGLContext alloc] initWithFormat:_format shareContext:nil]; _prepared = NO; } return _gl; } - (void)setOpenGLContext:(NSOpenGLContext *)c { if (c == _gl) return; [_gl clearDrawable]; [_gl release]; _gl = [c retain]; _prepared = NO; }
- (void)clearGLContext { [_gl clearDrawable]; [_gl release]; _gl = nil; } - (void)prepareOpenGL { } - (void)reshape { } - (void)update { [_gl update]; } - (BOOL)isOpaque { return YES; }
- (void)_ready { NSOpenGLContext *c = [self openGLContext]; if (!c || !_window) return; if ([c view] != self) [c setView:self]; [c makeCurrentContext]; if (!_prepared) { _prepared = YES; [self prepareOpenGL]; [self reshape]; } }
- (void)lockFocus { [super lockFocus]; [self _ready]; } - (void)_realize { [super _realize]; if (_number && _window) { [self _needCanvas]; [self setNeedsDisplay:YES]; } }
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; if (!_prepared) return; [_gl update]; [_gl makeCurrentContext]; [self reshape]; [self setNeedsDisplay:YES]; }
@end
// A program that draws with OpenGL does so in drawRect:, but not into the memory of the view.
@implementation NSView (OpenGL)
- (void)_drawGL { if ([self isKindOfClass:[NSOpenGLView class]]) [(NSOpenGLView *)self _ready]; if ([self _draws]) @autoreleasepool { draw_view(self, _bounds); } }
@end
