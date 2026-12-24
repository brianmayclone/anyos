// OpenGL.framework: contexts and pixel formats. The functions of OpenGL itself
// are found in the host, except for those at the end.
#include "cgl.h"
#include <dlfcn.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

// Of the host. A context without OpenGL in the host is NULL.
extern void *_mxe_gl_create(int core, void *share);
extern void _mxe_gl_destroy(void *context);
extern int _mxe_gl_current(void *context, uint32_t *pixels, int width, int height);
extern uint64_t _mxe_gl_many(const char *name, const uint64_t *values);
extern void glFinish(void);
extern void glGetIntegerv(unsigned, int *);
extern void glPixelStorei(unsigned, int);
extern void glTexImage2D(unsigned, int, int, int, int, int, unsigned, unsigned, const void *);
extern void glFlush(void);
extern void glViewport(int, int, int, int);
extern void glScissor(int, int, int, int);

enum { BadAttribute = 10000, BadProperty, BadPixelFormat, BadRendererInfo, BadContext, BadDrawable, BadDisplay, BadState, BadValue, BadMatch, BadEnumeration };
enum { AuxBuffers = 7, ColorSize = 8, AlphaSize = 11, DepthSize = 12, StencilSize = 13, AccumSize = 14, SampleBuffers = 55, Samples = 56, RendererID = 70, ScreenMask = 84, Profile = 99, VirtualScreens = 128, Attributes = 129 };
enum { RENDERER = 0x00020400 }; // the software renderer of macOS

struct _CGLPixelFormatObject { _Atomic int references; int32_t value[Attributes]; };
struct _CGLContextObject {
  _Atomic int references; void *mesa; CGLPixelFormatObj format; CGLContextObj share; pthread_mutex_t lock, state; void *owner;
  uint32_t *pixels; int width, height; // what is drawn into
  int wanted_width, wanted_height; bool changed, fitted; void (*present)(void *, const uint32_t *, int, int); void *info;
  int32_t interval, opacity, order, backing[2]; uint64_t client;
};
static pthread_key_t current; static pthread_once_t once = PTHREAD_ONCE_INIT;
static void start(void) { pthread_key_create(&current, (void (*)(void *))CGLReleaseContext); }

static bool takes_value(int a) { return a == AuxBuffers || a == ColorSize || (a >= AlphaSize && a <= AccumSize) || a == SampleBuffers || a == Samples || a == RendererID || a == ScreenMask || a == Profile || a == VirtualScreens; }
CGLError CGLChoosePixelFormat(const int32_t *a, CGLPixelFormatObj *out, int32_t *screens) {
  if (!out) return BadValue; *out = NULL; if (screens) *screens = 0; CGLPixelFormatObj p = calloc(1, sizeof *p); if (!p) return BadAttribute; p->references = 1;
  int32_t *v = p->value; v[Profile] = 0x1000;
  for (; a && *a; a++) { int k = *a; if (k < 0 || k >= Attributes) { free(p); return BadAttribute; } if (takes_value(k)) v[k] = *++a; else v[k] = 1; }
  if (v[Profile] != 0x1000 && v[Profile] != 0x3200 && v[Profile] != 0x4100) { free(p); return BadAttribute; }
  // All that exists. Several samples for each pixel are left out, which is allowed.
  v[ColorSize] = 32; v[AlphaSize] = 8; v[DepthSize] = 24; v[StencilSize] = 8; v[SampleBuffers] = v[Samples] = 0; v[RendererID] = RENDERER; v[ScreenMask] = 1; v[VirtualScreens] = 1; v[73] = 1; v[5] = 1;
  *out = p; if (screens) *screens = 1; return 0;
}
CGLError CGLDescribePixelFormat(CGLPixelFormatObj p, int32_t s, int32_t a, int32_t *out) { if (!p) return BadPixelFormat; if (!out || a < 0 || a >= Attributes) return BadAttribute; *out = p->value[a]; return 0; }
CGLPixelFormatObj CGLRetainPixelFormat(CGLPixelFormatObj p) { if (p) p->references++; return p; }
void CGLReleasePixelFormat(CGLPixelFormatObj p) { if (p && --p->references == 0) free(p); }
CGLError CGLDestroyPixelFormat(CGLPixelFormatObj p) { if (!p) return BadPixelFormat; CGLReleasePixelFormat(p); return 0; }
uint32_t CGLGetPixelFormatRetainCount(CGLPixelFormatObj p) { return p ? (uint32_t)p->references : 0; }

