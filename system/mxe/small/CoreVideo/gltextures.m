// Pictures of a film as textures of OpenGL. OpenGL has its own memory here, so
// each picture is copied. The library of OpenGL is found when it is needed.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include "../../foundation/type.h"

enum { WRONG = -6661, NO_FORMAT = -6680, NOT_FOR_GL = -6683 };
enum { RECTANGLE = 0x84F5, RECTANGLE_BINDING = 0x84F6, UNPACK_BUFFER = 0x88EC, UNPACK_BUFFER_BINDING = 0x88EF, ROW_LENGTH = 0x0CF2, SKIP_ROWS, SKIP_PIXELS, ALIGNMENT };
enum { RGBA8 = 0x8058, RGBA16 = 0x805B, RGBA16F = 0x881A, RGBA32F = 0x8814, R8 = 0x8229, RGBA = 0x1908, BGRA = 0x80E1, RED = 0x1903 };
enum { UBYTE = 0x1401, USHORT = 0x1403, HALF = 0x140B, FLOATS = 0x1406, WHOLE = 0x8035, REVERSED = 0x8367 };

extern int CVPixelBufferLockBaseAddress(CFTypeRef b, uint64_t f), CVPixelBufferUnlockBaseAddress(CFTypeRef b, uint64_t f);
extern void *CVPixelBufferGetBaseAddress(CFTypeRef b);
extern size_t CVPixelBufferGetWidth(CFTypeRef b), CVPixelBufferGetHeight(CFTypeRef b), CVPixelBufferGetBytesPerRow(CFTypeRef b);
extern uint32_t CVPixelBufferGetPixelFormatType(CFTypeRef b);

static struct {
  void *(*current)(void);
  int (*enter)(void *);
  void (*make)(int, unsigned *), (*drop)(int, const unsigned *), (*bind)(unsigned, unsigned), (*bind_buffer)(unsigned, unsigned), (*store)(unsigned, int), (*ask)(unsigned, int *);
  void (*fill)(unsigned, int, int, int, int, int, unsigned, unsigned, const void *);
  void *(*keep)(void *);
  void (*release)(void *);
} gl;
static bool found(void) {
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    void *l = dlopen("/System/Library/Frameworks/OpenGL.framework/OpenGL", RTLD_LAZY);
#define FIND(field, name) *(void **)&gl.field = l ? dlsym(l, name) : NULL
    FIND(enter, "CGLSetCurrentContext"); FIND(make, "glGenTextures"); FIND(drop, "glDeleteTextures"); FIND(bind, "glBindTexture");
    FIND(bind_buffer, "glBindBuffer"); FIND(store, "glPixelStorei"); FIND(ask, "glGetIntegerv"); FIND(fill, "glTexImage2D");
    FIND(keep, "CGLRetainContext"); FIND(release, "CGLReleaseContext"); FIND(current, "CGLGetCurrentContext");
  });
  return gl.current && gl.enter && gl.make && gl.drop && gl.bind && gl.bind_buffer && gl.store && gl.ask && gl.fill && gl.keep && gl.release;
}

@interface MXEGLCache : NSObject { @public void *_context; }
@end
@interface MXEGLTexture : NSObject { @public void *_context; unsigned _name; size_t _width, _height; }
@end
CF_TYPE(CVOpenGLTextureCache)
@implementation MXEGLCache
TYPE_ID(CVOpenGLTextureCache)
- (void)dealloc { if (_context) gl.release(_context); [super dealloc]; }
@end
CF_TYPE(CVOpenGLTexture)
@implementation MXEGLTexture
TYPE_ID(CVOpenGLTexture)
- (void)dealloc {
  if (_context) {
    void *before = gl.keep(gl.current());
    if (_name && !gl.enter(_context)) gl.drop(1, &_name);
    gl.enter(before);
    gl.release(before);
    gl.release(_context);
  }
  [super dealloc];
}
@end

int CVOpenGLTextureCacheCreate(CFAllocatorRef a, CFDictionaryRef c, void *context, void *format, CFDictionaryRef t, CFTypeRef *out) {
  if (!out) return WRONG;
  *out = NULL;
  if (!context || !found()) return WRONG;
  MXEGLCache *cache = [[MXEGLCache alloc] init];
  cache->_context = gl.keep(context);
  *out = (CFTypeRef)cache;
  return 0;
}

