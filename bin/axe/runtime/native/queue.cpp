#include "queue.h"
#include "display.h"
#include "host.h"
#include "images.h"
#include "layers.h"
#include "transactions.h"

#include <android/native_window_jni.h>
#include <dlfcn.h>
#include <media/NdkImageReader.h>
#include <string.h>

#include <algorithm>
#include <condition_variable>
#include <functional>
#include <mutex>
#include <vector>

namespace axe {
namespace {
std::vector<Queue *> orphans;  // To be destroyed without the mutex.
std::condition_variable received;
}

// BLASTBufferQueue: the consumer end of a window surface.
struct Queue {
  AImageReader *reader = nullptr;
  ANativeWindow *window = nullptr;
  AImage *current = nullptr;
  Layer *layer = nullptr;
  int width = 0, height = 0;
  bool fit, closed = false;
  bool busy = false;  // available() uses the reader.
  int64_t frames = 0;
  std::function<void()> wake;
  AHardwareBuffer *converted[2] = {};
};

// Video decoders and some games send other formats than RGBA. The reader
// refuses those, so they are converted while it picks them up.
struct Item {  // Start of android::BufferItem.
  AHardwareBuffer *buffer;
  void *fence, *fence_time[2];
  Rect crop;
  uint32_t transform, scaling;
  int64_t time;
  bool automatic;
  int32_t dataspace;
};
template <int step> void yuv_row(const uint8_t *y, const uint8_t *cb, const uint8_t *cr, uint32_t *out, int width, const int *k) {
  auto part = [](int v) { return (uint32_t)std::clamp(v >> 16, 0, 255); };
  for (int x = 0; x < width; x++) {
    int l = (y[x] - k[0]) * k[1] + 32768, b = cb[x / 2 * step] - 128, r = cr[x / 2 * step] - 128;
    out[x] = 0xff000000u | part(l + b * k[5]) << 16 | part(l - b * k[3] - r * k[4]) << 8 | part(l + r * k[2]);
  }
}
bool convert(const Item &item, uint32_t *out, size_t stride, int width, int height, const AHardwareBuffer_Desc &from, bool opaque) {
  AHardwareBuffer_Planes p = {};
  if (AHardwareBuffer_lockPlanes(item.buffer, AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN, -1, nullptr, &p)) return false;
  // Without a statement by the decoder: BT.709 for HD, BT.601 below, limited range.
  // The low numbers are names from before Android 7.
  int space = item.dataspace, standard = space == 0x104 ? 1 : space >= 0x101 && space <= 0x103 ? 2 : space >> 16 & 63;
  bool full = space == 0x101 || (space >> 27 & 7) == 1, hd = standard ? standard == 1 : height >= 720;
  float s = 65536 * (full ? 1 : 255 / 224.f);
  static const float weights[3][4] = {{1.402f, .3441f, .7141f, 1.772f}, {1.5748f, .1873f, .4681f, 1.8556f}, {1.4746f, .1646f, .5714f, 1.8814f}};
  const float *c = weights[standard == 6 || standard == 7 ? 2 : hd];
  const int k[] = {full ? 0 : 16, full ? 65536 : (int)(65536 * 255 / 219.f), (int)(c[0] * s), (int)(c[1] * s), (int)(c[2] * s), (int)(c[3] * s)};
  for (int y = 0; y < height; y++) {
    int sy = y + item.crop.t, sx = item.crop.l;
    uint32_t *d = out + (size_t)y * stride;
    auto line = [&](int n, int row) { return (const uint8_t *)p.planes[n].data + (size_t)row * p.planes[n].rowStride; };
    if (p.planeCount >= 3) {
      int step = p.planes[1].pixelStride;
      const uint8_t *cb = line(1, sy / 2) + sx / 2 * step, *cr = line(2, sy / 2) + sx / 2 * step;
      if (step == 1) yuv_row<1>(line(0, sy) + sx, cb, cr, d, width, k);
      else yuv_row<2>(line(0, sy) + sx, cb, cr, d, width, k);
    } else if (from.format == AHARDWAREBUFFER_FORMAT_R5G6B5_UNORM) {
      auto *q = (const uint16_t *)line(0, sy) + sx;
      for (int x = 0; x < width; x++) d[x] = 0xff000000u | (q[x] >> 11) * 255 / 31 | (q[x] >> 5 & 63) * 255 / 63 << 8 | (q[x] & 31) * 255 / 31 << 16;
    } else {
      auto *q = (const uint32_t *)line(0, sy) + sx;
      for (int x = 0; x < width; x++) d[x] = q[x] | (opaque ? 0xff000000u : 0);
    }
  }
  AHardwareBuffer_unlock(item.buffer, nullptr);
  return true;
}
bool convert(const Item &item, AHardwareBuffer *to, int width, int height, const AHardwareBuffer_Desc &from) {
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(to, &desc);
  uint32_t *out;
  if (AHardwareBuffer_lock(to, AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, -1, nullptr, (void **)&out)) return false;
  bool ok = convert(item, out, desc.stride, width, height, from, true);
  AHardwareBuffer_unlock(to, nullptr);
  return ok;
}
void show(Queue *q, Item item, const AHardwareBuffer_Desc &from) {
  Rect whole = {0, 0, (int)from.width, (int)from.height};
  item.crop = intersect(item.crop, whole);
  if (!item.crop.valid()) item.crop = whole;
  int width = item.crop.r - item.crop.l, height = item.crop.b - item.crop.t;
  AHardwareBuffer *shown;
  {
    std::lock_guard<std::mutex> g(mutex);
    shown = q->layer ? q->layer->buffer : nullptr;
  }
  AHardwareBuffer *&to = q->converted[q->converted[0] && q->converted[0] == shown];
  AHardwareBuffer_Desc desc = {};
  if (to) AHardwareBuffer_describe(to, &desc);
  if ((int)desc.width != width || (int)desc.height != height) {
    if (to) AHardwareBuffer_release(to);
    to = nullptr;
    desc = {(uint32_t)width, (uint32_t)height, 1, AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM,
            AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, 0, 0, 0};
    if (AHardwareBuffer_allocate(&desc, &to)) { to = nullptr; return; }
  }
  if (!convert(item, to, width, height, from)) return;
  std::lock_guard<std::mutex> g(mutex);
  q->frames++;
  if (!q->layer || q->closed) return;
  AHardwareBuffer_acquire(to);
  set_buffer(q->layer, to);
  invalidate();
}
thread_local Queue *receiving;
void receive(Queue *q, AImageReader *reader) {
  AImage *image = nullptr;
  receiving = q;
  media_status_t status = AImageReader_acquireLatestImage(reader, &image);
  receiving = nullptr;
  if (status != AMEDIA_OK || !image) return;
  AHardwareBuffer *b = nullptr;
  AImage_getHardwareBuffer(image, &b);
  AImage *old;
  {
    std::lock_guard<std::mutex> g(mutex);
    old = q->current;
    q->current = image;
    q->frames++;
    if (q->layer && b && !q->closed) {
      AHardwareBuffer_acquire(b);
      set_buffer(q->layer, b);
      invalidate();
    }
  }
  if (old) AImage_delete(old);
}
void available(void *context, AImageReader *reader) {
  auto *q = (Queue *)context;
  // The reader holds its lock while it closes and waits for this thread. From
  // then on nothing here may ask for that lock.
  {
    std::lock_guard<std::mutex> g(mutex);
    if (q->closed) return;
    q->busy = true;
  }
  receive(q, reader);
  std::lock_guard<std::mutex> g(mutex);
  q->busy = false;
  received.notify_all();
}
jlong q_create(JNIEnv *, jclass, jstring, jboolean fit) { auto *q = new Queue; q->fit = fit; return (jlong)q; }
void q_update(JNIEnv *, jclass, jlong p, jlong layer, jlong w, jlong h, jint) {
  auto *q = (Queue *)p;
  w = std::max<jlong>(w, 1);
  h = std::max<jlong>(h, 1);
  if (!q->reader) {
    AImageReader_newWithUsage(w, h, AIMAGE_FORMAT_RGBA_8888,
        AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, 3, &q->reader);
    if (!q->reader) return;
    AImageReader_getWindow(q->reader, &q->window);
    AImageReader_ImageListener listener = {q, available};
    AImageReader_setImageListener(q->reader, &listener);
  } else if (q->width != w || q->height != h) {
    ANativeWindow_setBuffersGeometry(q->window, w, h, 0);
  }
  q->width = w;
  q->height = h;
  std::lock_guard<std::mutex> g(mutex);
  if (q->layer != (Layer *)layer) {
    release(q->layer);
    q->layer = (Layer *)layer;
    retain(q->layer);
  }
  if (q->fit && q->layer) q->layer->dest = {0, 0, (int)w, (int)h};
}
jobject q_surface(JNIEnv *e, jclass, jlong p, jboolean) {
  auto *q = (Queue *)p;
  return q->window ? ANativeWindow_toSurface(e, q->window) : nullptr;
}
void q_destroy(JNIEnv *, jclass, jlong p) {
  auto *q = (Queue *)p;
  AImage *old;
  {
    std::unique_lock<std::mutex> g(mutex);
    q->closed = true;
    received.wait(g, [q] { return !q->busy; });
    old = q->current;
    q->current = nullptr;
    release(q->layer);
    q->layer = nullptr;
  }
  if (q->reader) {
    AImageReader_setImageListener(q->reader, nullptr);
    if (old) AImage_delete(old);
    AImageReader_delete(q->reader);
  }
  for (AHardwareBuffer *b : q->converted) if (b) AHardwareBuffer_release(b);
  delete q;
}
void orphan(Queue *q) { q->layer = nullptr; orphans.push_back(q); }
void destroy_orphans() {
  std::vector<Queue *> all;
  { std::lock_guard<std::mutex> g(mutex); all.swap(orphans); }
  for (Queue *q : all) q_destroy(nullptr, nullptr, (jlong)q);
}
jlong q_frame(JNIEnv *, jclass, jlong p) { return ((Queue *)p)->frames; }
jboolean q_same(JNIEnv *, jclass, jlong p, jlong l) { return ((Queue *)p)->layer == (Layer *)l; }
void q_merge(JNIEnv *e, jclass c, jlong, jlong t, jlong) { t_apply(e, c, t, false, false); }
jboolean q_sync(JNIEnv *e, jclass, jlong, jobject consumer, jboolean) {
  // Frames need no cross-process synchronization. Complete it at once.
  jclass tc = e->FindClass("android/view/SurfaceControl$Transaction");
  jobject t = e->NewObject(tc, e->GetMethodID(tc, "<init>", "()V"));
  jclass cc = e->FindClass("java/util/function/Consumer");
  e->CallVoidMethod(consumer, e->GetMethodID(cc, "accept", "(Ljava/lang/Object;)V"), t);
  return true;
}
jobject q_gather(JNIEnv *e, jclass, jlong, jlong) {
  jclass tc = e->FindClass("android/view/SurfaceControl$Transaction");
  return e->NewObject(tc, e->GetMethodID(tc, "<init>", "()V"));
}

// Moves the native reference of a new Surface object to the caller.
jlong surface_from_queue(JNIEnv *e, jclass c, jlong current, jlong p) {
  jobject s = q_surface(e, c, p, false);
  if (!s) return 0;
  jfieldID field = e->GetFieldID(c, "mNativeObject", "J");
  jlong native = e->GetLongField(s, field);
  if (native != current) e->SetLongField(s, field, 0);
  e->CallVoidMethod(s, e->GetMethodID(c, "release", "()V"));
  e->DeleteLocalRef(s);
  return native;
}

jlong surface_from_layer(JNIEnv *e, jclass c, jlong current, jlong layer) {
  auto *l = (Layer *)layer;
  if (!l) return 0;
  Queue *q;
  { std::lock_guard<std::mutex> g(mutex); q = l->own; }
  if (!q) {
    q = (Queue *)q_create(e, c, nullptr, false);
    q_update(e, c, (jlong)q, 0, l->width, l->height, 0);
    std::lock_guard<std::mutex> g(mutex);
    q->layer = l;  // Not counted: the layer owns the queue.
    l->own = q;
  }
  return surface_from_queue(e, c, current, (jlong)q);
}
jlong surface_of_layer(JNIEnv *e, jclass c, jlong layer) { return surface_from_layer(e, c, 0, layer); }

jlong session_create(JNIEnv *, jclass) { return 1; }

void bind_queues(JNIEnv *e) {
  bind(e, "android/view/Surface", {
      {"nativeGetFromBlastBufferQueue", "(JJ)J", (void *)surface_from_queue},
      {"nativeGetFromSurfaceControl", "(JJ)J", (void *)surface_from_layer},
      {"nativeCreateFromSurfaceControl", "(J)J", (void *)surface_of_layer}});
  bind(e, "android/view/SurfaceSession", {{"nativeCreate", "()J", (void *)session_create}});
  bind(e, "android/graphics/BLASTBufferQueue", {
      {"nativeCreate", "(Ljava/lang/String;Z)J", (void *)q_create},
      {"nativeGetSurface", "(JZ)Landroid/view/Surface;", (void *)q_surface},
      {"nativeDestroy", "(J)V", (void *)q_destroy},
      {"nativeSyncNextTransaction", "(JLjava/util/function/Consumer;Z)Z", (void *)q_sync},
      {"nativeUpdate", "(JJJJI)V", (void *)q_update},
      {"nativeMergeWithNextTransaction", "(JJJ)V", (void *)q_merge},
      {"nativeGetLastAcquiredFrameNum", "(J)J", (void *)q_frame},
      {"nativeIsSameSurfaceControl", "(JJ)Z", (void *)q_same},
      {"nativeGatherPendingTransactions", "(JJ)Landroid/view/SurfaceControl$Transaction;", (void *)q_gather}});
}
}  // namespace axe

