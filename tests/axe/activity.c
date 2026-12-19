// Static AXE subset of libandroid for the experimental system fixture.
// One window, one touch pointer. The host requests one frame at a time.
#ifdef AXE_OFFLINE
#include "ndk.h"
#else
#include <android/native_activity.h>
#endif

struct ANativeWindow {
  int locked;
};
struct AInputEvent {
  int action, x, y;
};
struct AInputQueue {
  struct AInputEvent items[16];
  unsigned head, tail;
};
static ANativeWindow window;
static int format = WINDOW_FORMAT_RGBA_8888;
int32_t ANativeWindow_setBuffersGeometry(ANativeWindow *w, int32_t width,
                                         int32_t height, int32_t mode) {
  if (w != &window || w->locked || (width || height) ||
      (mode != 1 && mode != 2))
    return -1;
  format = mode;
  return 0;
}
static AInputQueue queue;
static ANativeActivityCallbacks callbacks;
static ANativeActivity activity;
static uint32_t pixels[256 * 160];

static long io(long nr, long fd, void *ptr, long len) {
  long result;
  __asm__ volatile("syscall"
                   : "=a"(result)
                   : "a"(nr), "D"(fd), "S"(ptr), "d"(len)
                   : "rcx", "r11", "memory");
  return result;
}
static void terminate(int status) {
  io(60, status, 0, 0);
  __builtin_unreachable();
}
static int transfer(int output, void *ptr, long size) {
  char *p = ptr;
  while (size) {
    long n = io(output, output, p, size);
    if (n == -11 || n == -4)
      continue;
    if (n <= 0 || n > size)
      return -1;
    p += n;
    size -= n;
  }
  return 0;
}
int32_t ANativeWindow_lock(ANativeWindow *w, ANativeWindow_Buffer *buf,
                           ARect *dirty) {
  if (w != &window || w->locked)
    return -1;
  w->locked = 1;
  buf->width = buf->stride = 256;
  buf->height = 160;
  buf->format = format;
  buf->bits = pixels;
  return 0;
}
int32_t ANativeWindow_unlockAndPost(ANativeWindow *w) {
  if (w != &window || !w->locked)
    return -1;
  w->locked = 0;
  if (format == 2)
    for (unsigned i = 0; i < 256 * 160; i++)
      pixels[i] |= 0xff000000;
  if (transfer(1, pixels, sizeof pixels))
    terminate(2);
  return 0;
}
int32_t AInputQueue_getEvent(AInputQueue *q, AInputEvent **event) {
  if (q->head == q->tail)
    return -1;
  *event = &q->items[q->head % 16];
  return 0;
}
void AInputQueue_finishEvent(AInputQueue *q, AInputEvent *e, int handled) {
  if (q->head != q->tail && e == &q->items[q->head % 16])
    q->head++;
}
int32_t AInputEvent_getType(const AInputEvent *e) {
  return AINPUT_EVENT_TYPE_MOTION;
}
int32_t AMotionEvent_getAction(const AInputEvent *e) { return e->action; }
float AMotionEvent_getX(const AInputEvent *e, size_t index) { return e->x; }
float AMotionEvent_getY(const AInputEvent *e, size_t index) { return e->y; }

#define CALL(name, ...)                                                        \
  do {                                                                         \
    if (callbacks.name)                                                        \
      callbacks.name(&activity, ##__VA_ARGS__);                                \
  } while (0)
#include "looper.h"
#ifdef AXE_DYNAMIC
#include "linker.h"
#endif
__attribute__((force_align_arg_pointer)) void _start(void) {
  activity.callbacks = &callbacks;
#ifdef AXE_DYNAMIC
  Create create = link_activity();
  if (!create)
    terminate(3);
  create(&activity, 0, 0);
#else
  ANativeActivity_onCreate(&activity, 0, 0);
#endif
  while (!finished)
    poll_event();
  terminate(0);
}
