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
  registry = (*e)->NewGlobalRef(e, obj);
  if (!registry)
    return 0;
  JNINativeMethod def = {"getContextObject", "()Landroid/os/IBinder;",
                         binder_context};
  jclass binder = (*e)->FindClass(e, "com/android/internal/os/BinderInternal");
  if (!binder || (*e)->RegisterNatives(e, binder, &def, 1) != JNI_OK)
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