/// What OpenGL calls a format, and the bytes of its pixel. Zero if it has none.
static int kind(uint32_t f, int *inside, unsigned *order, unsigned *type) {
  switch (f) {
    case 'BGRA': *inside = RGBA8; *order = BGRA; *type = REVERSED; return 4;
    case 32: *inside = RGBA8; *order = BGRA; *type = WHOLE; return 4;
    case 'RGBA': *inside = RGBA8; *order = RGBA; *type = UBYTE; return 4;
    case 'RGhA': *inside = RGBA16F; *order = RGBA; *type = HALF; return 8;
    case 'RGfA': *inside = RGBA32F; *order = RGBA; *type = FLOATS; return 16;
    case 'l64r': *inside = RGBA16; *order = RGBA; *type = USHORT; return 8;
    case 'L008': *inside = R8; *order = RED; *type = UBYTE; return 1;
  }
  return 0;
}

int CVOpenGLTextureCacheCreateTextureFromImage(CFAllocatorRef a, CFTypeRef cache, CFTypeRef image, CFDictionaryRef d, CFTypeRef *out) {
  if (!out) return WRONG;
  *out = NULL;
  if (!cache || !image) return WRONG;
  int inside; unsigned order, type;
  const int bytes = kind(CVPixelBufferGetPixelFormatType(image), &inside, &order, &type);
  const size_t row = CVPixelBufferGetBytesPerRow(image);
  if (!bytes || row % bytes) return NO_FORMAT;
  MXEGLTexture *t = [[MXEGLTexture alloc] init];
  t->_context = gl.keep(((MXEGLCache *)cache)->_context);
  t->_width = CVPixelBufferGetWidth(image);
  t->_height = CVPixelBufferGetHeight(image);
  void *before = gl.keep(gl.current());
  bool good = !gl.enter(t->_context) && !CVPixelBufferLockBaseAddress(image, 1);
  if (good) {
    // The program finds its own settings again.
    static const unsigned names[] = {ROW_LENGTH, SKIP_ROWS, SKIP_PIXELS, ALIGNMENT};
    int old[4], texture = 0, buffer = 0;
    for (int i = 0; i < 4; i++) { gl.ask(names[i], &old[i]); gl.store(names[i], i == 0 ? (int)(row / bytes) : i == 3); }
    gl.ask(RECTANGLE_BINDING, &texture);
    gl.ask(UNPACK_BUFFER_BINDING, &buffer);
    gl.bind_buffer(UNPACK_BUFFER, 0);
    gl.make(1, &t->_name);
    gl.bind(RECTANGLE, t->_name);
    gl.fill(RECTANGLE, 0, inside, (int)t->_width, (int)t->_height, 0, order, type, CVPixelBufferGetBaseAddress(image));
    gl.bind(RECTANGLE, (unsigned)texture);
    gl.bind_buffer(UNPACK_BUFFER, (unsigned)buffer);
    for (int i = 0; i < 4; i++) gl.store(names[i], old[i]);
    CVPixelBufferUnlockBaseAddress(image, 1);
  }
  gl.enter(before);
  gl.release(before);
  if (!good) { [t release]; return NOT_FOR_GL; }
  *out = (CFTypeRef)t;
  return 0;
}

unsigned CVOpenGLTextureGetTarget(CFTypeRef t) { return RECTANGLE; }
unsigned CVOpenGLTextureGetName(CFTypeRef t) { return t ? ((MXEGLTexture *)t)->_name : 0; }
Boolean CVOpenGLTextureIsFlipped(CFTypeRef t) { return true; }
/// The places of a rectangle are pixels.
void CVOpenGLTextureGetCleanTexCoords(CFTypeRef t, float a[2], float b[2], float c[2], float d[2]) {
  const float w = t ? ((MXEGLTexture *)t)->_width : 0, h = t ? ((MXEGLTexture *)t)->_height : 0;
  a[0] = 0; a[1] = h; b[0] = w; b[1] = h; c[0] = w; c[1] = 0; d[0] = 0; d[1] = 0;
}
void CVOpenGLTextureCacheFlush(CFTypeRef cache, uint64_t options) { }
CFTypeRef CVOpenGLTextureCacheRetain(CFTypeRef c) { return c ? CFRetain(c) : NULL; }
void CVOpenGLTextureCacheRelease(CFTypeRef c) { if (c) CFRelease(c); }
CFTypeRef CVOpenGLTextureRetain(CFTypeRef t) { return t ? CFRetain(t) : NULL; }
void CVOpenGLTextureRelease(CFTypeRef t) { if (t) CFRelease(t); }
