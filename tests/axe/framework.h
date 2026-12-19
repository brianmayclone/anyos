// JNI subset used only by the optional Aegis constructor probe.
// Map Android waiting and timing to Bionic. No descriptor polling yet.
#include <linux/errno.h>
extern int *__errno(void); // Bionic thread-local errno
#include <linux/futex.h>
#include <stdatomic.h>
#include <sys/syscall.h>
#include <time.h>
// Each queue is allocated once for this short-lived probe. A monotonically
// assigned ID prevents stale Java references from reaching another queue.
typedef struct {
  atomic_int wake, polling, active;
} Queue;
static Queue queues[32];
static atomic_int used;
static void exception(JNIEnv *env, const char *name, const char *message) {
  jclass type = (*env)->FindClass(env, name);
  if (type)
    (*env)->ThrowNew(env, type, message);
}
static Queue *lookup(JNIEnv *env, jlong id) {
  if (id < 1 || id > 32 || !atomic_load(&queues[id - 1].active)) {
    exception(env, "java/lang/IllegalStateException", "MessageQueue is closed");
    return NULL;
  }
  return queues + id - 1;
}
static jlong q_init(JNIEnv *env, jclass cl) {
  int slot = atomic_fetch_add(&used, 1);
  if (slot < 0 || slot >= 32) {
    exception(env, "java/lang/OutOfMemoryError", "AXE queue limit exceeded");
    return 0;
  }
  atomic_store(&queues[slot].active, 1);
  return slot + 1;
}
static void notify(Queue *q) {
  atomic_store(&q->wake, 1);
  syscall(SYS_futex, &q->wake, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0);
}
static void q_close(JNIEnv *env, jclass cl, jlong id) {
  Queue *q = lookup(env, id);
  if (!q)
    return;
  atomic_store(&q->active, 0);
  notify(q);
}
static void q_wake(JNIEnv *env, jclass cl, jlong id) {
  Queue *q = lookup(env, id);
  if (q)
    notify(q);
}
static jboolean q_polling(JNIEnv *env, jclass cl, jlong id) {
  Queue *q = lookup(env, id);
  return q && atomic_load(&q->polling);
}
static void q_poll(JNIEnv *env, jobject o, jlong id, jint timeout) {
  Queue *q = lookup(env, id);
  if (!q)
    return;
  if (timeout && atomic_load(&q->wake) == 0) {
    struct timespec t = {timeout / 1000, (timeout % 1000) * 1000000L};
    atomic_store(&q->polling, 1);
    long result = syscall(SYS_futex, &q->wake, FUTEX_WAIT_PRIVATE, 0,
                          timeout < 0 ? NULL : &t, NULL, 0);
    int err = result < 0 ? *__errno() : 0;
    if (err && err != EAGAIN && err != EINTR && err != ETIMEDOUT)
      exception(env, "java/lang/IllegalStateException",
                "MessageQueue wait failed");
    atomic_store(&q->polling, 0);
  }
  atomic_exchange(&q->wake, 0);
}
static void q_fd(JNIEnv *env, jclass cl, jlong id, jint fd, jint events) {
  exception(env, "java/lang/UnsupportedOperationException",
            "AXE file descriptor event polling is unavailable");
}
static jlong uptime_ns(JNIEnv *env, jclass cl) {
  struct timespec t;
  if (clock_gettime(CLOCK_MONOTONIC, &t) != 0) {
    exception(env, "java/lang/IllegalStateException", "clock unavailable");
    return 0;
  }
  return t.tv_sec * 1000000000LL + t.tv_nsec;
}
static jlong uptime_ms(JNIEnv *env, jclass cl) {
  return uptime_ns(env, cl) / 1000000LL;
}
static int register_queue(JNIEnv *env) {
  JNINativeMethod queue[] = {
      {"nativeInit", "()J", (void *)q_init},
      {"nativeDestroy", "(J)V", (void *)q_close},
      {"nativeWake", "(J)V", (void *)q_wake},
      {"nativePollOnce", "(JI)V", (void *)q_poll},
      {"nativeIsPolling", "(J)Z", (void *)q_polling},
      {"nativeSetFileDescriptorEvents", "(JII)V", (void *)q_fd}};
  JNINativeMethod clock[] = {
      {"uptimeMillis", "()J", (void *)uptime_ms},
      {"uptimeNanos", "()J", (void *)uptime_ns},
      {"elapsedRealtime", "()J", (void *)uptime_ms},
      {"elapsedRealtimeNanos", "()J", (void *)uptime_ns}};
  jclass q = (*env)->FindClass(env, "android/os/MessageQueue");
  if (!q || (*env)->RegisterNatives(env, q, queue,
                                    sizeof queue / sizeof queue[0]) != JNI_OK)
    return 0;
  jclass c = (*env)->FindClass(env, "android/os/SystemClock");
  return c && (*env)->RegisterNatives(env, c, clock,
                                      sizeof clock / sizeof clock[0]) == JNI_OK;
}
extern int __android_log_is_loggable(int, const char *, int);
extern int __android_log_buf_write(int, int, const char *, const char *);
static jboolean log_enabled(JNIEnv *env, jclass cl, jstring tag, jint level) {
  const char *name = tag ? (*env)->GetStringUTFChars(env, tag, NULL) : NULL;
  if (tag && !name)
    return JNI_FALSE;
  int result = __android_log_is_loggable(level, name, 4);
  if (name)
    (*env)->ReleaseStringUTFChars(env, tag, name);
  return result != 0;
}
static jint log_write(JNIEnv *env, jclass cl, jint buffer, jint level,
                      jstring tag, jstring msg) {
  if (!msg) {
    exception(env, "java/lang/NullPointerException", "log message");
    return -1;
  }
  const char *name = tag ? (*env)->GetStringUTFChars(env, tag, NULL) : NULL;
  if (tag && !name)
    return -1;
  const char *text = (*env)->GetStringUTFChars(env, msg, NULL);
  int result = text ? __android_log_buf_write(buffer, level, name, text) : -1;
  if (text)
    (*env)->ReleaseStringUTFChars(env, msg, text);
  if (name)
    (*env)->ReleaseStringUTFChars(env, tag, name);
  return result;
}
// Android 14 LOGGER_ENTRY_MAX_PAYLOAD in liblog.
static jint log_max(JNIEnv *env, jclass cl) { return 4068; }
static int register_log(JNIEnv *env) {
  JNINativeMethod methods[] = {
      {"isLoggable", "(Ljava/lang/String;I)Z", (void *)log_enabled},
      {"println_native", "(IILjava/lang/String;Ljava/lang/String;)I",
       (void *)log_write},
      {"logger_entry_max_payload_native", "()I", (void *)log_max}};
  jclass c = (*env)->FindClass(env, "android/util/Log");
  return c &&
         (*env)->RegisterNatives(env, c, methods,
                                 sizeof methods / sizeof methods[0]) == JNI_OK;
}
#include <string.h>
extern long strtol(const char *, char **, int);
static const struct {
  const char *key, *value;
} props[] = {
#include "props.h"
};
static jlong find_prop(JNIEnv *env, jclass cl, jstring k) {
  const char *name = (*env)->GetStringUTFChars(env, k, NULL);
  if (!name)
    return 0;
  jlong id = 0;
  for (int i = 0; i < sizeof props / sizeof props[0]; i++) {
    if (!strcmp(props[i].key, name)) {
      id = i + 1;
      break;
    }
  }
  (*env)->ReleaseStringUTFChars(env, k, name);
  return id;
}
static const char *prop_value(jlong id) {
  return id > 0 && id <= sizeof props / sizeof props[0] ? props[id - 1].value
                                                        : NULL;
}
static const char *property(JNIEnv *env, jstring k) {
  const char *value = prop_value(find_prop(env, NULL, k));
  return value && *value ? value : NULL;
}
static jstring read_prop(JNIEnv *e, jclass c, jlong id) {
  const char *v = prop_value(id);
  return (*e)->NewStringUTF(e, v ? v : "");
}
static jlong read_long(jlong id, jlong def) {
  const char *v = prop_value(id);
  if (!v || !*v)
    return def;
  char *end;
  long n = strtol(v, &end, 0);
  return *end ? def : n;
}
static jint read_int(jlong id, jint def) {
  jlong n = read_long(id, def);
  return (jint)n == n ? n : def;
}
static jstring get_prop(JNIEnv *env, jclass cl, jstring k, jstring def) {
  const char *value = property(env, k);
  return value ? (*env)->NewStringUTF(env, value)
         : def ? def
               : (*env)->NewStringUTF(env, "");
}
static jlong get_long(JNIEnv *env, jclass cl, jstring k, jlong def) {
  const char *value = property(env, k);
  if (!value)
    return def;
  char *end;
  long v = strtol(value, &end, 0);
  return *end ? def : v;
}
static jint get_int(JNIEnv *env, jclass cl, jstring k, jint def) {
  jlong n = get_long(env, cl, k, def);
  return (jint)n == n ? n : def;
}
static jboolean read_bool(jlong id, jboolean def) {
  const char *value = prop_value(id);
  if (!value)
    return def;
  if (!strcmp(value, "true") || !strcmp(value, "1") || !strcmp(value, "yes") ||
      !strcmp(value, "on") || !strcmp(value, "y"))
    return 1;
  if (!strcmp(value, "false") || !strcmp(value, "0") || !strcmp(value, "no") ||
      !strcmp(value, "off") || !strcmp(value, "n"))
    return 0;
  return def;
}
static jboolean get_bool(JNIEnv *e, jclass c, jstring k, jboolean def) {
  return read_bool(find_prop(e, c, k), def);
}
static int register_props(JNIEnv *env) {
  extern int register_os_properties(JNIEnv *) __asm__("_ZN7android36register_android_os_SystemPropertiesEP7_JNIEnv");
  if ((unciv || twofas) && register_os_properties(env)<0) return 0;
  JNINativeMethod methods[] = {
      {"native_find", "(Ljava/lang/String;)J", find_prop},
      {"native_get", "(J)Ljava/lang/String;", read_prop},
      {"native_get_long", "(JJ)J", read_long},
      {"native_get_int", "(JI)I", read_int},
      {"native_get_boolean", "(JZ)Z", read_bool},
      {"native_get", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
       (void *)get_prop},
      {"native_get_boolean", "(Ljava/lang/String;Z)Z", (void *)get_bool},
      {"native_get_int", "(Ljava/lang/String;I)I", (void *)get_int},
      {"native_get_long", "(Ljava/lang/String;J)J", (void *)get_long}};
  jclass c = (*env)->FindClass(env, "android/os/SystemProperties");
  return c &&
         (*env)->RegisterNatives(env, c, methods,
                                 sizeof methods / sizeof methods[0]) == JNI_OK;
}
// AXE does not expose host sensors. Android still constructs its manager
// when an app asks about a missing accelerometer. Keep an empty inventory
// locally, without connecting to a global native sensorservice.
static jclass sensor_type;
static void sensors_init(JNIEnv *env, jclass type) {
  jclass c = (*env)->FindClass(env, "android/hardware/Sensor");
  if (c) sensor_type = (*env)->NewGlobalRef(env, c);
}
static jlong sensors_open(JNIEnv *env, jclass type, jstring package) {
  if (!sensor_type || !package) {
    exception(env, "java/lang/IllegalStateException", "No sensor context");
    return 0;
  }
  return 1; // One process-local inventory.
}
static jboolean sensor_at(JNIEnv *env, jclass type, jlong token, jobject dst,
                          jint index) {
  if (token != 1 || index < 0 || !dst ||
      !(*env)->IsInstanceOf(env, dst, sensor_type))
    exception(env, "java/lang/IllegalArgumentException", "Invalid sensor query");
  return JNI_FALSE;
}
static int register_sensors(JNIEnv *env) {
  JNINativeMethod methods[] = {
    {"nativeClassInit", "()V", (void *)sensors_init},
    {"nativeCreate", "(Ljava/lang/String;)J", (void *)sensors_open},
    {"nativeGetSensorAtIndex", "(JLandroid/hardware/Sensor;I)Z", (void *)sensor_at},
  };
  jclass c = (*env)->FindClass(env, "android/hardware/SystemSensorManager");
  return c && (*env)->RegisterNatives(env, c, methods,
                                    sizeof methods / sizeof methods[0]) == JNI_OK;
}
// ViewRootImpl eagerly asks for a compositor session even for bitmap-only
// rendering. There is no SurfaceFlinger here. Leave the client pointer null.
// The software renderer never creates SurfaceControl children or GPU layers.
static jlong no_compositor(JNIEnv *e, jclass type) { return 0; }
static jclass registry_class;
// Input receivers in this session consume host events directly on the
// Android main looper. They have no Linux socket or native display queue.
static jlong bind_channel(JNIEnv *e, jclass type, jobject ref, jobject channel, jobject queue) {
  jmethodID m = (*e)->GetStaticMethodID(e,registry_class,"bindInput","(Ljava/lang/Object;)J");
  return m ? (*e)->CallStaticLongMethod(e,registry_class,m,channel) : 0;
}
static void unbind_channel(JNIEnv *e, jclass type, jlong id) {
  jmethodID m = (*e)->GetStaticMethodID(e,registry_class,"unbindInput","(J)V");
  if (m) (*e)->CallStaticVoidMethod(e,registry_class,m,id);
}
static int software_window(JNIEnv *e) {
  jclass input = (*e)->FindClass(e, "android/view/InputEventReceiver");
  JNINativeMethod receiver[] = {
    {"nativeInit", "(Ljava/lang/ref/WeakReference;Landroid/view/InputChannel;Landroid/os/MessageQueue;)J", bind_channel},
    {"nativeDispose", "(J)V", unbind_channel}
  };
  if (!input || (*e)->RegisterNatives(e,input,receiver,2) != JNI_OK) return 0;
  jclass c = (*e)->FindClass(e, "android/view/SurfaceSession");
  JNINativeMethod methods[] = {{"nativeCreate", "()J", no_compositor}};
  return c && (*e)->RegisterNatives(e, c, methods, 1) == JNI_OK;
}
static int check_constructors(JNIEnv *env, jobject loader, jmethodID load,
                              jobject objects[2], const char *const entry[2]) {
  if (!register_queue(env) || !register_log(env) || !register_props(env))
    goto failure;
  extern void init_android_graphics(void);
  if (twofas || unciv) {
    extern int surface(JNIEnv *) __asm__("_ZN7android29register_android_view_SurfaceEP7_JNIEnv");
    extern int control(JNIEnv *) __asm__("_ZN7android36register_android_view_SurfaceControlEP7_JNIEnv");
    extern int session(JNIEnv *) __asm__("_ZN7android36register_android_view_SurfaceSessionEP7_JNIEnv");
    extern int channel(JNIEnv *) __asm__("_ZN7android34register_android_view_InputChannelEP7_JNIEnv");
    extern int keys(JNIEnv *) __asm__("_ZN7android37register_android_view_KeyCharacterMapEP7_JNIEnv");
    extern int buffer(JNIEnv *) __asm__("_Z40register_android_hardware_HardwareBufferP7_JNIEnv");
    extern int parcel(JNIEnv *) __asm__("_ZN7android26register_android_os_ParcelEP7_JNIEnv");
    extern int watch(JNIEnv *) __asm__("_ZN7android32register_android_os_FileObserverEP7_JNIEnv");
    extern int cursor(JNIEnv *) __asm__("_ZN7android38register_android_database_CursorWindowEP7_JNIEnv");
    extern int sql_global(JNIEnv *) __asm__("_ZN7android38register_android_database_SQLiteGlobalEP7_JNIEnv");
    extern int sql_debug(JNIEnv *) __asm__("_ZN7android37register_android_database_SQLiteDebugEP7_JNIEnv");
    extern int sql(JNIEnv *) __asm__("_ZN7android42register_android_database_SQLiteConnectionEP7_JNIEnv");
    if (parcel(env)<0 || surface(env)<0 || control(env)<0 || session(env)<0 ||
        !software_window(env) || channel(env)<0 || keys(env)<0 || buffer(env)<0 || !register_sensors(env) || watch(env)<0 || cursor(env)<0 || sql_global(env)<0 ||
        sql_debug(env)<0 || sql(env)<0 || (*env)->ExceptionCheck(env))
      return 0;
  }
  if (unciv) {
    extern int egl(JNIEnv *) __asm__("_Z44register_com_google_android_gles_jni_EGLImplP7_JNIEnv");
    extern int gl(JNIEnv *) __asm__("_Z43register_com_google_android_gles_jni_GLImplP7_JNIEnv");
    extern int egl14(JNIEnv *) __asm__("_Z33register_android_opengl_jni_EGL14P7_JNIEnv");
    extern int gles20(JNIEnv *) __asm__("_Z34register_android_opengl_jni_GLES20P7_JNIEnv");
    extern int gles30(JNIEnv *) __asm__("_Z34register_android_opengl_jni_GLES30P7_JNIEnv");
    extern int texture(JNIEnv *) __asm__("_ZN7android40register_android_graphics_SurfaceTextureEP7_JNIEnv");
    if (texture(env) < 0 || egl(env) < 0 || gl(env) < 0 || egl14(env) < 0 ||
        gles20(env) < 0 || gles30(env) < 0 || (*env)->ExceptionCheck(env))
      return 0;
  }
  extern int register_android_graphics_classes(JNIEnv *);
  extern int register_ref(JNIEnv *) __asm__(
      "_ZN7android52register_com_android_internal_util_VirtualRefBasePtrEP7_"
      "JNIEnv");
  extern int register_motion(JNIEnv *) __asm__(
      "_ZN7android33register_android_view_MotionEventEP7_JNIEnv");
  extern int register_key(JNIEnv *) __asm__(
      "_ZN7android30register_android_view_KeyEventEP7_JNIEnv");
  if (register_ref(env) < 0 || register_motion(env) < 0 ||
      register_key(env) < 0 || (*env)->ExceptionCheck(env))
    goto failure;
  extern int register_event_log(JNIEnv *) __asm__(
      "_ZN7android30register_android_util_EventLogEP7_JNIEnv");
  if (register_event_log(env) < 0 || (*env)->ExceptionCheck(env))
    goto failure;
  extern int register_animation(JNIEnv *) __asm__(
      "_ZN7android47register_android_animation_PropertyValuesHolderEP7_JNIEnv");
  if (register_animation(env) < 0 || (*env)->ExceptionCheck(env))
    goto failure;
  init_android_graphics();
  if (register_android_graphics_classes(env) != 0 ||
      (*env)->ExceptionCheck(env))
    goto failure;
  const char hwui[] = "AXE_HWUI_REGISTER_OK\n";
  write(1, hwui, sizeof hwui - 1);
  jclass looper = (*env)->FindClass(env, "android/os/Looper");
  if (!looper)
    goto failure;
  jmethodID prepare =
      (*env)->GetStaticMethodID(env, looper, "prepareMainLooper", "()V");
  if (!prepare)
    goto failure;
  (*env)->CallStaticVoidMethod(env, looper, prepare);
  if ((*env)->ExceptionCheck(env))
    goto failure;
  for (int i = 0; i < 2; ++i) {
    jstring n = (*env)->NewStringUTF(env, entry[i]);
    if (!n)
      goto failure;
    jclass cl = (*env)->CallObjectMethod(env, loader, load, n);
    if (!cl || (*env)->ExceptionCheck(env))
      goto failure;
    const char message[] = "AXE_APP_CLASS ";
    write(1, message, sizeof message - 1);
    write(1, entry[i], __builtin_strlen(entry[i]));
    write(1, "\n", 1);
    jmethodID init = (*env)->GetMethodID(env, cl, "<init>", "()V");
    if (!init)
      goto failure;
    jobject o = (*env)->NewObject(env, cl, init);
    if (!o || (*env)->ExceptionCheck(env))
      goto failure;
    objects[i] = o;
    const char created[] = "AXE_APP_CONSTRUCTOR_OK\n";
    write(1, created, sizeof created - 1);
  }

  return 1;
failure:
  return 0;
}
