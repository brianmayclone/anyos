// PixelCopy: an app reads back what its window, a map or a video shows. Android
// copies with the graphics driver. This takes the last frame that was drawn.
#include "copies.h"
#include "images.h"
#include "textures.h"

#include <algorithm>
#include <android/native_window_jni.h>
#include <poll.h>
#include <unistd.h>

namespace {
enum { SUCCESS = 0, UNKNOWN = 1, NO_DATA = 3, SOURCE_INVALID = 4, DESTINATION_INVALID = 5 };  // PixelCopy.ERROR_*
constexpr int LAST_BUFFER = 49;  // Android 14: NATIVE_WINDOW_GET_LAST_QUEUED_BUFFER2

// The beginning of Android's window (system/window.h), which does not change.
struct Window {
  int magic, version;
  void *reserved[4], *acquire, *release;
  uint32_t flags;
  int least, most;
  float dpi[2];
  intptr_t oem[4];
  void *interval, *dequeue, *lock, *queue, *query;
  int (*perform)(Window *, int, ...);
};
static_assert(offsetof(Window, perform) == 152);

int copy(JNIEnv *e, ANativeWindow *window, ARect part, jobject request, jmethodID destination) {
  AHardwareBuffer *buffer = nullptr;
  int fence = -1;
  ARect crop = {};
  uint32_t turn = 0;
  auto *w = (Window *)window;
  if (w->perform(w, LAST_BUFFER, &buffer, &fence, &crop, &turn)) return SOURCE_INVALID;
  if (fence >= 0) {
    pollfd p = {fence, POLLIN, 0};
    poll(&p, 1, 1000);
    close(fence);
  }
  if (!buffer) return NO_DATA;
  std::vector<uint32_t> picture;
  int width = 0, height = 0;
  const bool read = axe_pixels(buffer, crop, ANativeWindow_getBuffersDataSpace(window), false, picture, width, height);
  AHardwareBuffer_release(buffer);
  if (!read) return UNKNOWN;
  if (turn & 7) axe_turn(picture, width, height, turn);
  if (part.right <= part.left || part.bottom <= part.top) part = {0, 0, width, height};
  part = {std::max(part.left, 0), std::max(part.top, 0), std::min(part.right, width), std::min(part.bottom, height)};
  const int wide = part.right - part.left, high = part.bottom - part.top;
  if (wide <= 0 || high <= 0) return UNKNOWN;
  const jlong to = e->CallLongMethod(request, destination, wide, high);
  if (e->ExceptionCheck() || !to) return DESTINATION_INVALID;
  return axe_fill(axe_shared(to), &picture[(size_t)part.top * width + part.left], width, wide, high) ? SUCCESS : DESTINATION_INVALID;
}
}  // namespace

void axe_copies(JNIEnv *e) {
  jclass c = e->FindClass("android/graphics/HardwareRenderer");
  JNINativeMethod m = {"nCopySurfaceInto", "(Landroid/view/Surface;IIIILandroid/graphics/HardwareRenderer$CopyRequest;)V",
      (void *)+[](JNIEnv *e, jclass, jobject surface, jint l, jint t, jint r, jint b, jobject request) {
        jclass type = e->GetObjectClass(request);
        jmethodID destination = e->GetMethodID(type, "getDestinationBitmap", "(II)J"), done = e->GetMethodID(type, "onCopyFinished", "(I)V");
        ANativeWindow *window = ANativeWindow_fromSurface(e, surface);
        const int result = window ? copy(e, window, {l, t, r, b}, request, destination) : SOURCE_INVALID;
        if (window) ANativeWindow_release(window);
        if (!e->ExceptionCheck()) e->CallVoidMethod(request, done, result);
      }};
  if (c) e->RegisterNatives(c, &m, 1);
  e->ExceptionClear();
}
