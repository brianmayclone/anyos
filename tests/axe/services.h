// The optional private profile pipes have no access to the user's files.
// Only the anyOS host may unseal and atomically replace a saved profile.
static int transfer_profile(int fd, void *ptr, size_t count) {
  while (count) {
    size_t part = count < 16384 ? count : 16384;
    ssize_t n = fd == 5 ? read(fd, ptr, part) : write(fd, ptr, part);
    if (n <= 0 || (size_t)n > part) return 0;
    count -= n;
    ptr = (char *)ptr + n;
  }
  return 1;
}
static int read_profile(JNIEnv *env, jbyteArray *profile) {
  extern char *getenv(const char *);
  if (!getenv("AXE_PROFILE_PIPE")) return 1;
  uint32_t len = 0;
  if (!transfer_profile(5, &len, sizeof len) || len > (9 << 20))
    return 0;
  *profile = (*env)->NewByteArray(env, len);
  if (!*profile) return 0;
  if (!len) return 1;
  jbyte *buf = (*env)->GetByteArrayElements(env, *profile, NULL);
  if (!buf) return 0;
  int ok = transfer_profile(5, buf, len);
  (*env)->ReleaseByteArrayElements(env, *profile, buf, 0);
  return ok;
}
static int save_profile(JNIEnv *env) {
  extern char *getenv(const char *);
  if (!getenv("AXE_PROFILE_PIPE")) return 1;
  jmethodID save = (*env)->GetStaticMethodID(env, registry_class, "snapshot", "()[B");
  if (!save) return 0;
  jbyteArray bytes = (*env)->CallStaticObjectMethod(env, registry_class, save);
  if (!bytes || (*env)->ExceptionCheck(env)) return 0;
  uint32_t len = (*env)->GetArrayLength(env, bytes);
  if (!len || len > (9 << 20)) return 0;
  jbyte *buf = (*env)->GetByteArrayElements(env, bytes, NULL);
  if (!buf) return 0;
  int ok = transfer_profile(6, &len, sizeof len) && transfer_profile(6, buf, len);
  __builtin_memset(buf, 0, len);
  (*env)->ReleaseByteArrayElements(env, bytes, buf, 0);
  (*env)->DeleteLocalRef(env, bytes);
  return ok;
}
#include "registry.dex.h"
static jobject registry;
static jobject binder_context(JNIEnv *e, jclass c) {
  return (*e)->NewLocalRef(e, registry);
}
static int check_registry(JNIEnv *e) {
  jclass cl = (*e)->FindClass(e, "dalvik/system/InMemoryDexClassLoader");
  if (!cl)
    return 0;
  jmethodID ctor = (*e)->GetMethodID(
      e, cl, "<init>", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V");
  if (!ctor)
    return 0;
  jobject bytes = (*e)->NewDirectByteBuffer(e, registry_classes_dex,
                                            sizeof registry_classes_dex);
  if (!bytes)
    return 0;
  jobject loader = (*e)->NewObject(e, cl, ctor, bytes, NULL);
  if (!loader || (*e)->ExceptionCheck(e))
    return 0;
  jmethodID load = (*e)->GetMethodID(e, cl, "loadClass",
                                     "(Ljava/lang/String;)Ljava/lang/Class;");
  if (!load)
    return 0;
  jstring name = (*e)->NewStringUTF(e, "org.anyos.axe.LocalRegistry");
  if (!name)
    return 0;
  jclass klass = (*e)->CallObjectMethod(e, loader, load, name);
  if (!klass || (*e)->ExceptionCheck(e))
    return 0;
  jmethodID make =
      (*e)->GetStaticMethodID(e, klass, "create", "()Ljava/lang/Object;");
  if (!make)
    return 0;
  jobject obj = (*e)->CallStaticObjectMethod(e, klass, make);
  if (!obj || (*e)->ExceptionCheck(e))
    return 0;
  registry_class = (*e)->NewGlobalRef(e, klass);
  if (!registry_class)
    return 0;
  registry = (*e)->NewGlobalRef(e, obj);
  if (!registry)
    return 0;
  JNINativeMethod def[] = {
      {"getContextObject", "()Landroid/os/IBinder;", binder_context},
      {"handleGc", "()V", flush}};
  jclass binder = (*e)->FindClass(e, "com/android/internal/os/BinderInternal");
  if (!binder || (*e)->RegisterNatives(e, binder, def, 2) != JNI_OK)
    return 0;
  jclass api = (*e)->FindClass(e, "android/os/ServiceManager");
  if (!api)
    return 0;
  jmethodID add = (*e)->GetStaticMethodID(
      e, api, "addService", "(Ljava/lang/String;Landroid/os/IBinder;)V");
  if (!add)
    return 0;
  jmethodID check = (*e)->GetStaticMethodID(
      e, api, "checkService", "(Ljava/lang/String;)Landroid/os/IBinder;");
  if (!check)
    return 0;
  jstring test = (*e)->NewStringUTF(e, "org.anyos.axe.test");
  if (!test)
    return 0;
  if ((*e)->CallStaticObjectMethod(e, api, check, test) ||
      (*e)->ExceptionCheck(e))
    return 0;
  (*e)->CallStaticVoidMethod(e, api, add, test, obj);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jobject result = (*e)->CallStaticObjectMethod(e, api, check, test);
  if (!result || (*e)->ExceptionCheck(e) || !(*e)->IsSameObject(e, obj, result))
    return 0;
  const char done[] = "AXE_SERVICE_MANAGER_OK local registry\n";
  write(1, done, sizeof done - 1);
  return 1;
}

static int check_context(JNIEnv *e, jobject thread) {
  jclass at = (*e)->GetObjectClass(e, thread);
  if (!at)
    return 0;
  jmethodID system = (*e)->GetMethodID(e, at, "getSystemContext",
                                       "()Landroid/app/ContextImpl;");
  if (!system)
    return 0;
  jobject context = (*e)->CallObjectMethod(e, thread, system);
  if (!context || (*e)->ExceptionCheck(e))
    return 0;
  jobject repeated = (*e)->CallObjectMethod(e, thread, system);
  if (!repeated || (*e)->ExceptionCheck(e) ||
      !(*e)->IsSameObject(e, context, repeated))
    return 0;
  const char done[] = "AXE_CONTEXT_OK system\n";
  write(1, done, sizeof done - 1);
  return 1;
}

// ApplicationInfo metadata belongs to the pinned Aegis release. Reuse the
// already loaded PathClassLoader when building Android's LoadedApk.
static int set_string_field(JNIEnv *e, jclass c, jobject o, const char *name,
                            const char *data) {
  jfieldID f = (*e)->GetFieldID(e, c, name, "Ljava/lang/String;");
  if (!f)
    return 0;
  jstring v = (*e)->NewStringUTF(e, data);
  if (!v)
    return 0;
  (*e)->SetObjectField(e, o, f, v);
  return !(*e)->ExceptionCheck(e);
}
static int set_int_field(JNIEnv *e, jclass c, jobject o, const char *name,
                         jint value) {
  jfieldID f = (*e)->GetFieldID(e, c, name, "I");
  if (!f)
    return 0;
  (*e)->SetIntField(e, o, f, value);
  return !(*e)->ExceptionCheck(e);
}
static jobject app_context(JNIEnv *e, jobject thread, jobject loader,
                           jobject app) {
  jclass c = (*e)->FindClass(e, "android/content/pm/ApplicationInfo");
  if (!c)
    return NULL;
  jmethodID ctor = (*e)->GetMethodID(e, c, "<init>", "()V");
  if (!ctor)
    return NULL;
  jobject info = (*e)->NewObject(e, c, ctor);
  if (!info || (*e)->ExceptionCheck(e))
    return NULL;
  if (twofas) {
    const char *device = "/data/user/0/com.twofasapp/device";
    if (syscall(__NR_mkdirat, AT_FDCWD, device, 0700) != 0 ||
        !set_string_field(e, c, info, "deviceProtectedDataDir", device))
      return NULL;
  }
  if (game && !set_string_field(e,c,info,"nativeLibraryDir","/system/lib64")) return NULL;
  const char *package = game ? game->id : twofas ? "com.twofasapp" : "com.beemdevelopment.aegis";
  if (!set_string_field(e, c, info, "dataDir",
                        game ? game->data : twofas ? "/data/user/0/com.twofasapp" : "/data/user/0/com.beemdevelopment.aegis") ||
      !set_string_field(e, c, info, "credentialProtectedDataDir",
                        game ? game->data : twofas ? "/data/user/0/com.twofasapp" : "/data/user/0/com.beemdevelopment.aegis") ||
      !set_string_field(e, c, info, "packageName", package) ||
      !set_string_field(e, c, info, "processName", package) ||
      !set_string_field(e, c, info, "className",
                        game ? "android.app.Application" : twofas ? "com.twofasapp.App" : "com.beemdevelopment.aegis.AegisApplication") ||
      !set_string_field(e, c, info, "sourceDir", paths[0]) ||
      !set_string_field(e, c, info, "publicSourceDir", paths[0]) ||
      !set_int_field(e, c, info, "uid", getuid()) ||
      !set_int_field(e, c, info, "minSdkVersion", game ? game->minimum : twofas ? 28 : 23) ||
      !set_int_field(e, c, info, "targetSdkVersion", game ? game->target : twofas ? 37 : 36))
    return NULL;
  jclass cc = (*e)->FindClass(e, "android/content/res/CompatibilityInfo");
  if (!cc)
    return NULL;
  jfieldID d =
      (*e)->GetStaticFieldID(e, cc, "DEFAULT_COMPATIBILITY_INFO",
                             "Landroid/content/res/CompatibilityInfo;");
  if (!d)
    return NULL;
  jobject compat = (*e)->GetStaticObjectField(e, cc, d);
  if (!compat)
    return NULL;
  jclass loaded = (*e)->FindClass(e, "android/app/LoadedApk");
  if (!loaded)
    return NULL;
  jmethodID init =
      (*e)->GetMethodID(e, loaded, "<init>",
                        "(Landroid/app/ActivityThread;Landroid/content/pm/"
                        "ApplicationInfo;Landroid/content/res/"
                        "CompatibilityInfo;Ljava/lang/ClassLoader;ZZZ)V");
  if (!init)
    return NULL;
  jobject apk = (*e)->NewObject(e, loaded, init, thread, info, compat, loader,
                                JNI_FALSE, JNI_TRUE, JNI_FALSE);
  if (!apk || (*e)->ExceptionCheck(e))
    return NULL;
  jfieldID l =
      (*e)->GetFieldID(e, loaded, "mClassLoader", "Ljava/lang/ClassLoader;");
  if (!l)
    return NULL;
  (*e)->SetObjectField(e, apk, l, loader);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  jclass ctx = (*e)->FindClass(e, "android/app/ContextImpl");
  if (!ctx)
    return NULL;
  jmethodID make =
      (*e)->GetStaticMethodID(e, ctx, "createAppContext",
                              "(Landroid/app/ActivityThread;Landroid/app/"
                              "LoadedApk;)Landroid/app/ContextImpl;");
  if (!make)
    return NULL;
  jobject result = (*e)->CallStaticObjectMethod(e, ctx, make, thread, apk);
  if (!result || (*e)->ExceptionCheck(e))
    return NULL;
  const char done[] = "AXE_APP_CONTEXT_OK\n";
  write(1, done, sizeof done - 1);
  jclass application = (*e)->FindClass(e, "android/app/Application");
  if (!application)
    return NULL;
  jmethodID attach = (*e)->GetMethodID(e, application, "attach",
                                       "(Landroid/content/Context;)V");
  if (!attach)
    return NULL;
  (*e)->CallVoidMethod(e, app, attach, result);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  jmethodID outer = (*e)->GetMethodID(e, ctx, "setOuterContext",
                                      "(Landroid/content/Context;)V");
  if (!outer)
    return NULL;
  (*e)->CallVoidMethod(e, result, outer, app);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  jfieldID instance =
      (*e)->GetFieldID(e, loaded, "mApplication", "Landroid/app/Application;");
  if (!instance)
    return NULL;
  (*e)->SetObjectField(e, apk, instance, app);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  jclass at = (*e)->GetObjectClass(e, thread);
  if (!at)
    return NULL;
  jfieldID initial = (*e)->GetFieldID(e, at, "mInitialApplication",
                                      "Landroid/app/Application;");
  if (!initial)
    return NULL;
  (*e)->SetObjectField(e, thread, initial, app);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  jmethodID current = (*e)->GetMethodID(e, ctx, "getApplicationContext",
                                        "()Landroid/content/Context;");
  if (!current)
    return NULL;
  jobject own = (*e)->CallObjectMethod(e, result, current);
  if (!own || (*e)->ExceptionCheck(e) || !(*e)->IsSameObject(e, own, app))
    return NULL;
  jmethodID permission =
      (*e)->GetMethodID(e, ctx, "checkSelfPermission", "(Ljava/lang/String;)I");
  if (!permission)
    return NULL;
  jstring name = (*e)->NewStringUTF(e, "android.permission.STATUS_BAR_SERVICE");
  if (!name)
    return NULL;
  jint result_code = (*e)->CallIntMethod(e, result, permission, name);
  if ((*e)->ExceptionCheck(e) || result_code != -1)
    return NULL;
  const char linked[] = "AXE_APP_ATTACHED\n";
  write(1, linked, sizeof linked - 1);
  return result;
}
static int check_application(JNIEnv *env, jobject thread, jobject loader,
                             jobject objects[2]) {
  jobject base = app_context(env, thread, loader, objects[0]);
  if (!base)
    return 0;
  jclass ct = (*env)->GetObjectClass(env, objects[0]);
  if (!ct)
    return 0;
  jmethodID fetch =
      (*env)->GetMethodID(env, ct, "getString", "(I)Ljava/lang/String;");
  if (!fetch)
    return 0;
  jstring axe_title = game && !game->label ? (*env)->NewStringUTF(env, game->title) :
      (*env)->CallObjectMethod(env, objects[0], fetch, (jint)(game ? game->label : twofas ? 0x7f120023 : 0x7f130030));
  if (!axe_title || (*env)->ExceptionCheck(env))
    return 0;
  const char *txt = (*env)->GetStringUTFChars(env, axe_title, NULL);
  if (!txt)
    return 0;
  int mismatch = __builtin_strcmp(txt, game ? game->title : twofas ? "2FAS Auth" : "Aegis");
  (*env)->ReleaseStringUTFChars(env, axe_title, txt);
  if (mismatch)
    return 0;
  const char title_ok[] = "AXE_APP_TITLE_OK\n";
  write(1, title_ok, sizeof title_ok - 1);
  return 1;
}
static void set_background(JNIEnv *e, jclass c, jint nice) {
  if (nice < -2 || nice > 19) {
    exception(e, "java/lang/IllegalArgumentException",
              "Invalid AXE background priority");
    return;
  }
  if (syscall(__NR_setpriority, 0, 0, nice) < 0)
    exception(e, "java/lang/SecurityException",
              "Could not set thread priority");
}
static int register_workers(JNIEnv *e) {
  JNINativeMethod def = {"setThreadPriority", "(I)V", set_background};
  jclass c = (*e)->FindClass(e, "android/os/Process");
  return c && (*e)->RegisterNatives(e, c, &def, 1) == JNI_OK;
}

static int check_startup(JNIEnv *env, jobject thread, jobject application) {
  if (!register_workers(env))
    return 0;
  jclass ct = (*env)->GetObjectClass(env, application);
  if (!ct)
    return 0;
  jclass activity_thread = (*env)->GetObjectClass(env, thread);
  if (!activity_thread)
    return 0;
  jfieldID current_thread =
      (*env)->GetStaticFieldID(env, activity_thread, "sCurrentActivityThread",
                               "Landroid/app/ActivityThread;");
  if (!current_thread)
    return 0;
  (*env)->SetStaticObjectField(env, activity_thread, current_thread, thread);
  if ((*env)->ExceptionCheck(env))
    return 0;
  jfieldID initial_app = (*env)->GetFieldID(
      env, activity_thread, "mInitialApplication", "Landroid/app/Application;");
  if (!initial_app)
    return 0;
  (*env)->SetObjectField(env, thread, initial_app, application);
  if ((*env)->ExceptionCheck(env))
    return 0;
  if (twofas) {
    jmethodID init = (*env)->GetStaticMethodID(env, registry_class, "initializeProvider",
                                               "(Ljava/lang/Object;Ljava/lang/Object;[B)V");
    if (!init) return 0;
    jbyteArray profile = NULL;
    if (!read_profile(env,&profile)) return 0;
    (*env)->CallStaticVoidMethod(env, registry_class, init, thread, application, profile);
    if (profile) (*env)->DeleteLocalRef(env,profile);
    if ((*env)->ExceptionCheck(env)) return 0;
    const char ready[] = "AXE_PROVIDER_ATTACHED\n";
    write(1, ready, sizeof ready - 1);
  }
  jmethodID oncreate = (*env)->GetMethodID(env, ct, "onCreate", "()V");
  if (!oncreate)
    return 0;
  (*env)->CallVoidMethod(env, application, oncreate);
  if ((*env)->ExceptionCheck(env))
    return 0;
  const char born[] = "AXE_APP_ONCREATE_OK\n";
  write(1, born, sizeof born - 1);
  if (twofas || game) return 1;
  jmethodID registered = (*env)->GetStaticMethodID(env, registry_class,
                                                   "startupRegistered", "()Z");
  if (!registered)
    return 0;
  if (!(*env)->CallStaticBooleanMethod(env, registry_class, registered) ||
      (*env)->ExceptionCheck(env))
    return 0;
  const char records[] = "AXE_APP_RECEIVER_SHORTCUT_OK\n";
  write(1, records, sizeof records - 1);
  return 1;
}
