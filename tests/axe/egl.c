// Single-window GLES2 bridge for the AXE portrait profile. Android renders on
// the GLSurfaceView thread. The UI thread takes a snapshot of the last complete
// frame, never a pointer into libgl storage owned by the renderer.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <unistd.h>
extern int gl_init_software(unsigned, unsigned);
extern void gl_deinit(void);
extern const uint32_t *gl_swap_buffers(void);
static unsigned display, context, surface;
struct format {
  int r, g, b, a, id;
};
static const struct format formats[] = {
    {8, 8, 8, 8, 1}, {8, 8, 8, 0, 2}, {5, 6, 5, 0, 4}};
static const struct format *active;
static bool valid(const void *cfg) {
  for (size_t i = 0; i < sizeof formats / sizeof formats[0]; ++i)
    if (cfg == &formats[i])
      return true;
  return false;
}
static _Thread_local int error;
static _Thread_local bool current;
static int consumers;
static bool allocated, bound;
static bool available;
static uint32_t front[360 * 640];
static unsigned lock;
#define LOG(m)                                                                 \
  do {                                                                         \
    ssize_t sent = write(1, m "\n", sizeof(m));                                \
    (void)sent;                                                                \
  } while (0)
static void acquire(void) {
  while (__atomic_test_and_set(&lock, __ATOMIC_ACQUIRE)) {
  }
}
static void release(void) { __atomic_clear(&lock, __ATOMIC_RELEASE); }
void *eglGetDisplay(void *n) {
  if (n) {
    error = 0x3008;
    return NULL;
  }
  return &display;
}
int eglInitialize(void *d, int *major, int *minor) {
  if (d != &display) {
    error = 0x3008;
    return 0;
  }
  __atomic_add_fetch(&consumers, 1, __ATOMIC_SEQ_CST);
  if (major)
    *major = 1;
  if (minor)
    *minor = 4;
  return 1;
}
int eglTerminate(void *d) {
  if (d != &display || consumers < 1) {
    error = 0x3008;
    return 0;
  }
  __atomic_sub_fetch(&consumers, 1, __ATOMIC_SEQ_CST);
  return 1;
}
int eglGetError(void) {
  int e = error;
  error = 0;
  return e ? e : 0x3000;
}
static int attr(const struct format *f, int k) {
  switch (k) {
  case 0x3020:
    return f->r + f->g + f->b + f->a;
  case 0x3021:
    return f->a;
  case 0x3022:
    return f->b;
  case 0x3023:
    return f->g;
  case 0x3024:
    return f->r;
  case 0x3025:
    return 32;
  case 0x3026:
  case 0x302d:
  case 0x3031:
  case 0x3032:
  case 0x30e0:
  case 0x30e1:
  case 0x303b:
    return 0;
  case 0x3027:
  case 0x3034:
    return 0x3038;
  case 0x3028:
  case 0x302e:
    return f->id;
  case 0x303c:
    return 1;
  case 0x3033:
    return 4;
  case 0x3040:
    return 4;
  case 0x303f:
    return 0x308e;
  default:
    return -1;
  }
}
int eglGetConfigAttrib(void *d, void *cfg, int k, int *out) {
  if (d != &display || !valid(cfg) || !out || attr(cfg, k) < 0) {
    error = 0x3004;
    return 0;
  }
  *out = attr(cfg, k);
  return 1;
}
int eglChooseConfig(void *d, const int *a, void **list, int cap, int *n) {
  if (!n || d != &display || consumers < 1 || cap < 0) {
    error = 0x300c;
    return 0;
  }
  *n = 0;
  for (size_t j = 0; j < sizeof formats / sizeof formats[0]; ++j) {
    const struct format *cfg = &formats[j];
    bool match = true;
    if (a)
      for (int i = 0; i < 64 && a[i] != 0x3038; i += 2) {
        int k = a[i], v = a[i + 1];
        if (v == -1)
          continue;
        int real = attr(cfg, k);
        if (real < 0) {
          error = 0x3004;
          return 0;
        }
        if (k == 0x3040 || k == 0x3033)
          match &= (real & v) == v;
        else if (k <= 0x3026 || k == 0x3031 || k == 0x3032)
          match &= real >= v;
        else
          match &= real == v;
      }
    if (!match)
      continue;
    if (list) {
      if (*n == cap)
        break;
      list[*n] = (void *)cfg;
    }
    ++(*n);
  }
  return 1;
}
int eglGetConfigs(void *d, void **list, int cap, int *n) {
  return eglChooseConfig(d, 0, list, cap, n);
}
void *eglCreateContext(void *d, void *c, void *share, const int *a) {
  if (d != &display || !consumers || !valid(c) || share || allocated || !a ||
      a[0] != 0x3098 || a[1] != 2) {
    error = 0x3009;
    return NULL;
  }
  allocated = gl_init_software(360, 640) != 0;
  if (!allocated) {
    error = 0x3003;
    return NULL;
  }
  LOG("AXE_EGL_CONTEXT");
  return &context;
}
void *eglCreateWindowSurface(void *d, void *c, void *window, const int *a) {
  if (d != &display || !consumers || !valid(c) || !window || bound) {
    error = 0x300b;
    return NULL;
  }
  active = c;
  bound = true;
  LOG("AXE_EGL_SURFACE");
  return &surface;
}
int eglMakeCurrent(void *d, void *w, void *r, void *c) {
  if (d != &display) {
    error = 0x3008;
    return 0;
  }
  if (!w && !r && !c) {
    current = false;
    return 1;
  }
  if (w != &surface || r != w || c != &context || !allocated || !bound) {
    error = 0x3009;
    return 0;
  }
  current = true;
  return 1;
}
int eglDestroyContext(void *d, void *c) {
  if (d != &display || c != &context || !allocated) {
    error = 0x3006;
    return 0;
  }
  gl_deinit();
  allocated = false;
  current = false;
  return 1;
}
int eglDestroySurface(void *d, void *w) {
  if (d != &display || w != &surface || !bound) {
    error = 0x300d;
    return 0;
  }
  bound = false;
  return 1;
}
void *eglGetCurrentDisplay(void) { return current ? &display : NULL; }
void *eglGetCurrentContext(void) { return current ? &context : NULL; }
void *eglGetCurrentSurface(int q) { return current ? &surface : NULL; }
int eglSwapBuffers(void *d, void *w) {
  if (d != &display || w != &surface || !current || !bound || !allocated) {
    error = 0x300d;
    return 0;
  }
  const uint32_t *src = gl_swap_buffers();
  if (!src) {
    error = 0x3003;
    return 0;
  }
  acquire();
  for (int i = 0; i < 360 * 640; i++) {
    uint32_t x = src[i];
    // Internal fragment arithmetic stays in 32 bits. Quantize at presentation.
    if (active->r == 5) {
      x &= 0xf8fcf8;
      x |= ((x >> 5) & 0x070007) | ((x >> 6) & 0x000300);
    }
    front[i] =
        0xff000000 | (x & 0xff00) | ((x & 255) << 16) | ((x >> 16) & 255);
  }
  if (!available)
    LOG("AXE_EGL_SWAP");
  available = true;
  release();
  return 1;
}
void copy_egl(uint32_t *dest) {
  acquire();
  if (available)
    __builtin_memcpy(dest, front, sizeof(front));
  release();
}
int bcmp(const void *a, const void *b, size_t n) {
  return __builtin_memcmp(a, b, n);
}
void rust_eh_personality(void) { _exit(121); }
