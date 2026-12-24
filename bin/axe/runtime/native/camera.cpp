// Pictures of the camera. The desktop sends them after the user has agreed.
// Here they get the size and format an app has asked for.
#include "camera.h"
#include "protocol.h"
#include "stream.h"

#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstring>
#include <dlfcn.h>
#include <jni.h>
#include <mutex>
#include <vector>

namespace {
constexpr int MAX_EDGE = 8192;
enum { RGBA = 1, BLOB = 0x21, YUV = 0x23, YV12 = 0x32315659 };
enum { WAITING, REFUSED = -1, ENDED = -2, NONE = -3 };

std::mutex arrival;  // Protects what has arrived and is not converted yet.
std::condition_variable arrived;
struct { std::vector<uint8_t> data; int format, width, height; } latest;
jlong number;
int state = NONE;

/// A picture with a plane for the brightness and two for the colours.
struct Picture {
  std::vector<uint8_t> data;
  int width = 0, height = 0;
  void size(int w, int h) {
    width = w; height = h;
    data.resize((size_t)w * h + 2 * (size_t)((w + 1) / 2) * ((h + 1) / 2));
  }
  int half() const { return (width + 1) / 2; }
  uint8_t *y() { return data.data(); }
  uint8_t *u() { return y() + (size_t)width * height; }
  uint8_t *v() { return u() + (size_t)half() * ((height + 1) / 2); }
};
std::mutex use;  // Protects the picture that the app gets.
Picture current;

template <class F> F yuv(const char *name) {
  static void *library = dlopen("libyuv.so", RTLD_NOW);
  return library ? (F)dlsym(library, name) : nullptr;
}
using Planes = int (*)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int);
using Colors = int (*)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int, uint8_t *, int, int, int);

bool decode(const std::vector<uint8_t> &data, int format, int w, int h, Picture &out) {
  if (w < 2 || h < 2 || w > MAX_EDGE || h > MAX_EDGE) return false;
  if (format == 2) {
    static auto convert = yuv<int (*)(const uint8_t *, int, uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int)>("YUY2ToI420");
    if (!convert || w % 2 || data.size() < (size_t)w * h * 2) return false;
    out.size(w, h);
    return !convert(data.data(), w * 2, out.y(), w, out.u(), out.half(), out.v(), out.half(), w, h);
  }
  static auto measure = yuv<int (*)(const uint8_t *, size_t, int *, int *)>("MJPGSize");
  static auto convert = yuv<int (*)(const uint8_t *, size_t, uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int, int, int)>("MJPGToI420");
  int real_w = 0, real_h = 0;
  if (!measure || !convert || measure(data.data(), data.size(), &real_w, &real_h) || real_w != w || real_h != h) return false;
  out.size(w, h);
  return !convert(data.data(), data.size(), out.y(), w, out.u(), out.half(), out.v(), out.half(), w, h, w, h);
}

/// The middle of the current picture in another size. Nothing is distorted.
bool scaled(int w, int h, Picture &out) {
  static auto scale = yuv<int (*)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int, int, int,
                                  uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int, int)>("I420Scale");
  Picture &in = current;
  if (!scale || !in.width || w < 1 || h < 1 || w > MAX_EDGE || h > MAX_EDGE) return false;
  const int cw = std::max<int>(2, std::min<int64_t>(in.width, (int64_t)in.height * w / h) & ~1);
  const int ch = std::max<int>(2, std::min<int64_t>(in.height, (int64_t)in.width * h / w) & ~1);
  const int x = (in.width - cw) / 2 & ~1, y = (in.height - ch) / 2 & ~1;
  const size_t color = (size_t)(y / 2) * in.half() + x / 2;
  out.size(w, h);
  return !scale(in.y() + (size_t)y * in.width + x, in.width, in.u() + color, in.half(), in.v() + color, in.half(), cw, ch,
                out.y(), w, out.u(), out.half(), out.v(), out.half(), w, h, 3);
}

/// NV21, or YV12 with rows of the given length.
bool store(Picture &p, uint8_t *to, int stride, int height, bool planes) {
  uint8_t *color = to + (size_t)stride * height;
  if (planes) {
    static auto copy = yuv<int (*)(const uint8_t *, int, const uint8_t *, int, const uint8_t *, int,
                                   uint8_t *, int, uint8_t *, int, uint8_t *, int, int, int)>("I420Copy");
    const int half = (stride / 2 + 15) & ~15;
    return copy && !copy(p.y(), p.width, p.u(), p.half(), p.v(), p.half(), to, stride,
                         color + (size_t)half * ((height + 1) / 2), half, color, half, p.width, p.height);
  }
  static auto weave = yuv<Planes>("I420ToNV21");
  return weave && !weave(p.y(), p.width, p.u(), p.half(), p.v(), p.half(), to, stride, color, stride, p.width, p.height);
}