CGLError CGLCreateContext(CGLPixelFormatObj p, CGLContextObj share, CGLContextObj *out) {
  if (!out) return BadValue; *out = NULL; if (!p) return BadPixelFormat; pthread_once(&once, start); CGLContextObj c = calloc(1, sizeof *c); if (!c) return BadContext;
  // Core contexts need a version, the old ones know everything up to it as well.
  c->mesa = _mxe_gl_create(p->value[Profile] != 0x1000, share ? share->mesa : NULL); if (!c->mesa) { free(c); return BadPixelFormat; }
  c->references = 1; c->format = CGLRetainPixelFormat(p); c->share = CGLRetainContext(share); c->opacity = c->order = 1; pthread_mutexattr_t a; pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, PTHREAD_MUTEX_RECURSIVE); pthread_mutex_init(&c->lock, &a); pthread_mutex_init(&c->state, &a); pthread_mutexattr_destroy(&a);
  c->wanted_width = c->wanted_height = 16; c->changed = true; *out = c; return 0;
}
CGLContextObj CGLRetainContext(CGLContextObj c) { if (c) c->references++; return c; }
void CGLReleaseContext(CGLContextObj c) { if (!c || --c->references) return; _mxe_gl_destroy(c->mesa); free(c->pixels); CGLReleaseContext(c->share); CGLReleasePixelFormat(c->format); pthread_mutex_destroy(&c->lock); pthread_mutex_destroy(&c->state); free(c); }
CGLError CGLDestroyContext(CGLContextObj c) { if (!c) return BadContext; if (CGLGetCurrentContext() == c) CGLSetCurrentContext(NULL); CGLReleaseContext(c); return 0; }
uint32_t CGLGetContextRetainCount(CGLContextObj c) { return c ? (uint32_t)c->references : 0; }
CGLPixelFormatObj CGLGetPixelFormat(CGLContextObj c) { return c ? c->format : NULL; }
void *CGLGetShareGroup(CGLContextObj c) { while (c && c->share) c = c->share; return c; }

// The memory changes only on the thread that draws into it.
static bool settle(CGLContextObj c, bool always) {
  pthread_mutex_lock(&c->state); int w = c->wanted_width, h = c->wanted_height; bool changed = c->changed && (w != c->width || h != c->height); c->changed = false; pthread_mutex_unlock(&c->state);
  uint32_t *old = NULL; if (changed) { uint32_t *p = calloc((size_t)w * (size_t)h, 4); if (p) { old = c->pixels; c->pixels = p; c->width = w; c->height = h; } else changed = false; }
  bool good = !(changed || always) || _mxe_gl_current(c->mesa, c->pixels, c->width, c->height); free(old);
  // As with the first drawable of a context on macOS.
  if (good && changed && !c->fitted && c->present) { c->fitted = true; glViewport(0, 0, w, h); glScissor(0, 0, w, h); } return good;
}
CGLContextObj CGLGetCurrentContext(void) { pthread_once(&once, start); return pthread_getspecific(current); }
CGLError CGLSetCurrentContext(CGLContextObj c) {
  CGLContextObj old = CGLGetCurrentContext(); if (old == c) return c && !settle(c, false) ? BadContext : 0; if (old) glFlush(); if (c) { if (!settle(c, true)) return BadContext; } else _mxe_gl_current(NULL, NULL, 0, 0);
  pthread_setspecific(current, CGLRetainContext(c)); CGLReleaseContext(old); return 0;
}
CGLError CGLFlushDrawable(CGLContextObj c) {
  if (!c) return BadContext; CGLContextObj old = CGLRetainContext(CGLGetCurrentContext()); if (old != c && CGLSetCurrentContext(c)) { CGLReleaseContext(old); return BadContext; }
  glFinish(); pthread_mutex_lock(&c->state); if (c->present) c->present(c->info, c->pixels, c->width, c->height); pthread_mutex_unlock(&c->state); settle(c, false); if (old != c) CGLSetCurrentContext(old); CGLReleaseContext(old); return 0;
}
void MXEGLDrawable(CGLContextObj c, int w, int h, void (*present)(void *, const uint32_t *, int, int), void *info) {
  pthread_mutex_lock(&c->state); c->present = w > 0 && h > 0 ? present : NULL; c->info = info; if (c->present) { c->wanted_width = w > 8192 ? 8192 : w; c->wanted_height = h > 8192 ? 8192 : h; c->changed = true; } pthread_mutex_unlock(&c->state); if (CGLGetCurrentContext() == c) settle(c, false);
}
void *MXEGLOwner(CGLContextObj c) { return c ? c->owner : NULL; }
void MXEGLSetOwner(CGLContextObj c, void *o) { c->owner = o; }
CGLError CGLClearDrawable(CGLContextObj c) { if (!c) return BadContext; MXEGLDrawable(c, 0, 0, NULL, NULL); return 0; }
CGLError CGLUpdateContext(CGLContextObj c) { return c ? 0 : BadContext; }
CGLError CGLLockContext(CGLContextObj c) { if (!c) return BadContext; pthread_mutex_lock(&c->lock); return 0; }
CGLError CGLUnlockContext(CGLContextObj c) { if (!c) return BadContext; pthread_mutex_unlock(&c->lock); return 0; }
CGLError CGLCopyContext(CGLContextObj a, CGLContextObj b, uint32_t m) { return BadMatch; }

