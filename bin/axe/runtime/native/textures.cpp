// A TextureView shows what a decoder, a camera or a game draws into a texture.
// Android draws it with the graphics driver. Windows are drawn in software here,
// so this takes the finished buffer of the texture and gives its pixels to Java.
#include <android/bitmap.h>
#include <android/hardware_buffer.h>
#include <android/rect.h>
#include <atomic>
#include <cstring>
#include <dlfcn.h>
#include <jni.h>
#include <mutex>
#include <unistd.h>
#include <poll.h>
#include <vector>

// display.cpp
bool axe_pixels(AHardwareBuffer *b, ARect crop, int dataspace, bool opaque, std::vector<uint32_t> &out, int &width, int &height);

namespace {
struct Texture;  // ASurfaceTexture
struct Library {
  void *display = dlopen("libnativedisplay.so", RTLD_NOW), *hwui = dlopen("libhwui.so", RTLD_NOW), *yuv = dlopen("libyuv.so", RTLD_NOW);
#define F(library, name, symbol, ...) __VA_ARGS__ = (decltype(name))dlsym(library, symbol)
  F(display, from_java, "ASurfaceTexture_fromSurfaceTexture", Texture *(*from_java)(JNIEnv *, jobject));
  F(display, release, "ASurfaceTexture_release", void (*release)(Texture *));
  F(display, take, "_ZN7android37ASurfaceTexture_takeConsumerOwnershipEP15ASurfaceTexture", void (*take)(Texture *));
  F(display, give, "_ZN7android40ASurfaceTexture_releaseConsumerOwnershipEP15ASurfaceTexture", void (*give)(Texture *));
  F(display, next, "_ZN7android29ASurfaceTexture_dequeueBufferEP15ASurfaceTexturePiP19android_dataspace_tP16AHdrMetadataTypeP25android_cta861_3_metadataP26android_smpte2086_metadataPfPjPbPFibPPvSF_S2_SE_EPFiiSE_ESE_P5ARect",
    AHardwareBuffer *(*next)(Texture *, int *, int32_t *, int32_t *, float *, float *, float *, uint32_t *, bool *,
                             int (*)(bool, void **, void **, int *, void *), int (*)(int, void *), void *, ARect *));
  F(hwui, info, "ABitmap_getInfo", AndroidBitmapInfo (*info)(void *));
  F(hwui, pixels, "ABitmap_getPixels", void *(*pixels)(void *));
  F(hwui, changed, "ABitmap_notifyPixelsChanged", void (*changed)(void *));
  F(yuv, scale, "ARGBScale", int (*scale)(const uint8_t *, int, int, int, uint8_t *, int, int, int, int));
#undef F
  bool ready() const { return from_java && release && take && give && next && info && pixels && scale; }
};
Library &library() { static Library l; return l; }

int no_release_fence(bool, void **, void **, int *fence, void *) { *fence = -1; return 0; }
int wait_for(int fence, void *) {
  if (fence >= 0) {
    pollfd p = {fence, POLLIN, 0};
    poll(&p, 1, 1000);
  }
  return 0;
}

/// Counted by Android as a VirtualLightRefBase: a virtual destructor, then the count.
struct Layer {
  virtual ~Layer() { detach(); }
  std::atomic<int32_t> count{0};
  std::mutex lock;
  Texture *texture = nullptr;
  bool opaque = true;
  std::vector<uint32_t> picture;
  int width = 0, height = 0;