void want(JNIEnv *, jclass, jboolean on) {
  {
    std::lock_guard g(arrival);
    state = on ? WAITING : NONE;
    latest.data.clear();
  }
  axe_send(AXE_CAMERA, on ? "1" : "0");
}

/// Wait for a picture after the given one. 0: none yet, below 0: no more.
jlong next(JNIEnv *, jclass, jlong after, jint ms) {
  static std::vector<uint8_t> data;
  std::lock_guard one(use);
  int format, w, h;
  jlong got;
  {
    std::unique_lock g(arrival);
    arrived.wait_for(g, std::chrono::milliseconds(ms), [&] { return state < 0 || (number > after && !latest.data.empty()); });
    if (state < 0) return state;
    if (number <= after || latest.data.empty()) return 0;
    data.swap(latest.data);
    latest.data.clear();
    format = latest.format; w = latest.width; h = latest.height;
    got = number;
  }
  static Picture fresh;
  if (!decode(data, format, w, h, fresh)) return 0;  // A damaged picture is left out.
  std::swap(current, fresh);
  return got;
}

jbyteArray bytes(JNIEnv *e, jclass, jint w, jint h, jboolean planes) {
  std::lock_guard g(use);
  Picture p;
  if (w % 2 || h % 2 || !scaled(w, h, p)) return nullptr;
  const int stride = planes ? (w + 15) & ~15 : w, half = (stride / 2 + 15) & ~15;
  std::vector<uint8_t> out((size_t)stride * h + (planes ? (size_t)half * h : (size_t)w * h / 2));
  if (!store(p, out.data(), stride, h, planes)) return nullptr;
  jbyteArray a = e->NewByteArray(out.size());
  if (a) e->SetByteArrayRegion(a, 0, out.size(), (const jbyte *)out.data());
  return a;
}

jlong window_open(JNIEnv *e, jclass, jobject surface) {
  ANativeWindow *w = surface ? ANativeWindow_fromSurface(e, surface) : nullptr;
  // An app that keeps all pictures must not stop the camera.
  static auto patience = (int (*)(ANativeWindow *, int64_t))dlsym(RTLD_DEFAULT, "ANativeWindow_setDequeueTimeout");
  if (w && patience) patience(w, 50'000'000);
  return (jlong)w;
}
void window_close(JNIEnv *, jclass, jlong w) {
  if (!w) return;
  ANativeWindow_setBuffersGeometry((ANativeWindow *)w, 0, 0, 0);  // The next user sees the size of the app again.
  ANativeWindow_release((ANativeWindow *)w);
}
jint window_format(JNIEnv *, jclass, jlong w) { return ANativeWindow_getFormat((ANativeWindow *)w); }
jlong window_size(JNIEnv *, jclass, jlong w) {
  return (jlong)ANativeWindow_getWidth((ANativeWindow *)w) << 32 | (uint32_t)ANativeWindow_getHeight((ANativeWindow *)w);
}

bool begin(ANativeWindow *window, int w, int h, int format, jlong time, ANativeWindow_Buffer &b) {
  static auto stamp = (int (*)(ANativeWindow *, int64_t))dlsym(RTLD_DEFAULT, "ANativeWindow_setBuffersTimestamp");
  if (!window || ANativeWindow_setBuffersGeometry(window, w, h, format)) return false;
  if (stamp) stamp(window, time);
  if (ANativeWindow_lock(window, &b, nullptr)) return false;
  if (b.width == w && b.height == h && b.format == format) return true;
  ANativeWindow_unlockAndPost(window);
  return false;
}
jboolean paint(JNIEnv *, jclass, jlong window, jint w, jint h, jint format, jlong time) {
  std::lock_guard g(use);
  static Picture p;
  ANativeWindow_Buffer b;
  if (format != YUV && format != YV12) format = RGBA;
  if (!scaled(w, h, p) || !begin((ANativeWindow *)window, w, h, format, time, b)) return false;
  bool ok;
  if (format == RGBA) {
    static auto convert = yuv<Colors>("I420ToABGR");
    ok = convert && !convert(p.y(), w, p.u(), p.half(), p.v(), p.half(), (uint8_t *)b.bits, b.stride * 4, w, h);
  } else {
    ok = store(p, (uint8_t *)b.bits, b.stride, h, format == YV12);
  }
  return !ANativeWindow_unlockAndPost((ANativeWindow *)window) && ok;
}
/// A finished JPEG file. Its length stands at the end of the buffer.
jboolean photo(JNIEnv *e, jclass, jlong window, jbyteArray file, jint room, jlong time) {
  struct { uint16_t id; uint32_t size; } end = {0xff, (uint32_t)e->GetArrayLength(file)};
  ANativeWindow_Buffer b;
  if (room < 0 || (size_t)room < end.size + sizeof end || !begin((ANativeWindow *)window, room, 1, BLOB, time, b)) return false;
  e->GetByteArrayRegion(file, 0, end.size, (jbyte *)b.bits);
  memcpy((char *)b.bits + room - sizeof end, &end, sizeof end);
  return !ANativeWindow_unlockAndPost((ANativeWindow *)window);
}