CGLError CGLSetParameter(CGLContextObj c, int32_t k, const int32_t *v) {
  if (!c) return BadContext; if (!v) return BadValue; switch (k) { case 222: c->interval = *v; break; case 226: memcpy(&c->client, v, 8); break; case 235: c->order = *v; break; case 236: c->opacity = *v; break; case 304: memcpy(c->backing, v, 8); break; case 305: case 306: case 307: case 308: case 315: break; default: return BadEnumeration; } return 0;
}
CGLError CGLGetParameter(CGLContextObj c, int32_t k, int32_t *v) {
  if (!c) return BadContext; if (!v) return BadValue; switch (k) { case 222: *v = c->interval; break; case 226: memcpy(v, &c->client, 8); break; case 235: *v = c->order; break; case 236: *v = c->opacity; break; case 304: memcpy(v, c->backing, 8); break; case 309: *v = RENDERER; break; case 310: case 311: *v = 0; break; case 314: *v = c->present != NULL; break; case 305: case 306: case 307: case 308: case 315: *v = 0; break; default: return BadEnumeration; } return 0;
}
CGLError CGLEnable(CGLContextObj c, int32_t k) { return c ? 0 : BadContext; } CGLError CGLDisable(CGLContextObj c, int32_t k) { return c ? 0 : BadContext; } CGLError CGLIsEnabled(CGLContextObj c, int32_t k, int32_t *v) { if (!c) return BadContext; if (v) *v = 0; return 0; }
CGLError CGLSetVirtualScreen(CGLContextObj c, int32_t s) { return !c ? BadContext : s ? BadValue : 0; } CGLError CGLGetVirtualScreen(CGLContextObj c, int32_t *s) { if (!c) return BadContext; if (s) *s = 0; return 0; }
CGLError CGLSetGlobalOption(int32_t k, const int32_t *v) { return 0; } CGLError CGLGetGlobalOption(int32_t k, int32_t *v) { if (v) *v = 0; return 0; } CGLError CGLSetOption(int32_t k, int32_t v) { return 0; } CGLError CGLGetOption(int32_t k, int32_t *v) { return CGLGetGlobalOption(k, v); }
void CGLGetVersion(int32_t *a, int32_t *b) { if (a) *a = 1; if (b) *b = 3; }
const char *CGLErrorString(CGLError e) {
  static const char *const text[] = {"invalid pixel format attribute", "invalid renderer property", "invalid pixel format", "invalid renderer info", "invalid context", "invalid drawable", "invalid display", "invalid context state", "invalid numerical value", "invalid share context", "invalid enumerant"}; return !e ? "no error" : e >= BadAttribute && e <= BadEnumeration ? text[e - BadAttribute] : "invalid error";
}
// One renderer.
CGLError CGLQueryRendererInfo(uint32_t mask, void **out, int32_t *count) { static int one; if (!out) return BadValue; *out = &one; if (count) *count = 1; return 0; }
CGLError CGLDestroyRendererInfo(void *r) { return 0; }
CGLError CGLDescribeRenderer(void *r, int32_t i, int32_t k, int32_t *v) {
  if (!r) return BadRendererInfo; if (!v || i) return BadValue; switch (k) { case 70: *v = RENDERER; break; case 73: *v = 1; break; case 84: *v = 1; break; case 103: *v = 0x4000 | 0x8000; break; case 104: *v = 0x1000 | 0x800; break; case 106: *v = 0x1000; break; case 120: *v = 1 << 30; break; case 121: *v = 1 << 30; break; case 122: case 131: *v = 1 << 10; break; case 132: *v = 1 << 10; break; case 133: *v = 4; break; default: *v = 0; } return 0;
}

