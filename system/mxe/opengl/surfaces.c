// Textures that share their picture with an IOSurface. OpenGL has its own
// memory here, so the picture is copied: to the texture when the program binds
// it to the surface, and back when the program has drawn and flushes.
#include "surfaces.h"
#include <dlfcn.h>
#include <pthread.h>
#include <stdlib.h>

typedef unsigned Enum;
extern void glBindTexture(Enum, unsigned), glPixelStorei(Enum, int), glBindBuffer(Enum, unsigned);
extern void glGetIntegerv(Enum, int *), glGenFramebuffers(int, unsigned *);
extern void glFramebufferTexture2D(Enum, Enum, Enum, unsigned, int);
extern void glGetFramebufferAttachmentParameteriv(Enum, Enum, Enum, int *);
extern void glReadPixels(int, int, int, int, Enum, Enum, void *);
extern void glTexImage2D(Enum, int, int, int, int, int, Enum, Enum, const void *);
extern Enum glCheckFramebufferStatus(Enum);
extern void *CGLGetShareGroup(CGLContextObj);
enum {
  TEXTURE_2D = 0x0DE1, TEXTURE_RECTANGLE = 0x84F5, TEXTURE_BINDING_2D = 0x8069, TEXTURE_BINDING_RECTANGLE = 0x84F6,
  FRAMEBUFFER = 0x8D40, READ_FRAMEBUFFER = 0x8CA8, DRAW_FRAMEBUFFER = 0x8CA9, DRAW_BINDING = 0x8CA6, READ_BINDING = 0x8CAA,
  COLOR0 = 0x8CE0, OBJECT_TYPE = 0x8CD0, OBJECT_NAME = 0x8CD1, TEXTURE = 0x1702, COMPLETE = 0x8CD5,
  PIXEL_PACK = 0x88EB, PIXEL_PACK_BINDING = 0x88ED, PIXEL_UNPACK = 0x88EC, PIXEL_UNPACK_BINDING = 0x88EF,
  UNPACK_ROW_LENGTH = 0x0CF2, UNPACK_SKIP_ROWS, UNPACK_SKIP_PIXELS, UNPACK_ALIGNMENT,
  PACK_ROW_LENGTH = 0x0D02, PACK_SKIP_ROWS, PACK_SKIP_PIXELS, PACK_ALIGNMENT,
};

typedef struct Link {
  struct Link *next;
  void *group, *surface; // contexts that share their textures; kept
  unsigned texture, target, format, type, plane;
  int width, height;
  bool drawn;
} Link;
static Link *links;
static _Atomic int count; // most programs have none, and pay nothing
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

// IOSurface and CoreFoundation are above this library.
static struct {
  void *(*base)(void *, size_t);
  size_t (*row)(void *, size_t), (*element)(void *, size_t);
  int (*lock)(void *, uint32_t, uint32_t *), (*unlock)(void *, uint32_t, uint32_t *);
  void *(*keep)(void *);
  void (*drop)(void *);
} surfaces;
static void find(void) {
#define FIND(field, name) *(void **)&surfaces.field = dlsym(RTLD_DEFAULT, name)
  FIND(base, "IOSurfaceGetBaseAddressOfPlane");
  FIND(row, "IOSurfaceGetBytesPerRowOfPlane");
  FIND(element, "IOSurfaceGetBytesPerElementOfPlane");
  FIND(lock, "IOSurfaceLock");
  FIND(unlock, "IOSurfaceUnlock");
  FIND(keep, "CFRetain");
  FIND(drop, "CFRelease");
}
static pthread_once_t once = PTHREAD_ONCE_INIT;

static int number(Enum what) {
  int v = 0;
  glGetIntegerv(what, &v);
  return v;
}
static void host(const char *name, uint64_t a, uint64_t b) {
  uint64_t v[16] = {a, b};
  _mxe_gl_many(name, v);
}

// The way pixels lie in memory, set for a surface and put back afterwards.
typedef struct { int value[4], buffer; Enum first, target; } Store;
static Store store(bool pack, size_t row) {
  Store s = {.first = pack ? PACK_ROW_LENGTH : UNPACK_ROW_LENGTH, .target = pack ? PIXEL_PACK : PIXEL_UNPACK};
  for (int i = 0; i < 4; i++) {
    s.value[i] = number(s.first + (Enum)i);
    glPixelStorei(s.first + (Enum)i, i == 0 ? (int)row : i == 3 ? 1 : 0);
  }
  if ((s.buffer = number(pack ? PIXEL_PACK_BINDING : PIXEL_UNPACK_BINDING))) glBindBuffer(s.target, 0);
  return s;
}
static void restore(Store s) {
  for (int i = 0; i < 4; i++) glPixelStorei(s.first + (Enum)i, s.value[i]);
  if (s.buffer) glBindBuffer(s.target, (unsigned)s.buffer);
}

static void forget(void *group, unsigned texture) {
  for (Link **p = &links; *p; p = &(*p)->next) {
    Link *l = *p;
    if (l->group != group || l->texture != texture) continue;
    *p = l->next;
    count--;
    surfaces.drop(l->surface);
    free(l);
    return;
  }
}

