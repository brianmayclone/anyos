// AXE has no AudioFlinger or Android media playback service. Report an
// unavailable player to the caller synchronously, before it creates a native
// handle or blocks its GL thread in the platform service lookup.
#include <jni.h>

static void unavailable(JNIEnv *env, jobject player, jobject weak,
                        jobject attribution, jint session) {
  jclass error =
      (*env)->FindClass(env, "java/lang/UnsupportedOperationException");
  if (error)
    (*env)->ThrowNew(env, error, "AXE media playback unavailable");
}

// Android 14 creates its TimeProvider before native_setup. Its initial
// position query must report that there is no prepared media source.
static jint position(JNIEnv *env, jobject player) {
  jclass error = (*env)->FindClass(env, "java/lang/IllegalStateException");
  if (error)
    (*env)->ThrowNew(env, error, "MediaPlayer has no data source");
  return -1;
}

// A failed constructor still has a Java finalizer. It owns no native handle.
static void finish(JNIEnv *env, jobject player) {}

JNIEXPORT void JNICALL
Java_android_media_MediaPlayer_native_1init(JNIEnv *env, jclass type) {
  JNINativeMethod methods[] = {
      {"native_setup", "(Ljava/lang/Object;Landroid/os/Parcel;I)V",
       unavailable},
      {"native_finalize", "()V", finish},
      {"getCurrentPosition", "()I", position},
  };
  if ((*env)->RegisterNatives(env, type, methods,
                              sizeof methods / sizeof methods[0]) != JNI_OK &&
      !(*env)->ExceptionCheck(env)) {
    jclass error = (*env)->FindClass(env, "java/lang/UnsatisfiedLinkError");
    if (error)
      (*env)->ThrowNew(env, error, "AXE media JNI incompatible with framework");
  }
}