  void detach() {
    std::lock_guard g(lock);
    if (!texture) return;
    library().give(texture);
    library().release(texture);
    texture = nullptr;
  }
  void attach(Texture *t) {
    detach();
    std::lock_guard g(lock);
    texture = t;
    picture.clear();
    width = height = 0;
    if (t) library().take(t);
  }
  void update() {
    std::lock_guard g(lock);
    if (!texture) return;
    int slot = -1;
    int32_t space = 0, hdr = 0;
    float light[16] = {}, colors[16] = {}, matrix[16];
    uint32_t turn = 0;
    bool fresh = false;
    ARect crop = {};
    AHardwareBuffer *b = library().next(texture, &slot, &space, &hdr, light, colors, matrix, &turn, &fresh, no_release_fence, wait_for, nullptr, &crop);
    if (!b) return;
    if ((fresh || picture.empty()) && axe_pixels(b, crop, space, opaque, picture, width, height)) {
      if (turn & 7) rotate(turn);
    }
    AHardwareBuffer_release(b);
  }
  /// Mirrored first (1 left and right, 2 top and bottom), then a quarter to the right (4).
  void rotate(uint32_t turn) {
    std::vector<uint32_t> out(picture.size());
    const int w = turn & 4 ? height : width;
    for (int y = 0; y < height; y++)
      for (int x = 0; x < width; x++) {
        const int mx = turn & 1 ? width - 1 - x : x, my = turn & 2 ? height - 1 - y : y;
        out[turn & 4 ? (size_t)mx * w + (height - 1 - my) : (size_t)my * w + mx] = picture[(size_t)y * width + x];
      }
    if (turn & 4) std::swap(width, height);
    picture.swap(out);
  }
  bool copy(void *bitmap) {
    std::lock_guard g(lock);
    if (picture.empty() || !bitmap) return false;
    const AndroidBitmapInfo i = library().info(bitmap);
    auto *to = (uint8_t *)library().pixels(bitmap);
    if (!to || i.format != ANDROID_BITMAP_FORMAT_RGBA_8888 || !i.width || !i.height) return false;
    if ((int)i.width == width && (int)i.height == height)
      for (int y = 0; y < height; y++) memcpy(to + (size_t)y * i.stride, &picture[(size_t)y * width], (size_t)width * 4);
    else if (library().scale((const uint8_t *)picture.data(), width * 4, width, height, to, i.stride, i.width, i.height, 3)) return false;
    if (library().changed) library().changed(bitmap);
    return true;
  }
};
Layer *layer(jlong l) { return (Layer *)l; }
/// The object behind a Bitmap begins with the pointer to the shared bitmap.
void *shared(jlong bitmap) { return bitmap ? *(void **)bitmap : nullptr; }

void replace(JNIEnv *e, const char *name, std::initializer_list<JNINativeMethod> methods) {
  jclass c = e->FindClass(name);
  if (c) for (auto &m : methods) if (e->RegisterNatives(c, &m, 1)) e->ExceptionClear();
  e->ExceptionClear();
}
}  // namespace

void axe_textures(JNIEnv *e) {
  replace(e, "org/anyos/axe/Textures", {
      {"create", "()J", (void *)+[](JNIEnv *, jclass) -> jlong { return library().ready() ? (jlong) new Layer : 0; }},
      {"size", "(J)J", (void *)+[](JNIEnv *, jclass, jlong l) -> jlong {
        std::lock_guard g(layer(l)->lock);
        return layer(l)->picture.empty() ? 0 : (jlong)layer(l)->width << 32 | layer(l)->height; }}});
  replace(e, "android/graphics/TextureLayer", {
      {"nPrepare", "(JIIZ)Z", (void *)+[](JNIEnv *, jclass, jlong l, jint, jint, jboolean opaque) -> jboolean { layer(l)->opaque = opaque; return true; }},
      {"nSetLayerPaint", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong) {}},
      {"nSetTransform", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong) {}},
      {"nSetSurfaceTexture", "(JLandroid/graphics/SurfaceTexture;)V", (void *)+[](JNIEnv *e, jclass, jlong l, jobject t) {
        layer(l)->attach(library().from_java(e, t)); }},
      {"nUpdateSurfaceTexture", "(J)V", (void *)+[](JNIEnv *, jclass, jlong l) { layer(l)->update(); }}});
  // Only a TextureView has such layers, so nothing else loses these.
  replace(e, "android/graphics/HardwareRenderer", {
      {"nPushLayerUpdate", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong) {}},
      {"nCancelLayerUpdate", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong) {}},
      {"nBuildLayer", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong) {}},
      {"nDetachSurfaceTexture", "(JJ)V", (void *)+[](JNIEnv *, jclass, jlong, jlong l) { layer(l)->detach(); }},
      {"nCopyLayerInto", "(JJJ)Z", (void *)+[](JNIEnv *, jclass, jlong, jlong l, jlong b) -> jboolean { return layer(l)->copy(shared(b)); }}});
}