// ---- Functions with more than eight integers. ARM64 code of Apple packs the
// ones that do not fit into registers, so their number of bytes has to be known.
#define V(x) (uint64_t)(x)
#define MANY(name, ...) uint64_t v[16] = {__VA_ARGS__}; _mxe_gl_many(name, v)
typedef uint32_t E; typedef int32_t I; typedef const void *P;
#define BLIT(n) void n(I a, I b, I c, I d, I e, I f, I g, I h, E m, E l) { MANY("glBlitFramebuffer", V(a), V(b), V(c), V(d), V(e), V(f), V(g), V(h), V(m), V(l)); }
BLIT(glBlitFramebuffer) BLIT(glBlitFramebufferEXT)
void glBlitNamedFramebuffer(E r, E w, I a, I b, I c, I d, I e, I f, I g, I h, E m, E l) { MANY("glBlitNamedFramebuffer", V(r), V(w), V(a), V(b), V(c), V(d), V(e), V(f), V(g), V(h), V(m), V(l)); }
#define SUB3(n) void n(E t, I l, I x, I y, I z, I w, I h, I d, E f, E k, P p) { MANY(#n, V(t), V(l), V(x), V(y), V(z), V(w), V(h), V(d), V(f), V(k), V(p)); }
SUB3(glTexSubImage3D) SUB3(glCompressedTexSubImage3D) SUB3(glTextureSubImage3D) SUB3(glCompressedTextureSubImage3D) SUB3(glClearTexSubImage)
void glCopyImageSubData(E a, E b, I c, I d, I e, I f, E g, E h, I i, I j, I k, I l, I m, I n, I o) { MANY("glCopyImageSubData", V(a), V(b), V(c), V(d), V(e), V(f), V(g), V(h), V(i), V(j), V(k), V(l), V(m), V(n), V(o)); }
void glGetTextureSubImage(E t, I l, I x, I y, I z, I w, I h, I d, E f, E k, I n, void *p) { MANY("glGetTextureSubImage", V(t), V(l), V(x), V(y), V(z), V(w), V(h), V(d), V(f), V(k), V(n), V(p)); }
// The host cannot call into translated code, and hints about memory mean nothing here.
void glDebugMessageCallback(void *f, P info) { } void glDebugMessageCallbackARB(void *f, P info) { } void glTextureRangeAPPLE(E t, I n, P p) { }

// The picture of a surface as a texture: a copy as it is now.
CGLError CGLTexImageIOSurface2D(CGLContextObj c, unsigned target, unsigned inside, int32_t w, int32_t h, unsigned format, unsigned type, const void *surface, unsigned plane) {
  // IOSurface is above this library.
  void *(*base)(const void *, size_t) = dlsym(RTLD_DEFAULT, "IOSurfaceGetBaseAddressOfPlane");
  size_t (*row)(const void *, size_t) = dlsym(RTLD_DEFAULT, "IOSurfaceGetBytesPerRowOfPlane");
  size_t (*element)(const void *, size_t) = dlsym(RTLD_DEFAULT, "IOSurfaceGetBytesPerElementOfPlane");
  enum { BadValue = 10008, UNPACK_ROW_LENGTH = 0x0CF2 };
  if (!c || c != CGLGetCurrentContext()) return BadContext;
  void *pixels = surface && base ? base(surface, plane) : NULL;
  if (!pixels || !row || !element || !element(surface, plane)) return BadValue;
  int old = 0;
  glGetIntegerv(UNPACK_ROW_LENGTH, &old);
  glPixelStorei(UNPACK_ROW_LENGTH, (int)(row(surface, plane) / element(surface, plane)));
  glTexImage2D(target, 0, (int)inside, w, h, 0, format, type, pixels);
  glPixelStorei(UNPACK_ROW_LENGTH, old);
  return 0;
}