// Notes that the current framebuffer draws into a surface.
static void note(void *group) {
  int kind = 0, name = 0;
  if (!number(DRAW_BINDING)) return;
  glGetFramebufferAttachmentParameteriv(DRAW_FRAMEBUFFER, COLOR0, OBJECT_TYPE, &kind);
  if (kind != TEXTURE) return;
  glGetFramebufferAttachmentParameteriv(DRAW_FRAMEBUFFER, COLOR0, OBJECT_NAME, &name);
  for (Link *l = links; l; l = l->next)
    if (l->group == group && l->texture == (unsigned)name) l->drawn = true;
}

static void copy_back(Link *l) {
  glFramebufferTexture2D(READ_FRAMEBUFFER, COLOR0, l->target, l->texture, 0);
  if (glCheckFramebufferStatus(READ_FRAMEBUFFER) != COMPLETE) return;
  surfaces.lock(l->surface, 0, NULL);
  Store s = store(true, surfaces.row(l->surface, l->plane) / surfaces.element(l->surface, l->plane));
  glReadPixels(0, 0, l->width, l->height, l->format, l->type, surfaces.base(l->surface, l->plane));
  restore(s);
  surfaces.unlock(l->surface, 0, NULL);
}

void MXEGLSurfaces(void) {
  CGLContextObj c = count ? CGLGetCurrentContext() : NULL;
  if (!c) return;
  void *group = CGLGetShareGroup(c);
  pthread_mutex_lock(&lock);
  note(group);
  unsigned frame = 0;
  int before = 0;
  for (Link *l = links; l; l = l->next) {
    if (l->group != group || !l->drawn) continue;
    if (!frame) {
      before = number(READ_BINDING);
      glGenFramebuffers(1, &frame);
      host("glBindFramebuffer", READ_FRAMEBUFFER, frame);
    }
    copy_back(l);
    l->drawn = false;
  }
  if (frame) {
    host("glBindFramebuffer", READ_FRAMEBUFFER, (uint64_t)before);
    host("glDeleteFramebuffers", 1, (uint64_t)&frame);
  }
  pthread_mutex_unlock(&lock);
}

void MXEGLForgetGroup(void *group) {
  if (!count) return;
  pthread_mutex_lock(&lock);
  for (Link *l = links, *next; l; l = next) {
    next = l->next;
    if (l->group == group) forget(group, l->texture);
  }
  pthread_mutex_unlock(&lock);
}

static void leave_frame(void) {
  CGLContextObj c = count ? CGLGetCurrentContext() : NULL;
  if (!c) return;
  pthread_mutex_lock(&lock);
  note(CGLGetShareGroup(c));
  pthread_mutex_unlock(&lock);
}

CGLError CGLTexImageIOSurface2D(CGLContextObj c, unsigned target, unsigned inside, int32_t w, int32_t h, unsigned format, unsigned type, void *surface, unsigned plane) {
  enum { BadContext = 10004, BadValue = 10008 };
  if (!c || c != CGLGetCurrentContext()) return BadContext;
  pthread_once(&once, find);
  void *pixels = surface && surfaces.base ? surfaces.base(surface, plane) : NULL;
  if (!pixels || !surfaces.element(surface, plane)) return BadValue;
  Store s = store(false, surfaces.row(surface, plane) / surfaces.element(surface, plane));
  glTexImage2D(target, 0, (int)inside, w, h, 0, format, type, pixels);
  restore(s);
  if (target != TEXTURE_2D && target != TEXTURE_RECTANGLE) return 0;
  Link *l = malloc(sizeof *l);
  if (!l) return 0;
  *l = (Link){.group = CGLGetShareGroup(c), .surface = surfaces.keep(surface), .target = target, .format = format, .type = type,
      .texture = (unsigned)number(target == TEXTURE_2D ? TEXTURE_BINDING_2D : TEXTURE_BINDING_RECTANGLE), .plane = plane, .width = w, .height = h};
  pthread_mutex_lock(&lock);
  forget(l->group, l->texture);
  l->next = links;
  links = l;
  count++;
  pthread_mutex_unlock(&lock);
  return 0;
}

// ---- Functions of OpenGL that end the drawing into a surface
#define BIND(name) void name(Enum target, unsigned frame) { if (target != READ_FRAMEBUFFER) leave_frame(); host("glBindFramebuffer", target, frame); }
BIND(glBindFramebuffer) BIND(glBindFramebufferEXT)
#define DELETE(name) void name(int n, const unsigned *frames) { leave_frame(); host("glDeleteFramebuffers", (uint64_t)n, (uint64_t)frames); }
DELETE(glDeleteFramebuffers) DELETE(glDeleteFramebuffersEXT)
void glDeleteTextures(int n, const unsigned *names) {
  CGLContextObj c = count ? CGLGetCurrentContext() : NULL;
  if (c && names) {
    MXEGLSurfaces();
    pthread_mutex_lock(&lock);
    for (int i = 0; i < n; i++) forget(CGLGetShareGroup(c), names[i]);
    pthread_mutex_unlock(&lock);
  }
  host("glDeleteTextures", (uint64_t)n, (uint64_t)names);
}
void glFlush(void) {
  MXEGLSurfaces();
  host("glFlush", 0, 0);
}
void glFinish(void) {
  MXEGLSurfaces();
  host("glFinish", 0, 0);
}
