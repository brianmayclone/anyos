// Decoders make the rows of a picture longer than the video is wide. Apps that
// draw such a buffer themselves show the rest as a green stripe at the side.
// They get a view of the same memory that is as wide as the video.
#include "decoded.h"

#include <android/hardware_buffer.h>
#include <android/hardware_buffer_jni.h>
#include <android/log.h>
#include <dlfcn.h>
#include <string.h>

#include <mutex>

namespace {
enum { YV12 = 0x32315659, ANY_420 = 35, PADDING = 128, VIEWS = 16 };

// Functions of Android for its own parts, in libnativewindow.so.
struct native_handle;
const native_handle *(*handle_of)(const AHardwareBuffer *);
int (*from_handle)(const AHardwareBuffer_Desc *, const native_handle *, int32_t method, AHardwareBuffer **);
enum { CLONE = 3 };

jobject (*original)(JNIEnv *, jobject);
jmethodID get_width;

// An app recognizes a buffer by its number, so the same one gets the same view.
struct View {
  uint64_t of = 0;
  uint32_t width = 0;
  AHardwareBuffer *buffer = nullptr;
};
std::mutex lock;
View views[VIEWS];
unsigned next;

AHardwareBuffer *view(AHardwareBuffer *whole, AHardwareBuffer_Desc desc, uint32_t width) {
  uint64_t id = 0;
  if (AHardwareBuffer_getId(whole, &id)) return nullptr;
  std::lock_guard g(lock);
  for (auto &v : views) if (v.buffer && v.of == id && v.width == width) return v.buffer;
  desc.width = width;
  AHardwareBuffer *made = nullptr;
  if (from_handle(&desc, handle_of(whole), CLONE, &made)) return nullptr;
  View &v = views[next++ % VIEWS];
  if (v.buffer) AHardwareBuffer_release(v.buffer);
  v = {id, width, made};
  return made;
}

jobject hardware_buffer(JNIEnv *e, jobject image) {
  jobject whole = original(e, image);
  if (!whole || e->ExceptionCheck()) return whole;
  AHardwareBuffer *b = AHardwareBuffer_fromHardwareBuffer(e, whole);
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(b, &desc);
  if (desc.format != YV12 && desc.format != ANY_420) return whole;
  const jint width = e->CallIntMethod(image, get_width);  // Of the visible part.
  if (e->ExceptionCheck()) { e->ExceptionClear(); return whole; }
  if (width <= 0 || (uint32_t)width >= desc.width || desc.width - width >= PADDING) return whole;
  AHardwareBuffer *visible = view(b, desc, width);
  jobject result = visible ? AHardwareBuffer_toHardwareBuffer(e, visible) : nullptr;
  if (!result) { e->ExceptionClear(); return whole; }
  e->DeleteLocalRef(whole);
  return result;
}
}  // namespace

void axe_decoded(JNIEnv *e) {
  // Its first use loads the library with the function.
  jclass reader = e->FindClass("android/media/ImageReader");
  if (reader) e->GetStaticMethodID(reader, "newInstance", "(IIII)Landroid/media/ImageReader;");
  jclass c = e->FindClass("android/media/ImageReader$SurfaceImage");
  const char *name = "nativeGetHardwareBuffer", *signature = "()Landroid/hardware/HardwareBuffer;";
  jmethodID m = c ? e->GetMethodID(c, name, signature) : nullptr;
  get_width = c ? e->GetMethodID(c, "getWidth", "()I") : nullptr;
  handle_of = (decltype(handle_of))dlsym(RTLD_DEFAULT, "AHardwareBuffer_getNativeHandle");
  from_handle = (decltype(from_handle))dlsym(RTLD_DEFAULT, "AHardwareBuffer_createFromHandle");
  // The runtime keeps the address of a native method behind four numbers.
  void *now = m && !((uintptr_t)m & 1) ? ((void **)m)[2] : nullptr;
  Dl_info info;
  JNINativeMethod mine = {name, signature, (void *)hardware_buffer};
  if (now && get_width && handle_of && from_handle && dladdr(now, &info) && info.dli_fname && strstr(info.dli_fname, "libmedia_jni")) {
    original = (decltype(original))now;
    if (!e->RegisterNatives(c, &mine, 1)) return;
  }
  e->ExceptionClear();
  __android_log_print(ANDROID_LOG_WARN, "AXE", "cannot replace ImageReader.%s", name);
}