// A recorder cannot take pictures from the older interface itself. It gets a
// surface instead, and OldCamera draws into it while it runs.
std::atomic<bool> recording;
template <class... A> int recorder(const char *name, void *self, A... a) {
  auto real = (int (*)(void *, A...))dlsym(RTLD_NEXT, name);
  return real ? real(self, a...) : -38;
}

// The older interface for cameras asks native code. It is answered in Java.
jclass legacy;
template <class... A> void tell(JNIEnv *e, const char *name, const char *signature, A... a) {
  if (jmethodID m = e->GetStaticMethodID(legacy, name, signature)) e->CallStaticVoidMethod(legacy, m, a...);
}
template <class... A> jint ask(JNIEnv *e, const char *name, const char *signature, A... a) {
  jmethodID m = e->GetStaticMethodID(legacy, name, signature);
  return m ? e->CallStaticIntMethod(legacy, m, a...) : 0;
}
template <class... A> jobject get(JNIEnv *e, const char *name, const char *signature, A... a) {
  jmethodID m = e->GetStaticMethodID(legacy, name, signature);
  return m ? e->CallStaticObjectMethod(legacy, m, a...) : nullptr;
}
#define O "Ljava/lang/Object;"
}  // namespace

#define RECORDER(name, symbol, ...) \
  extern "C" __attribute__((visibility("default"))) int name(__VA_ARGS__) __asm__("_ZN7android13MediaRecorder" symbol); \
  int name(__VA_ARGS__)
RECORDER(recorder_source, "14setVideoSourceEi", void *self, int source) {
  return recorder("_ZN7android13MediaRecorder14setVideoSourceEi", self, 2);  // A surface instead of the camera.
}
RECORDER(recorder_start, "5startEv", void *self) {
  int result = recorder("_ZN7android13MediaRecorder5startEv", self);
  if (!result) recording = true;
  return result;
}
RECORDER(recorder_stop, "4stopEv", void *self) {
  recording = false;
  return recorder("_ZN7android13MediaRecorder4stopEv", self);
}
RECORDER(recorder_reset, "5resetEv", void *self) {
  recording = false;
  return recorder("_ZN7android13MediaRecorder5resetEv", self);
}

void axe_picture(std::vector<uint8_t> &&data, int format, int w, int h) {
  std::lock_guard g(arrival);
  if (state != WAITING) return;
  if (!format) state = w == 0 ? REFUSED : w == 1 ? ENDED : NONE;
  else {
    latest = {std::move(data), format, w, h};
    number++;
  }
  arrived.notify_all();
}

