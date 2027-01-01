// SPDX-License-Identifier: MIT
// The Vulkan test as an Android app, through Android's own loader. It has the name and the
// manifest of Orbit, so "axe play" starts it once it lies in the place of Orbit.apk.
// Its lines go to the log with the tag PROBE.
#include <android/log.h>
#include <android/native_activity.h>
#include <pthread.h>
#include <stdlib.h>
#include <sys/system_properties.h>

int probe_gles(void);

#define VK_NO_PROTOTYPES
#include <vulkan/vulkan_core.h>

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char *name);
PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance instance, const char *name) {
  return vkGetInstanceProcAddr(instance, name);
}

#include <stdio.h>
#define printf(...) __android_log_print(ANDROID_LOG_INFO, "PROBE", __VA_ARGS__)
#define puts(text) __android_log_print(ANDROID_LOG_INFO, "PROBE", "%s", text)
#define main probe
#include "probe.c"
#undef main

static void *work(void *activity) {
  char *words[] = {"probe", "20", 0};
  char driver[PROP_VALUE_MAX] = {0};
  __system_property_get("ro.hardware.vulkan", driver);
  printf("AXE Vulkan driver %s", driver);
  int gles = probe_gles();
  puts(gles ? "GLES PASS" : "GLES FAIL");
  probe(2, words);
  ANativeActivity_finish(activity);
  return 0;
}

JNIEXPORT void ANativeActivity_onCreate(ANativeActivity *activity, void *state, size_t size) {
  (void)state, (void)size;
  pthread_t thread;
  if (pthread_create(&thread, 0, work, activity)) {
    puts("PROBE FAIL starting thread");
    ANativeActivity_finish(activity);
  } else {
    pthread_detach(thread);
  }
}
