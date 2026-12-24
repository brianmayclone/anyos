// Windows draw in software. Images that only a graphics processor could draw
// become ordinary ones, or an app would end when it shows one of them.
#include "images.h"

#include <dlfcn.h>
#include <jni.h>
#include <string.h>

#include <android/log.h>

namespace {
enum { ORDINARY = 5, HARDWARE = 7 };           // Bitmap.Config.nativeInt
enum { DEFAULT = 0, SOFTWARE = 1, GRAPHICS = 3 };  // ImageDecoder.ALLOCATOR_*

using J = JNIEnv *;
using C = jclass;
using O = jobject;
using L = jlong;
using I = jint;
using Z = jboolean;

O (*asset)(J, C, L, O, O, L, L);
O (*array)(J, C, O, I, I, O, L, L);
O (*file)(J, C, O, O, O, L, L);
O (*stream)(J, C, O, O, O, O, L, L);
O (*region)(J, C, L, I, I, I, I, O, L, L);
O (*copy)(J, C, L, I, Z);
O (*decode)(J, C, L, O, Z, I, I, O, Z, I, Z, Z, Z, L, Z);

jfieldID wanted;
jobject hardware, ordinary;

O plain(J e, O options) {
  if (!options) return options;
  O config = e->GetObjectField(options, wanted);
  if (config && e->IsSameObject(config, hardware)) e->SetObjectField(options, wanted, ordinary);
  if (config) e->DeleteLocalRef(config);
  return options;
}
O my_asset(J e, C c, L a, O r, O o, L b, L s) { return asset(e, c, a, r, plain(e, o), b, s); }
O my_array(J e, C c, O a, I i, I n, O o, L b, L s) { return array(e, c, a, i, n, plain(e, o), b, s); }
O my_file(J e, C c, O f, O r, O o, L b, L s) { return file(e, c, f, r, plain(e, o), b, s); }
O my_stream(J e, C c, O i, O t, O r, O o, L b, L s) { return stream(e, c, i, t, r, plain(e, o), b, s); }
O my_region(J e, C c, L d, I x, I y, I w, I h, O o, L b, L s) { return region(e, c, d, x, y, w, h, plain(e, o), b, s); }
O my_copy(J e, C c, L b, I config, Z writable) { return copy(e, c, b, config == HARDWARE ? ORDINARY : config, writable); }
O my_decode(J e, C c, L p, O d, Z post, I w, I h, O r, Z writable, I where, Z u, Z m, Z a, L s, Z x) {
  return decode(e, c, p, d, post, w, h, r, writable, where == DEFAULT || where == GRAPHICS ? SOFTWARE : where, u, m, a, s, x);
}

template <class F> void replace(J e, const char *type, const char *name, const char *signature, F &old, F mine) {
  jclass c = e->FindClass(type);
  jmethodID m = c ? e->GetStaticMethodID(c, name, signature) : nullptr;
  Dl_info info;
  // The runtime keeps the address of a native method behind four numbers.
  void *now = m && !((uintptr_t)m & 1) ? ((void **)m)[2] : nullptr;
  JNINativeMethod n = {name, signature, (void *)mine};
  if (now && dladdr(now, &info) && info.dli_fname && strstr(info.dli_fname, "libhwui")) {
    old = (F)now;
    if (!e->RegisterNatives(c, &n, 1)) return;
  }
  e->ExceptionClear();
  __android_log_print(ANDROID_LOG_WARN, "AXE", "cannot replace %s.%s", type, name);
}
}  // namespace

void axe_images(JNIEnv *e) {
#define OPTIONS "Landroid/graphics/BitmapFactory$Options;"
#define RECT "Landroid/graphics/Rect;"
#define RESULT "JJ)Landroid/graphics/Bitmap;"
  jclass options = e->FindClass("android/graphics/BitmapFactory$Options"), config = e->FindClass("android/graphics/Bitmap$Config");
  const char *type = "Landroid/graphics/Bitmap$Config;";
  wanted = e->GetFieldID(options, "inPreferredConfig", type);
  hardware = e->NewGlobalRef(e->GetStaticObjectField(config, e->GetStaticFieldID(config, "HARDWARE", type)));
  ordinary = e->NewGlobalRef(e->GetStaticObjectField(config, e->GetStaticFieldID(config, "ARGB_8888", type)));
  const char *factory = "android/graphics/BitmapFactory";
  replace(e, factory, "nativeDecodeAsset", "(J" RECT OPTIONS RESULT, asset, my_asset);
  replace(e, factory, "nativeDecodeByteArray", "([BII" OPTIONS RESULT, array, my_array);
  replace(e, factory, "nativeDecodeFileDescriptor", "(Ljava/io/FileDescriptor;" RECT OPTIONS RESULT, file, my_file);
  replace(e, factory, "nativeDecodeStream", "(Ljava/io/InputStream;[B" RECT OPTIONS RESULT, stream, my_stream);
  replace(e, "android/graphics/BitmapRegionDecoder", "nativeDecodeRegion", "(JIIII" OPTIONS RESULT, region, my_region);
  replace(e, "android/graphics/Bitmap", "nativeCopy", "(JIZ)Landroid/graphics/Bitmap;", copy, my_copy);
  replace(e, "android/graphics/ImageDecoder", "nDecodeBitmap",
          "(JLandroid/graphics/ImageDecoder;ZII" RECT "ZIZZZJZ)Landroid/graphics/Bitmap;", decode, my_decode);
}
