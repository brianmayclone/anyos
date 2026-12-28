// Orbit, a small tap game and the first Android app of every anyOS. It is an
// ordinary NativeActivity and knows nothing about anyOS.
#include "ndk.h"

// The field is at least this large, in the pixels it is drawn with.
enum { WIDTH = 256, HEIGHT = 160 };

static ANativeWindow *surface;
static AInputQueue *events;
static int width = WIDTH, height = HEIGHT;
static float scale = 1;  // Pixels of the window for one of the field
static float x = 54, y = 88, dx = 60, dy = 30;
static int score, resumed, waiting;
static int64_t before;

static void tap(float px, float py) {
  float u = px / scale - x, v = py / scale - y;
  if (u * u + v * v <= 18 * 18) {
    score = (score + 1) % 11;
    x = 30 + ((int)x * 7 + score * 37) % (width - 60);
    y = 42 + ((int)y * 3 + score * 17) % (height - 70);
    dx = -dx;
  } else if (score) {
    score--;
  }
}
static int input(int fd, int kinds, void *data) {
  AInputEvent *event;
  while (events && AInputQueue_getEvent(events, &event) >= 0) {
    if (AInputQueue_preDispatchEvent(events, event)) continue;
    int touch = AInputEvent_getType(event) == AINPUT_EVENT_TYPE_MOTION;
    if (touch && AMotionEvent_getAction(event) == AMOTION_EVENT_ACTION_DOWN)
      tap(AMotionEvent_getX(event, 0), AMotionEvent_getY(event, 0));
    AInputQueue_finishEvent(events, event, touch);
  }
  return 1;
}

static uint32_t color(int i, int j) {
  float u = i - x, v = j - y, r = u * u + v * v;
  if (u > -23 && u < 23 && v + u / 3 >= 0 && v + u / 3 < 3) return 0xffaaffff;
  if ((u + 4) * (u + 4) + (v + 4) * (v + 4) < 10) return 0xffceffff;
  if (r < 12 * 12) return 0xff32aaff;
  if (r < 15 * 15) return 0xff241519;
  if (r < 17 * 17) return 0xff886c47;
  int step = (width - 26) / 10, at = i - 13;
  if (j >= 9 && j < 15 && at >= 0 && at < step * 10 && at % step < step - 3)
    return at / step < score ? 0xff81ffd2 : 0xff544033;
  if ((i * 431 + j * 217) % 499 == 0) return 0xffa97e61;
  return 0xff210f0e + (j * 20 / height) * 0x010000;
}
static void draw(void) {
  ANativeWindow_Buffer buf;
  if (!surface || ANativeWindow_lock(surface, &buf, 0)) return;
  if (buf.format == WINDOW_FORMAT_RGBA_8888)
    for (int j = 0; j < buf.height; j++)
      for (int i = 0; i < buf.width; i++)
        ((uint32_t *)buf.bits)[j * buf.stride + i] = color(i, j);
  ANativeWindow_unlockAndPost(surface);
}
static void frame(int64_t now, void *data) {
  waiting = 0;
  if (!resumed || !surface) return;
  // After a pause the planet goes on from where it was.
  float passed = before ? (now - before) / 1e9f : 0;
  before = now;
  if (passed > 0.1f) passed = 0.1f;
  x += dx * passed;
  y += dy * passed;
  if (x < 23 ? dx < 0 : x > width - 23 && dx > 0) dx = -dx;
  if (y < 36 ? dy < 0 : y > height - 19 && dy > 0) dy = -dy;
  draw();
  waiting = 1;
  AChoreographer_postFrameCallback64(AChoreographer_getInstance(), frame, 0);
}
static void run(void) {
  before = 0;
  if (waiting) return;
  waiting = 1;
  AChoreographer_postFrameCallback64(AChoreographer_getInstance(), frame, 0);
}

// The field has the shape of the window. Android scales it up.
static void measure(ANativeWindow *w) {
  ANativeWindow_setBuffersGeometry(w, 0, 0, WINDOW_FORMAT_RGBA_8888);
  int full = ANativeWindow_getWidth(w), high = ANativeWindow_getHeight(w);
  if (full <= 0 || high <= 0) return;
  scale = (float)full / WIDTH < (float)high / HEIGHT ? (float)full / WIDTH : (float)high / HEIGHT;
  width = full / scale;
  height = high / scale;
  if (x > width - 23) x = width - 23;
  if (y > height - 19) y = height - 19;
  ANativeWindow_setBuffersGeometry(w, width, height, WINDOW_FORMAT_RGBA_8888);
}
static void window_created(ANativeActivity *a, ANativeWindow *w) {
  surface = w;
  measure(w);
  run();
}
static void window_resized(ANativeActivity *a, ANativeWindow *w) { measure(w); }
static void window_redraw(ANativeActivity *a, ANativeWindow *w) { draw(); }
static void window_destroyed(ANativeActivity *a, ANativeWindow *w) { surface = 0; }
static void queue_created(ANativeActivity *a, AInputQueue *q) {
  events = q;
  AInputQueue_attachLooper(q, ALooper_forThread(), ALOOPER_POLL_CALLBACK, input, 0);
}
static void queue_destroyed(ANativeActivity *a, AInputQueue *q) {
  AInputQueue_detachLooper(q);
  events = 0;
}
static void resume(ANativeActivity *a) {
  resumed = 1;
  run();
}
static void pause(ANativeActivity *a) { resumed = 0; }
void ANativeActivity_onCreate(ANativeActivity *a, void *saved, size_t size) {
  a->callbacks->onResume = resume;
  a->callbacks->onPause = pause;
  a->callbacks->onNativeWindowCreated = window_created;
  a->callbacks->onNativeWindowResized = window_resized;
  a->callbacks->onNativeWindowRedrawNeeded = window_redraw;
  a->callbacks->onNativeWindowDestroyed = window_destroyed;
  a->callbacks->onInputQueueCreated = queue_created;
  a->callbacks->onInputQueueDestroyed = queue_destroyed;
}
