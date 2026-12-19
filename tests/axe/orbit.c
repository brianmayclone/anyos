// Orbit, a small NativeActivity tap game. No anyOS calls in the app.
#ifdef AXE_OFFLINE
#include "ndk.h"
#else
#include <android/native_activity.h>
#endif

static ANativeWindow *surface;
static AInputQueue *events;
static int x = 54, y = 88, dx = 2, dy = 1, score, focused;

static void draw(ANativeActivity *a, ANativeWindow *w) {
  if (!surface || !focused)
    return;
  AInputEvent *event;
  while (events && AInputQueue_getEvent(events, &event) == 0) {
    int handled = 0;
    if (AInputEvent_getType(event) == AINPUT_EVENT_TYPE_MOTION) {
      handled = 1;
      if (AMotionEvent_getAction(event) == AMOTION_EVENT_ACTION_DOWN) {
        int tx = (int)AMotionEvent_getX(event, 0) - x;
        int ty = (int)AMotionEvent_getY(event, 0) - y;
        if (tx * tx + ty * ty <= 18 * 18) {
          score = (score + 1) % 11;
          x = 30 + (x * 7 + score * 37) % 196;
          y = 42 + (y * 3 + score * 17) % 90;
          dx = -dx;
        } else if (score)
          score--;
      }
    }
    AInputQueue_finishEvent(events, event, handled);
  }
  ANativeWindow_Buffer buf;
  if (ANativeWindow_lock(w, &buf, 0))
    return;
  if (buf.width >= 256 && buf.height >= 160 &&
      buf.format == WINDOW_FORMAT_RGBA_8888) {
    for (int j = 0; j < 160; j++) {
      uint32_t *p = (uint32_t *)buf.bits + j * buf.stride;
      for (int i = 0; i < 256; i++) {
        int u = i - x, v = j - y, r = u * u + v * v;
        uint32_t color = 0xff210f0e + (j >> 3) * 0x010000;
        if ((i * 431 + j * 217) % 499 == 0)
          color = 0xffa97e61;
        if (j >= 9 && j < 15 && i >= 13 && i < 243 && (i - 13) % 23 < 20)
          color = (i - 13) / 23 < score ? 0xff81ffd2 : 0xff544033;
        if (r < 17 * 17)
          color = 0xff886c47;
        if (r < 15 * 15)
          color = 0xff241519;
        if (r < 12 * 12)
          color = 0xff32aaff;
        if ((u + 4) * (u + 4) + (v + 4) * (v + 4) < 10)
          color = 0xffceffff;
        if (u > -23 && u < 23 && v + u / 3 >= 0 && v + u / 3 < 3)
          color = 0xffaaffff;
        p[i] = color;
      }
    }
  }
  ANativeWindow_unlockAndPost(w);
  x += dx;
  y += dy;
  if (x <= 23 || x >= 233)
    dx = -dx;
  if (y <= 36 || y >= 141)
    dy = -dy;
}
static void window_created(ANativeActivity *a, ANativeWindow *w) {
  surface = w;
}
static void window_destroyed(ANativeActivity *a, ANativeWindow *w) {
  surface = 0;
}
static void queue_created(ANativeActivity *a, AInputQueue *q) { events = q; }
static void queue_destroyed(ANativeActivity *a, AInputQueue *q) { events = 0; }
static void focus(ANativeActivity *a, int value) { focused = value; }
void ANativeActivity_onCreate(ANativeActivity *a, void *saved, size_t size) {
  a->callbacks->onNativeWindowCreated = window_created;
  a->callbacks->onNativeWindowDestroyed = window_destroyed;
  a->callbacks->onNativeWindowRedrawNeeded = draw;
  a->callbacks->onInputQueueCreated = queue_created;
  a->callbacks->onInputQueueDestroyed = queue_destroyed;
  a->callbacks->onWindowFocusChanged = focus;
}