void axe_camera(JNIEnv *e) {
  jclass c = e->FindClass("org/anyos/axe/Pictures");
  if (!c) return;
  const JNINativeMethod methods[] = {
      {"want", "(Z)V", (void *)want}, {"next", "(JI)J", (void *)next}, {"bytes", "(IIZ)[B", (void *)bytes},
      {"open", "(Landroid/view/Surface;)J", (void *)window_open}, {"close", "(J)V", (void *)window_close},
      {"format", "(J)I", (void *)window_format}, {"size", "(J)J", (void *)window_size},
      {"paint", "(JIIIJ)Z", (void *)paint}, {"photo", "(J[BIJ)Z", (void *)photo},
      {"recording", "()Z", (void *)+[](JNIEnv *, jclass) -> jboolean { return recording; }},
      {"replaceRecorder", "(Ljava/lang/Class;)V", (void *)+[](JNIEnv *e, jclass, jclass media) {
        const JNINativeMethod record = {"setCamera", "(Landroid/hardware/Camera;)V", (void *)+[](JNIEnv *e, jobject self, jobject camera) {
          tell(e, "record", "(" O O ")V", camera, self); }};
        if (e->RegisterNatives(media, &record, 1)) e->ExceptionClear();
      }},
      {"replace", "()V", (void *)+[](JNIEnv *e, jclass) {
        legacy = (jclass)e->NewGlobalRef(e->FindClass("org/anyos/axe/OldCamera"));
        jclass camera = e->FindClass("android/hardware/Camera");
        const JNINativeMethod old[] = {
            {"getNumberOfCameras", "()I", (void *)+[](JNIEnv *e, jclass) { return ask(e, "count", "()I"); }},
            {"_getCameraInfo", "(IZLandroid/hardware/Camera$CameraInfo;)V", (void *)+[](JNIEnv *e, jclass, jint id, jboolean, jobject info) {
              tell(e, "info", "(I" O ")V", id, info); }},
            {"native_setup", "(" O "ILjava/lang/String;ZZ)I", (void *)+[](JNIEnv *e, jobject self, jobject weak, jint id, jstring, jboolean, jboolean) {
              return ask(e, "setup", "(" O O "I)I", self, weak, id); }},
            {"native_release", "()V", (void *)+[](JNIEnv *e, jobject self) { tell(e, "release", "(" O ")V", self); }},
            {"setPreviewSurface", "(Landroid/view/Surface;)V", (void *)+[](JNIEnv *e, jobject self, jobject s) { tell(e, "surface", "(" O O ")V", self, s); }},
            {"setPreviewTexture", "(Landroid/graphics/SurfaceTexture;)V", (void *)+[](JNIEnv *e, jobject self, jobject s) { tell(e, "surface", "(" O O ")V", self, s); }},
            {"setPreviewCallbackSurface", "(Landroid/view/Surface;)V", (void *)+[](JNIEnv *, jobject, jobject) {}},
            {"startPreview", "()V", (void *)+[](JNIEnv *e, jobject self) { tell(e, "preview", "(" O "Z)V", self, true); }},
            {"_stopPreview", "()V", (void *)+[](JNIEnv *e, jobject self) { tell(e, "preview", "(" O "Z)V", self, false); }},
            {"previewEnabled", "()Z", (void *)+[](JNIEnv *e, jobject self) -> jboolean { return ask(e, "previewing", "(" O ")I", self); }},
            {"setHasPreviewCallback", "(ZZ)V", (void *)+[](JNIEnv *e, jobject self, jboolean on, jboolean own) { tell(e, "callback", "(" O "ZZ)V", self, on, own); }},
            {"_addCallbackBuffer", "([BI)V", (void *)+[](JNIEnv *e, jobject self, jbyteArray b, jint type) { tell(e, "buffer", "(" O "[BI)V", self, b, type); }},
            {"native_autoFocus", "()V", (void *)+[](JNIEnv *e, jobject self) { tell(e, "focus", "(" O ")V", self); }},
            {"native_cancelAutoFocus", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"native_takePicture", "(I)V", (void *)+[](JNIEnv *e, jobject self, jint what) { tell(e, "picture", "(" O "I)V", self, what); }},
            {"native_setParameters", "(Ljava/lang/String;)V", (void *)+[](JNIEnv *e, jobject self, jstring p) { tell(e, "set", "(" O "Ljava/lang/String;)V", self, p); }},
            {"native_getParameters", "()Ljava/lang/String;", (void *)+[](JNIEnv *e, jobject self) { return (jstring)get(e, "parameters", "(" O ")Ljava/lang/String;", self); }},
            // The picture is upright already. An app that turns it expects a sensor built in sideways.
            {"setDisplayOrientation", "(I)V", (void *)+[](JNIEnv *, jobject, jint) {}},
            {"_enableShutterSound", "(Z)Z", (void *)+[](JNIEnv *, jobject, jboolean) -> jboolean { return true; }},
            {"enableFocusMoveCallback", "(I)V", (void *)+[](JNIEnv *, jobject, jint) {}},
            {"_startFaceDetection", "(I)V", (void *)+[](JNIEnv *, jobject, jint) {}},
            {"_stopFaceDetection", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"startSmoothZoom", "(I)V", (void *)+[](JNIEnv *, jobject, jint) {}},
            {"stopSmoothZoom", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"lock", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"unlock", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"reconnect", "()V", (void *)+[](JNIEnv *, jobject) {}},
            {"setAudioRestriction", "(I)V", (void *)+[](JNIEnv *, jobject, jint) {}},
            {"getAudioRestriction", "()I", (void *)+[](JNIEnv *, jobject) { return 0; }}};
        for (auto &m : old) if (e->RegisterNatives(camera, &m, 1)) e->ExceptionClear();
      }}};
  if (e->RegisterNatives(c, methods, sizeof methods / sizeof *methods)) e->ExceptionClear();
}
