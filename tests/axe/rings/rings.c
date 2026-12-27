// tests/graphics/many_threads.c as part of an app. Its lines go to the log:
// "MANY THREADS PASS" is the last one of a good run.
#include <android/log.h>
#include <jni.h>
#include <stdio.h>

#define VK_USE_PLATFORM_ANDROID_KHR
#define vk_icdGetInstanceProcAddr vkGetInstanceProcAddr
#define printf(...) __android_log_print(ANDROID_LOG_INFO, "RINGS_TEST", __VA_ARGS__)
#define main many_threads
#include "../../graphics/many_threads.c"

JNIEXPORT void JNICALL Java_org_anyos_test_rings_Main_run(JNIEnv *env, jclass type) {
  (void)env, (void)type;
  many_threads(0, 0);
}
