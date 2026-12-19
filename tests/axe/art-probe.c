// Optional ART bring-up test. Success requires an actual Java method call.
#include <jni.h>
#include <stdbool.h>
#include <unistd.h>

extern int setenv(const char *, const char *, int);
struct __android_log_message;
typedef void (*logger)(const struct __android_log_message *);
extern void __android_log_set_logger(logger);
extern void __android_log_stderr_logger(const struct __android_log_message *);
struct JniInvocation;
extern struct JniInvocation *JniInvocationCreate(void);
extern bool JniInvocationInit(struct JniInvocation *, const char *);

__attribute__((force_align_arg_pointer)) void _start(void) {
  if (setenv("ANDROID_I18N_ROOT", "/system", 1) != 0 ||
      setenv("ANDROID_TZDATA_ROOT", "/system", 1) != 0 ||
      setenv("ANDROID_ART_ROOT", "/system", 1) != 0)
    _exit(7);
  __android_log_set_logger(__android_log_stderr_logger);
  struct JniInvocation *inv = JniInvocationCreate();
  if (!inv || !JniInvocationInit(inv, "libart.so"))
    _exit(1);

  JavaVMOption options[] = {
      {"-Xuse-stderr-logger"},
      {"-Xmx48m"},
      {"-Xint"},
      {"-Xusejit:false"},
      {"-Xnorelocate"},
      {"-Ximage:/system/framework/boot.art"},
      {"-Xnoimage-dex2oat"},
      {"-verbose:startup,image"},
      {"-Xbootclasspath:/system/framework/core-oj.jar:/system/framework/"
       "core-libart.jar:/system/framework/okhttp.jar:/system/framework/"
       "bouncycastle.jar:/system/framework/apache-xml.jar:/system/framework/core-icu4j.jar"}};
  JavaVMInitArgs args = {JNI_VERSION_1_6, sizeof options / sizeof options[0],
                         options, JNI_FALSE};
  JavaVM *vm;
  JNIEnv *env;
  if (JNI_CreateJavaVM(&vm, &env, &args) != JNI_OK)
    _exit(2);
  jclass integer = (*env)->FindClass(env, "java/lang/Integer");
  if (!integer)
    _exit(3);
  jmethodID parse = (*env)->GetStaticMethodID(env, integer, "parseInt",
                                              "(Ljava/lang/String;)I");
  if (!parse)
    _exit(4);
  jstring number = (*env)->NewStringUTF(env, "699");
  if (!number)
    _exit(5);
  jint result = (*env)->CallStaticIntMethod(env, integer, parse, number);
  if ((*env)->ExceptionCheck(env) || result != 699)
    _exit(6);
  const char ok[] = "AXE_JAVA_OK Integer.parseInt=699\n";
  write(1, ok, sizeof ok - 1);
  _exit(0);
}