using namespace axe;

bool axe_pixels(AHardwareBuffer *b, ARect crop, int dataspace, bool opaque, std::vector<uint32_t> &out, int &width, int &height) {
  AHardwareBuffer_Desc from;
  AHardwareBuffer_describe(b, &from);
  Item item = {};
  item.buffer = b;
  item.dataspace = dataspace;
  Rect whole = {0, 0, (int)from.width, (int)from.height};
  item.crop = intersect({crop.left, crop.top, crop.right, crop.bottom}, whole);
  if (!item.crop.valid()) item.crop = whole;
  width = item.crop.r - item.crop.l;
  height = item.crop.b - item.crop.t;
  out.resize((size_t)width * height);
  // RGBX has no transparency, its last byte means nothing.
  return convert(item, out.data(), width, width, height, from, opaque || from.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM);
}
// The reader calls this for each frame of a window surface.
#define EXPORTED extern "C" __attribute__((visibility("default")))
EXPORTED int axe_acquire(void *consumer, void *frame, int64_t when, bool wait) __asm__("_ZN7android18BufferItemConsumer13acquireBufferEPNS_10BufferItemElb");
int axe_acquire(void *consumer, void *frame, int64_t when, bool wait) {
  static const auto acquire = (int (*)(void *, void *, int64_t, bool))dlsym(RTLD_NEXT, "_ZN7android18BufferItemConsumer13acquireBufferEPNS_10BufferItemElb");
  static const auto release = (int (*)(void *, const void *, const void *))dlsym(RTLD_NEXT, "_ZN7android18BufferItemConsumer13releaseBufferERKNS_10BufferItemERKNS_2spINS_5FenceEEE");
  static const void *no_fence = dlsym(RTLD_DEFAULT, "_ZN7android5Fence8NO_FENCE" "E");
  Queue *q = receiving;
  int error = acquire(consumer, frame, when, wait);
  if (error || !q || !release || !no_fence) return error;
  const Item &item = *(const Item *)frame;
  if (!item.buffer) return error;
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(item.buffer, &desc);
  if (desc.format == AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM) return error;
  show(q, item, desc);
  release(consumer, frame, no_fence);
  return 2;  // No buffer available: nothing is left for the reader.
}
