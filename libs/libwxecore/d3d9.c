// SPDX-License-Identifier: MIT
// Win64 D3D9 fixed-function rendering on the installed WGL provider.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
typedef struct {
  int l, t, r, b;
} Rect;
typedef struct {
  U width, height, format, count, samples, quality, swap;
  H hwnd;
  U windowed, depth, depth_format, flags, hz, interval;
} Present;
_Static_assert(offsetof(Present, hwnd) == 32 && sizeof(Present) == 64,
               "D3DPRESENT_PARAMETERS");
#define IMPORT __declspec(dllimport)
IMPORT H GetProcessHeap(void);
IMPORT void *HeapAlloc(H, U, size_t);
IMPORT int HeapFree(H, U, void *);
IMPORT H LoadLibraryA(const char *);
IMPORT int FreeLibrary(H);
IMPORT void *GetProcAddress(H, const char *);
IMPORT int GetClientRect(H, Rect *);
IMPORT void OutputDebugStringA(const char *);
IMPORT U WxeMemoryStats(uint64_t *, U);
H GetDC(H);
IMPORT int GetSystemMetrics(int);
H MonitorFromWindow(H, U);
int ReleaseDC(H, H);
int GetPixelFormat(H);
int ChoosePixelFormat(H, const void *);
int SetPixelFormat(H, int, const void *);
int SwapBuffers(H);
static void *alloc(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void drop(void *p) {
  if (p)
    HeapFree(GetProcessHeap(), 0, p);
}
enum {
  INVALID = 0x8876086c,
  UNAVAILABLE = 0x8876086a,
  OOM = 0x8007000e,
  LOST = 0x88760868,
  NOTIMPL = 0x80004001
};
static U unsupported(void) { return NOTIMPL; }
// clang-format off
#define GL_FUNCS(X) \
  X(H, wglCreateContext, H) \
  X(int, wglMakeCurrent, H, H) \
  X(int, wglDeleteContext, H) \
  X(const char *, glGetString, U) \
  X(void, glGetIntegerv, U, int *) \
  X(U, glGetError, void) \
  X(void, glClearColor, float, float, float, float) \
  X(void, glClear, U) \
  X(void, glClearDepth, double) \
  X(void, glEnable, U) \
  X(void, glDisable, U) \
  X(void, glDepthFunc, U) \
  X(void, glDepthMask, unsigned char) \
  X(void, glAlphaFunc, U, float) \
  X(void, glBlendFunc, U, U) \
  X(void, glCullFace, U) \
  X(void, glColorMask, unsigned char, unsigned char, unsigned char, unsigned char) \
  X(void, glScissor, int, int, int, int) \
  X(void, glViewport, int, int, int, int) \
  X(void, glDepthRange, double, double) \
  X(void, glMatrixMode, U) \
  X(void, glLoadMatrixf, const float *) \
  X(void, glLoadIdentity, void) \
  X(void, glEnableClientState, U) \
  X(void, glDisableClientState, U) \
  X(void, glVertexPointer, int, U, int, const void *) \
  X(void, glColorPointer, int, U, int, const void *) \
  X(void, glTexCoordPointer, int, U, int, const void *) \
  X(void, glDrawArrays, U, int, int) \
  X(void, glDrawElements, U, int, U, const void *) \
  X(void, glGenTextures, int, U *) \
  X(void, glDeleteTextures, int, const U *) \
  X(void, glBindTexture, U, U) \
  X(void, glTexImage2D, U, int, int, int, int, int, U, U, const void *) \
  X(void, glTexParameteri, U, U, int) \
  X(void, glTexEnvi, U, U, int) \
  X(void, glFogf, U, float) \
  X(void, glFogfv, U, const float *) \
  X(void, glReadPixels, int, int, int, int, U, U, void *)
// clang-format on
#define FIELD(ret, name, ...) ret (*name)(__VA_ARGS__);
typedef struct {
  GL_FUNCS(FIELD)
} GL;
typedef struct Device Device;
typedef struct {
  const void *const *vt;
  U refs;
} Object;
typedef struct {
  Object base;
  H module;
  GL gl;
  char renderer[512];
} Factory;
typedef struct {
  Object base;
  Device *owner;
  U type, size, format, levels, texture, dirty, locked, bound;
  U width, height;
  unsigned char *data;
} Resource;
struct Device {
  Object base;
  Factory *parent;
  GL gl;
  H window, dc, ctx;
  U width, height, format, maxtex, scene;
  Resource *vb, *ib, *tex;
  U stride, offset, fvf, alpha, ref, src, dst, color, depth, mip;
};
static const void *const factory_vt[17];
static const void *const device_vt[119];
static const void *const buffer_vt[14];
static const void *const texture_vt[22];
static const void *const surface_vt[17];

static U retain(Object *o) {
  return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
// Installed streams have an internal binding independent of public COM refs.
// A public resource reference keeps its device alive, a binding cannot form a
// cycle.
static void dispose(Resource *r) {
  if (r->texture)
    r->owner->gl.glDeleteTextures(1, &r->texture);
  drop(r->data);
  drop(r);
}
static void attach(Resource **slot, Resource *r) {
  Resource *old = *slot;
  if (old == r)
    return;
  *slot = r;
  if (r)
    r->bound = 1;
  if (old) {
    old->bound = 0;
    if (!old->base.refs)
      dispose(old);
  }
}
static U release(Object *o) {
  if (!o)
    return 0;
  U refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
  if (refs)
    return refs;
  if (o->vt == factory_vt) {
    Factory *f = (Factory *)o;
    if (f->module)
      FreeLibrary(f->module);
  } else if (o->vt == device_vt) {
    Device *d = (Device *)o;
    attach(&d->vb, NULL);
    attach(&d->ib, NULL);
    attach(&d->tex, NULL);
    if (d->ctx) {
      d->gl.wglMakeCurrent(0, 0);
      d->gl.wglDeleteContext(d->ctx);
    }
    if (d->dc)
      ReleaseDC(d->window, d->dc);
    release((Object *)d->parent);
  } else {
    Resource *r = (Resource *)o;
    Device *d = r->owner;
    if (!r->bound)
      dispose(r);
    release(&d->base);
    return 0;
  }
  drop(o);
  return 0;
}
static U query(Object *o, const U *iid, Object **out) {
  if (!out || !iid)
    return 0x80004003;
  *out = NULL;
  static const U ids[][4] = {{0, 0, 0xc0, 0x46000000},
                             {0x81bdcbca, 0x426d64d4, 0x01ad8dae, 0x5c27f447},
                             {0xd0223b96, 0x43fdbf7a, 0x3ba4bd92, 0xebb9820d},
                             {0xb64bb1b5, 0x4df6fd70, 0xd01991bf, 0xe35524a1},
                             {0x7c9dd65e, 0x4529d3f7, 0x5878eeac, 0x35deac30},
                             {0x85c31227, 0x4f003de5, 0x1af13a9b, 0xb5188cc3},
                             {0x0cfbaf3a, 0x429a9ff6, 0x79a2b399, 0x9bb8f86a}};
  U k = o->vt == factory_vt          ? 1
        : o->vt == device_vt         ? 2
        : o->vt == texture_vt        ? 5
        : o->vt == surface_vt        ? 6
        : ((Resource *)o)->type == 6 ? 3
                                     : 4;
  for (;; k = 0) {
    U n = 0;
    while (n < 4 && ids[k][n] == iid[n])
      ++n;
    if (n == 4) {
      *out = o;
      retain(o);
      return 0;
    }
    if (!k)
      return 0x80004002;
  }
}
static U adapters(Factory *f) { return 1; }
static U identifier(Factory *f, U adapter, U flags, char *id) {
  if (!id || adapter)
    return INVALID;
  __builtin_memset(id, 0, 1100);
  __builtin_memcpy(id, "opengl32.dll", 13);
  __builtin_memcpy(id + 512, f->renderer, 512);
  return 0;
}
static U check(Factory *f, U adapter, U type, U display, U color, U windowed) {
  return !adapter && type == 1 && windowed && display == 22 &&
                 (color == 21 || color == 22 || !color)
             ? 0
             : UNAVAILABLE;
}
static U depth_check(Factory *f, U adapter, U type, U display, U color,
                     U depth) {
  return !check(f, adapter, type, display, color, 1) && depth == 77
             ? 0
             : UNAVAILABLE;
}
static U caps(Device *d, U *out) {
  if (!out)
    return INVALID;
  __builtin_memset(out, 0, 304);
  out[0] = 1;
  out[8] = 0x80; // D3DPMISCCAPS_COLORWRITEENABLE
  out[22] = out[23] = d->maxtex;
  out[37] = out[38] = 1;
  return 0;
}
// Programs also ask before there is a device. WPF compares the monitor with
// its own list and shows nothing if it does not find it there. The limit for
// textures is what every OpenGL 3 has.
static U factory_caps(Factory *f, U adapter, U type, U *out) {
  if (adapter || !out)
    return INVALID;
  if (type != 1)
    return UNAVAILABLE;
  Device any = {.maxtex = 2048};
  return caps(&any, out);
}
static H monitor(Factory *f, U adapter) {
  return adapter ? 0 : MonitorFromWindow(0, 1); // MONITOR_DEFAULTTOPRIMARY
}
typedef struct {
  U width, height, hz, format;
} Mode;
static U display_mode(Factory *f, U adapter, Mode *out) {
  if (adapter || !out)
    return INVALID;
  *out = (Mode){GetSystemMetrics(0), GetSystemMetrics(1), 60, 22};
  return 0;
}
// The mode of the desktop is the only one.
static U mode_count(Factory *f, U adapter, U format) {
  return !adapter && format == 22;
}
static U enum_mode(Factory *f, U adapter, U format, U index, Mode *out) {
  if (index || !mode_count(f, adapter, format))
    return INVALID;
  return display_mode(f, adapter, out);
}
static U memory(Device *d) {
  uint64_t stats[5];
  if (!WxeMemoryStats(stats, sizeof stats))
    return 0;
  return stats[2] > UINT32_MAX / 1024 ? UINT32_MAX : (U)stats[2] * 1024;
}
static U reset(Device *d, Present *p) {
  if (!p || d->scene || !p->windowed || p->samples || p->count > 1 ||
      p->swap != 1 || (p->hwnd && p->hwnd != d->window) ||
      (p->depth && p->depth_format != 77) ||
      check(d->parent, 0, 1, 22, p->format, p->windowed))
    return INVALID;
  Rect r;
  if (!GetClientRect(d->window, &r) || r.r <= 0 || r.b <= 0)
    return INVALID;
  if (!p->width)
    p->width = r.r;
  if (!p->height)
    p->height = r.b;
  if (!p->format)
    p->format = 22;
  if (p->width > 16384 || p->height > 16384)
    return INVALID;
  attach(&d->vb, NULL);
  attach(&d->ib, NULL);
  attach(&d->tex, NULL);
  d->stride = d->offset = d->fvf = d->ref = d->dst = d->mip = 0;
  d->gl.glDisable(0xde1); // GL_TEXTURE_2D
  d->gl.glDisable(0xb60); // GL_FOG
  d->gl.glDisable(0xbe2); // GL_BLEND
  d->gl.glDisable(0xbc0); // GL_ALPHA_TEST
  d->gl.glDisable(0xc11); // GL_SCISSOR_TEST
  d->gl.glDisableClientState(0x8078); // GL_TEXTURE_COORD_ARRAY
  d->gl.glColorMask(1, 1, 1, 1);
  d->gl.glDepthMask(1);
  d->gl.glDepthRange(0, 1);
  d->gl.glBlendFunc(1, 0);
  d->gl.glAlphaFunc(0x207, 0);
  for (U matrix = 0x1700; matrix <= 0x1702; ++matrix) {
    d->gl.glMatrixMode(matrix);
    d->gl.glLoadIdentity();
  }
  d->width = p->width;
  d->height = p->height;
  d->format = p->format;
  d->gl.glViewport(0, 0, d->width, d->height);
  d->gl.glScissor(0, 0, d->width, d->height);
  d->gl.glEnableClientState(0x8074);
  d->gl.glEnableClientState(0x8076);
  d->gl.glDepthFunc(0x203);
  (p->depth ? d->gl.glEnable : d->gl.glDisable)(0xb71);
  d->alpha = 0x207;
  d->color = 15;
  d->depth = 1;
  d->src = 1;
  return 0;
}
static U create(Factory *f, U adapter, U type, H focus, U flags, Present *p,
                Device **out) {
  if (!out || !p || adapter || type != 1)
    return INVALID;
  *out = NULL;
  Device *d = alloc(sizeof *d);
  if (!d)
    return OOM;
  d->base = (Object){device_vt, 1};
  d->parent = f;
  retain(&f->base);
  d->gl = f->gl;
  d->window = p->hwnd ? p->hwnd : focus;
  d->dc = GetDC(d->window);
  static const unsigned char desc[40] = {
      [0] = 40, [2] = 1, [4] = 0x25, [9] = 24, [23] = 24};
  U result = UNAVAILABLE;
  if (!d->dc)
    goto fail;
  if (!GetPixelFormat(d->dc)) {
    int format = ChoosePixelFormat(d->dc, desc);
    if (format <= 0 || !SetPixelFormat(d->dc, format, desc))
      goto fail;
  }
  d->ctx = d->gl.wglCreateContext(d->dc);
  if (!d->ctx || !d->gl.wglMakeCurrent(d->dc, d->ctx))
    goto fail;
  const char *name = d->gl.glGetString(0x1f01);
  if (!name)
    goto fail;
  OutputDebugStringA(name);
  U i = 0;
  while (i < 511 && name[i]) {
    f->renderer[i] = name[i];
    ++i;
  }
  f->renderer[i] = 0;
  int limit = 0;
  d->gl.glGetIntegerv(0xd33, &limit);
  if (limit <= 0) goto fail;
  d->maxtex = limit > 16384 ? 16384 : limit;
  result = reset(d, p);
  if (result)
    goto fail;
  *out = d;
  return 0;
fail:
  release(&d->base);
  return result;
}
static U cooperative(Device *d) {
  Rect r;
  return GetClientRect(d->window, &r) ? 0 : LOST;
}
static U present(Device *d, Rect *src, Rect *dst, H hwnd, void *dirty) {
  if (src || dst || dirty || d->scene || (hwnd && hwnd != d->window))
    return INVALID;
  return SwapBuffers(d->dc) ? 0 : LOST;
}
static U begin(Device *d) {
  if (d->scene)
    return INVALID;
  d->scene = 1;
  return 0;
}
static U end(Device *d) {
  if (!d->scene)
    return INVALID;
  d->scene = 0;
  return 0;
}
void *d3d9_card(U sdk);
__declspec(dllexport) Factory *Direct3DCreate9(U sdk) {
  if (sdk != 32)
    return NULL;
  Factory *f = d3d9_card(sdk);
  if (f)
    return f;
  f = alloc(sizeof *f);
  if (!f)
    return NULL;
  f->base = (Object){factory_vt, 1};
  __builtin_memcpy(f->renderer, "WXE WGL", 8);
  f->module = LoadLibraryA("C:\\Windows\\System32\\opengl32.dll");
  if (!f->module)
    goto fail;
#define LOAD(ret, name, ...)                                                   \
  if (!(f->gl.name = GetProcAddress(f->module, #name)))                        \
    goto fail;
  GL_FUNCS(LOAD)
  return f;
fail:
  release(&f->base);
  return NULL;
}
// Resource storage and lock ranges are in guest memory.
static U resource(Device *d, U type, U size, U format, Resource **out) {
  if (!out)
    return INVALID;
  *out = NULL;
  if (size > 0x40000000)
    return OOM;
  Resource *r = alloc(sizeof *r);
  if (!r)
    return OOM;
  if (size && !(r->data = alloc(size))) {
    drop(r);
    return OOM;
  }
  r->base = (Object){type == 1   ? surface_vt
                     : type == 3 ? texture_vt
                                 : buffer_vt,
                     1};
  r->type = type;
  r->format = format;
  r->owner = d;
  r->size = size;
  retain(&d->base);
  *out = r;
  return 0;
}
static U vertex(Device *d, U size, U usage, U fvf, U pool, Resource **out,
                H *shared) {
  if (!size || shared)
    return INVALID;
  return resource(d, 6, size, 100, out);
}
static U index_buffer(Device *d, U size, U usage, U format, U pool,
                      Resource **out, H *shared) {
  if (!size || shared || format != 101 || size % 2)
    return INVALID;
  return resource(d, 7, size, format, out);
}
static U lock(Resource *r, U offset, U size, void **out, U flags) {
  if (!out || r->locked || offset >= r->size || size > r->size - offset)
    return INVALID;
  *out = r->data + offset;
  r->locked = 1;
  return 0;
}
static U unlock(Resource *r) {
  if (!r->locked)
    return INVALID;
  r->locked = 0;
  return 0;
}
static U stream(Device *d, U slot, Resource *r, U offset, U stride) {
  if (slot || (r && (r->type != 6 || r->owner != d || offset >= r->size ||
                     stride > 2048)))
    return INVALID;
  attach(&d->vb, r);
  d->offset = offset;
  d->stride = stride;
  return 0;
}
static U indices(Device *d, Resource *r) {
  if (r && (r->owner != d || r->type != 7))
    return INVALID;
  attach(&d->ib, r);
  return 0;
}
static U extent(U n, U level) {
  n >>= level;
  return n ? n : 1;
}
static U mip_offset(U w, U h, U level) {
  U size = 0;
  for (U i = 0; i < level; i++)
    size += extent(w, i) * extent(h, i) * 4;
  return size;
}
static U texture(Device *d, U w, U h, U count, U usage, U fmt, U pool,
                 Resource **out, H *shared) {
  if (!w || !h || w > d->maxtex || h > d->maxtex || shared || usage ||
      fmt != 21 || pool > 2)
    return INVALID;
  U max = 1;
  for (U dim = w > h ? w : h; dim > 1; dim >>= 1)
    max++;
  if (!count)
    count = max;
  if (count > max)
    return INVALID;
  U hr = resource(d, 3, mip_offset(w, h, count), fmt, out);
  if (!hr) {
    Resource *r = *out;
    r->width = w;
    r->height = h;
    r->levels = count;
    r->dirty = 1;
  }
  return hr;
}
static U levels(Resource *r) { return r->levels; }
typedef struct {
  int pitch;
  void *bits;
} Locked;
static U locktex(Resource *r, U lvl, Locked *out, const Rect *rect, U flags) {
  if (!out || lvl >= r->levels || !r->data || r->locked)
    return INVALID;
  int w = extent(r->width, lvl), h = extent(r->height, lvl);
  unsigned char *p = r->data + mip_offset(r->width, r->height, lvl);
  if (rect) {
    if (rect->l < 0 || rect->t < 0 || rect->r > w || rect->b > h ||
        rect->l >= rect->r || rect->t >= rect->b)
      return INVALID;
    p += 4 * (rect->l + rect->t * w);
  }
  *out = (Locked){4 * w, p};
  r->locked = lvl + 1;
  if (!(flags & 16))
    r->dirty = 1;
  return 0;
}
static U unlocktex(Resource *r, U lvl) {
  if (lvl >= r->levels || r->locked != lvl + 1)
    return INVALID;
  return unlock(r);
}
static U update(Device *d, Resource *src, Resource *dst) {
  if (!src || !dst || src == dst || src->owner != d || dst->owner != d ||
      src->type != 3 || dst->type != 3 || src->width != dst->width ||
      src->height != dst->height || src->levels != dst->levels || src->locked ||
      dst->locked)
    return INVALID;
  __builtin_memcpy(dst->data, src->data, src->size);
  dst->dirty = 1;
  return 0;
}
static U bind(Device *d, U slot, Resource *r) {
  if (slot || (r && (r->type != 3 || r->owner != d)))
    return INVALID;
  attach(&d->tex, r);
  return 0;
}
static U surface(Device *d, U w, U h, U fmt, int back, Resource **out) {
  if (!w || !h || w > 16384 || h > 16384 || (fmt != 21 && fmt != 22))
    return INVALID;
  U hr = resource(d, 1, back ? 0 : w * h * 4, fmt, out);
  if (!hr) {
    Resource *r = *out;
    r->width = w;
    r->height = h;
    r->levels = 1;
  }
  return hr;
}
static U offscreen(Device *d, U w, U h, U fmt, U pool, Resource **out,
                   H *shared) {
  if (shared || pool != 2)
    return INVALID;
  return surface(d, w, h, fmt, 0, out);
}
static U backbuffer(Device *d, U swap, U index, U type, Resource **out) {
  if (swap || index || type)
    return INVALID;
  return surface(d, d->width, d->height, d->format, 1, out);
}
static U description(Resource *r, U *out) {
  if (!out)
    return INVALID;
  U desc[8] = {r->format, 1, !r->data, r->data ? 2 : 0,
               0,         0, r->width, r->height};
  __builtin_memcpy(out, desc, sizeof desc);
  return 0;
}
static U locksurface(Resource *r, Locked *out, Rect *rect, U flags) {
  return locktex(r, 0, out, rect, flags);
}
static U unlocksurface(Resource *r) { return unlock(r); }
static U readback(Device *d, Resource *src, Resource *dst) {
  if (!src || !dst || src->owner != d || dst->owner != d || src->type != 1 ||
      dst->type != 1 || src->data || !dst->data || dst->locked ||
      dst->width != d->width || dst->height != d->height ||
      src->format != dst->format)
    return INVALID;
  U pitch = d->width * 4;
  unsigned char *row = alloc(pitch);
  if (!row)
    return OOM;
  // glGetError is sticky across calls. Only report an error from this read.
  for (int i = 0; i < 8 && d->gl.glGetError(); ++i) {}
  d->gl.glReadPixels(0, 0, d->width, d->height, 0x80e1, 0x1401, dst->data);
  for (U i = 0; i < d->height / 2; ++i) {
    unsigned char *a = dst->data + i * pitch,
                  *b = dst->data + (d->height - i - 1) * pitch;
    __builtin_memcpy(row, a, pitch);
    __builtin_memcpy(a, b, pitch);
    __builtin_memcpy(b, row, pitch);
  }
  drop(row);
  return d->gl.glGetError() ? INVALID : 0;
}
// Fixed-function state. D3D9 render-state values are DWORDs, including
// the bit representations of fog parameters.
static void channels(GL *g, U v) { g->glColorMask(v & 1, v & 2, v & 4, v & 8); }
static void unpack(U v, float *c) {
  c[0] = (v >> 16 & 255) / 255.f;
  c[1] = (v >> 8 & 255) / 255.f;
  c[2] = (v & 255) / 255.f;
  c[3] = (v >> 24) / 255.f;
}
static U clear(Device *d, U n, const Rect *rects, U flags, U argb, float z,
               U stencil) {
  if (n || rects || flags & ~3u || !flags)
    return INVALID;
  GL *g = &d->gl;
  float c[4];
  unpack(argb, c);
  g->glClearColor(c[0], c[1], c[2], c[3]);
  g->glClearDepth(z);
  channels(g, 15);
  g->glDepthMask(1);
  g->glClear((flags & 1 ? 0x4000 : 0) | (flags & 2 ? 0x100 : 0));
  channels(g, d->color);
  g->glDepthMask(d->depth);
  return 0;
}
static U scissor(Device *d, const Rect *r) {
  if (!r || r->l < 0 || r->t < 0 || r->r < r->l || r->b < r->t ||
      r->r > (int)d->width || r->b > (int)d->height)
    return INVALID;
  d->gl.glScissor(r->l, d->height - r->b, r->r - r->l, r->b - r->t);
  return 0;
}
typedef struct {
  U x, y, w, h;
  float min, max;
} Viewport;
static U viewport(Device *d, const Viewport *v) {
  if (!v || !v->w || !v->h || v->w > d->width || v->h > d->height ||
      v->x > d->width - v->w || v->y > d->height - v->h)
    return INVALID;
  d->gl.glViewport(v->x, d->height - v->y - v->h, v->w, v->h);
  d->gl.glDepthRange(v->min, v->max);
  return 0;
}
static U transform(Device *d, U type, const float *m) {
  if (!m)
    return INVALID;
  GL *g = &d->gl;
  float a[16];
  __builtin_memcpy(a, m, sizeof a);
  // A D3D row-vector matrix is already column-major for OpenGL. Map
  // D3D's near plane at zero to -w and move pixel centers by half a pixel.
  if (type == 3) {
    g->glMatrixMode(0x1701);
    for (int i = 0; i < 16; i += 4) {
      a[i] += m[i + 3] / d->width;
      a[i + 1] -= m[i + 3] / d->height;
      a[i + 2] = 2 * m[i + 2] - m[i + 3];
    }
  } else if (type == 2)
    g->glMatrixMode(0x1700);
  else if (type == 16) {
    g->glMatrixMode(0x1702);
    a[12] = m[8];
    a[13] = m[9];
  } else
    return NOTIMPL;
  g->glLoadMatrixf(a);
  return 0;
}
static void toggle(GL *g, U cap, U value) {
  (value ? g->glEnable : g->glDisable)(cap);
}
static U render(Device *d, U state, U value) {
  GL *g = &d->gl;
  switch (state) {
  case 7:
    toggle(g, 0xb71, value);
    break;
  case 14:
    d->depth = !!value;
    g->glDepthMask(d->depth);
    break;
  case 15:
    toggle(g, 0xbc0, value);
    break;
  case 19:
  case 20: {
    static const U factors[] = {0,     0,     1,     0x300, 0x301, 0x302,
                                0x303, 0x304, 0x305, 0x306, 0x307, 0x308};
    if (!value || value > 11)
      return INVALID;
    if (state == 19)
      d->src = factors[value];
    else
      d->dst = factors[value];
    g->glBlendFunc(d->src, d->dst);
    break;
  }
  case 22:
    if (!value || value > 3)
      return INVALID;
    toggle(g, 0xb44, value != 1);
    g->glCullFace(value == 2 ? 0x405 : 0x404);
    break;
  case 23:
    if (!value || value > 8)
      return INVALID;
    g->glDepthFunc(0x1ff + value);
    break;
  case 24:
  case 25:
    if (state == 24)
      d->ref = value & 255;
    else {
      if (!value || value > 8)
        return INVALID;
      d->alpha = 0x1ff + value;
    }
    g->glAlphaFunc(d->alpha, d->ref / 255.f);
    break;
  case 27:
    toggle(g, 0xbe2, value);
    break;
  case 28:
    toggle(g, 0xb60, value);
    break;
  case 34: {
    float c[4];
    unpack(value, c);
    g->glFogfv(0xb66, c);
    break;
  }
  case 35:
    if (value > 3)
      return INVALID;
    g->glFogf(0xb65, value == 1 ? 0x800 : value == 2 ? 0x801 : 0x2601);
    break;
  case 36:
  case 37:
  case 38: {
    float v;
    __builtin_memcpy(&v, &value, 4);
    g->glFogf(state == 36 ? 0xb63 : state == 37 ? 0xb64 : 0xb62, v);
    break;
  }
  case 29:
  case 137:
  case 141:
  case 142:
  case 165:
    return value ? NOTIMPL : 0;
  case 168:
    d->color = value;
    channels(g, value);
    break;
  case 174:
    toggle(g, 0xc11, value);
    break;
  default:
    return NOTIMPL;
  }
  return 0;
}
static U stage(Device *d, U slot, U state, U value) {
  if (slot)
    return INVALID;
  GL *g = &d->gl;
  if (state == 4 && (value == 2 || value == 4)) {
    g->glTexEnvi(0x2300, 0x2200, 0x8570); // COMBINE, RGB defaults to MODULATE
    g->glTexEnvi(0x2300, 0x8572, value == 2 ? 0x1e01 : 0x2100);
    return 0;
  }
  if (state == 24 && (value == 0 || value == 2)) {
    if (!value) {
      g->glMatrixMode(0x1702);
      g->glLoadIdentity();
    }
    return 0;
  }
  return NOTIMPL;
}
static U sampler(Device *d, U slot, U state, U value) {
  if (slot || state != 7 || value > 2)
    return NOTIMPL;
  d->mip = value;
  return 0;
}
static U fvf(Device *d, U v) {
  if (v != 0x42 && v != 0x142)
    return NOTIMPL;
  d->fvf = v;
  return 0;
}
static void upload(Device *d, Resource *r) {
  GL *g = &d->gl;
  if (!r->texture)
    g->glGenTextures(1, &r->texture);
  g->glBindTexture(0xde1, r->texture);
  if (r->dirty) {
    for (U i = 0; i < r->levels; i++)
      g->glTexImage2D(0xde1, i, 0x8058, extent(r->width, i),
                      extent(r->height, i), 0, 0x80e1, 0x1401,
                      r->data + mip_offset(r->width, r->height, i));
    g->glTexParameteri(0xde1, 0x813d, r->levels - 1);
    g->glTexParameteri(0xde1, 0x2800, 0x2600);
    r->dirty = 0;
  }
  g->glTexParameteri(0xde1, 0x2801,
                     d->mip == 2 ? 0x2702
                     : d->mip    ? 0x2700
                                 : 0x2600);
}
static U primitives(Device *d, U topology, int base, U min, U count, U start,
                    U n, int indexed) {
  Resource *v = d->vb, *ib = d->ib;
  GL *g = &d->gl;
  if (!d->scene || !v || v->locked || !d->fvf || !n || n > 0x1fffffff)
    return INVALID;
  U bytes = d->fvf == 0x142 ? 24 : 16;
  if (d->stride < bytes || v->size - d->offset < bytes || base < 0)
    return INVALID;
  U available = 1 + (v->size - d->offset - bytes) / d->stride;
  if ((U)base >= available)
    return INVALID;
  available -= base;
  if (topology != 2 && topology != 4)
    return NOTIMPL;
  U total = n * (topology == 2 ? 2 : 3), mode = topology == 2 ? 1 : 4;
  const uint16_t *idx = NULL;
  if (indexed) {
    if (!ib || ib->locked || min > available || count > available - min ||
        start > ib->size / 2 || total > ib->size / 2 - start)
      return INVALID;
    idx = (const uint16_t *)ib->data + start;
    for (U i = 0; i < total; i++)
      if ((U)idx[i] - min >= count)
        return INVALID;
  } else if (start > available || total > available - start)
    return INVALID;
  unsigned char *p = v->data + d->offset + base * d->stride;
  g->glVertexPointer(3, 0x1406, d->stride, p);
  g->glColorPointer(0x80e1, 0x1401, d->stride,
                    p + 12); // D3DCOLOR is packed BGRA
  if (bytes == 24 && d->tex) {
    if (d->tex->locked)
      return INVALID;
    upload(d, d->tex);
    g->glEnable(0xde1);
    g->glEnableClientState(0x8078);
    g->glTexCoordPointer(2, 0x1406, d->stride, p + 16);
  } else {
    g->glDisable(0xde1);
    g->glDisableClientState(0x8078);
  }
  if (indexed)
    g->glDrawElements(mode, total, 0x1403, idx);
  else
    g->glDrawArrays(mode, start, total);
  return 0;
}
static U draw(Device *d, U topology, U start, U count) {
  return primitives(d, topology, 0, 0, 0, start, count, 0);
}
static U indexed(Device *d, U topology, int base, U min, U count, U start,
                 U n) {
  return primitives(d, topology, base, min, count, start, n, 1);
}
// COM slot order for IDirect3D9 and its children.
static const void *const factory_vt[17] = {
    query,       retain,      release,     unsupported, adapters,
    identifier,  mode_count,  enum_mode,   display_mode, check,
    unsupported, unsupported, depth_check, unsupported, factory_caps,
    monitor,     create,
};
static const void *const device_vt[119] = {
    query,       retain,      release,      cooperative, memory,
    unsupported, unsupported, caps,         unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    unsupported, reset,       present,      backbuffer,  unsupported,
    unsupported, unsupported, unsupported,  texture,     unsupported,
    unsupported, vertex,      index_buffer, unsupported, unsupported,
    unsupported, update,      readback,     unsupported, unsupported,
    unsupported, offscreen,   unsupported,  unsupported, unsupported,
    unsupported, begin,       end,          clear,       transform,
    unsupported, unsupported, viewport,     unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    unsupported, unsupported, render,       unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    bind,        unsupported, stage,        unsupported, sampler,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    scissor,     unsupported, unsupported,  unsupported, unsupported,
    unsupported, draw,        indexed,      unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, fvf,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    stream,      unsupported, unsupported,  unsupported, indices,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported, unsupported,
    unsupported, unsupported, unsupported,  unsupported,
};
static const void *const buffer_vt[14] = {
    query,       retain,      release,     unsupported, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, lock,        unlock,      unsupported,
};
static const void *const texture_vt[22] = {
    query,       retain,      release,     unsupported, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, unsupported, unsupported, levels,      unsupported,
    unsupported, unsupported, unsupported, unsupported, locktex,
    unlocktex,   unsupported,
};
static const void *const surface_vt[17] = {
    query,       retain,      release,     unsupported, unsupported,
    unsupported, unsupported, unsupported, unsupported, unsupported,
    unsupported, unsupported, description, locksurface, unlocksurface,
    unsupported, unsupported,
};
