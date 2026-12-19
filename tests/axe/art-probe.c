// Optional ART bring-up test. Success requires an actual Java method call.
#include <jni.h>
#include <stdbool.h>
#include <unistd.h>

#ifdef AXE_AEGIS
static bool twofas;
#include "games.h"
#include "framework.h"
#include "local-binder.h"
#include "profile.h"
#include "resources.h"
#include "services.h"
#include "vault.h"

#include "activity.h"

// Each launch profile is pinned to one release. A package name alone is not
// sufficient to identify the APK, even when bypassing the Store CLI.
extern unsigned char *SHA256(const unsigned char *, size_t, unsigned char *);
extern void *malloc(size_t);
extern void free(void *);
static bool verified_store_apk(const char *path) {
  const size_t size = game ? game->size : twofas ? 61500372 : 6869856;
  static const unsigned char aegis[] =
      "\x0e\xec\xec\x45\xde\x0d\xa3\xff\x13\x58\x00\x4b\x51\xe2\x96\x0d"
      "\x91\x78\x55\x16\x43\xa6\xed\x44\xf6\x49\x6e\xa9\xec\x99\x9c\x19";
  static const unsigned char upstream[] =
      "\xa2\xfc\xf2\x6b\x49\x95\xe3\xad\xd7\x8b\x55\x08\xd3\xd4\x34\xeb"
      "\xff\xff\x1e\x83\x9a\xd0\xed\xee\x27\xa4\xd2\x69\xf0\xca\x17\x39";
  const unsigned char *expected = game ? game->digest : twofas ? upstream : aegis;
  int fd = syscall(__NR_openat, AT_FDCWD, path, O_RDONLY | O_CLOEXEC);
  if (fd < 0)
    return false;
  unsigned char digest[32], extra;
  unsigned char *data = malloc(size);
  size_t used = 0;
  while (data && used < size) {
    ssize_t n = read(fd, data + used, size - used);
    if (n <= 0)
      break;
    used += n;
  }
  bool ok = used == size && read(fd, &extra, 1) == 0 &&
            SHA256(data, used, digest) &&
            !__builtin_memcmp(digest, expected, sizeof digest);
  close(fd);
  free(data);
  return ok;
}
#endif

extern int setenv(const char *, const char *, int);
struct __android_log_message;
typedef void (*logger)(const struct __android_log_message *);
extern void __android_log_set_logger(logger);
extern void __android_log_stderr_logger(const struct __android_log_message *);
struct JniInvocation;
extern struct JniInvocation *JniInvocationCreate(void);
extern bool JniInvocationInit(struct JniInvocation *, const char *);

__attribute__((force_align_arg_pointer)) void _start(void) {
#ifdef AXE_AEGIS
  static const struct {
    const char *id;
    const char *apk;
    const char *classes[2];
  } profiles[] = {
    {"com.beemdevelopment.aegis", "/system/app/Aegis/Aegis.apk",
     {"com.beemdevelopment.aegis.AegisApplication", "com.beemdevelopment.aegis.ui.MainActivity"}},
    {"org.anyos.axe.upstream.twofas", "/system/app/AXEStore2/AXEStore2.apk",
     {"com.twofasapp.App", "com.twofasapp.ui.main.StartActivity"}},
    {"org.anyos.axe.fdroid.feudal", "/system/app/AXEStore4/AXEStore4.apk",
     {"android.app.Application", "de.sesu8642.feudaltactics.android.AndroidLauncher"}},
    {"org.anyos.axe.fdroid.shattered", "/system/app/AXEStore5/AXEStore5.apk",
     {"android.app.Application", "com.shatteredpixel.shatteredpixeldungeon.android.AndroidLauncher"}},
    {"org.anyos.axe.fdroid.unciv", "/system/app/AXEStore3/AXEStore3.apk",
     {"android.app.Application", "com.unciv.app.AndroidLauncher"}},
#include "profiles.h"
  };
  size_t profile = 0;
  bool diagnostic = true;
  // Only accepted package IDs may enter a preverified runtime profile.
  // Never construct a class path or native library path from a request.
  extern char *getenv(const char *);
#ifdef AXE_RELEASE
  if (!getenv("AXE_FRAME_FD") || !getenv("AXE_PACKAGE") ||
      (__builtin_strcmp(getenv("AXE_PACKAGE"), "org.anyos.axe.fdroid.aegis") &&
       __builtin_strcmp(getenv("AXE_PACKAGE"), "org.anyos.axe.upstream.twofas") &&
       !find_game(getenv("AXE_PACKAGE"))))
    _exit(64);
#endif
  if (getenv("AXE_FRAME_FD")) {
    const char *package = getenv("AXE_PACKAGE");
    if (!package) _exit(64);
    game = find_game(package);
    twofas = !__builtin_strcmp(package, "org.anyos.axe.upstream.twofas");
    if (!__builtin_strcmp(package, "org.anyos.axe.fdroid.aegis")) {
      diagnostic = false;
      paths[0] = "/system/app/AXEStore/AXEStore.apk";
      if (!verified_store_apk(paths[0]))
        _exit(65);
    } else {
      size_t count = sizeof profiles / sizeof profiles[0];
      while (profile < count && __builtin_strcmp(package, profiles[profile].id))
        ++profile;
      if (profile == count)
        _exit(64);
      if (twofas || game) {
        diagnostic = false;
        paths[0] = profiles[profile].apk;
        if (!verified_store_apk(paths[0])) _exit(65);
        write(1, "AXE_PACKAGE_VERIFIED\n", 21);
      }
    }
  }
#endif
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
       "bouncycastle.jar:/system/framework/apache-xml.jar:/system/framework/"
       "core-icu4j.jar"
#ifdef AXE_AEGIS
       ":/system/framework/conscrypt.jar:/system/framework/framework.jar"
#include "boot.h"
#endif
      }};
  JavaVMInitArgs args = {JNI_VERSION_1_6, sizeof options / sizeof options[0],
                         options, JNI_FALSE};
  JavaVM *vm;
  JNIEnv *env;
  if (JNI_CreateJavaVM(&vm, &env, &args) != JNI_OK)
    _exit(2);
  #ifdef AXE_AEGIS
  if (game) {
    // Match AndroidRuntime::startReg for JNI-aware libutils worker threads.
    extern JavaVM *runtime_vm __asm__("_ZN7android14AndroidRuntime7mJavaVME");
    typedef int java_thread(int (*)(void *),void *,const char *,int,size_t,void **);
    extern java_thread create_java_worker __asm__("_ZN7android14AndroidRuntime19javaCreateThreadEtcEPFiPvES1_PKcimPS1_");
    extern void androidSetCreateThreadFunc(java_thread *);
    runtime_vm=vm;
    androidSetCreateThreadFunc(create_java_worker);
  }
  #endif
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
#ifdef AXE_AEGIS
  // Exercise an Android framework API on a URI without credentials.
  jclass uri = (*env)->FindClass(env, "android/net/Uri");
  if (!uri)
    goto failure;
  jmethodID parse_uri = (*env)->GetStaticMethodID(
      env, uri, "parse", "(Ljava/lang/String;)Landroid/net/Uri;");
  if (!parse_uri)
    goto failure;
  jstring input = (*env)->NewStringUTF(env, "otpauth://totp/AXE%20Test");
  if (!input)
    goto failure;
  jobject parsed = (*env)->CallStaticObjectMethod(env, uri, parse_uri, input);
  if (!parsed || (*env)->ExceptionCheck(env))
    goto failure;
  const char *names[] = {"getScheme", "getHost", "getLastPathSegment"};
  const char *expected[] = {"otpauth", "totp", "AXE Test"};
  for (int i = 0; i < 3; i++) {
    jmethodID get =
        (*env)->GetMethodID(env, uri, names[i], "()Ljava/lang/String;");
    if (!get)
      goto failure;
    jstring text = (*env)->CallObjectMethod(env, parsed, get);
    if (!text || (*env)->ExceptionCheck(env))
      goto failure;
    const char *value = (*env)->GetStringUTFChars(env, text, NULL);
    if (!value)
      goto failure;
    int error = __builtin_strcmp(value, expected[i]);
    (*env)->ReleaseStringUTFChars(env, text, value);
    if (error)
      goto failure;
  }
  const char framework_ok[] = "AXE_FRAMEWORK_OK android.net.Uri\n";
  write(1, framework_ok, sizeof framework_ok - 1);
  // Load release DEX with a separate application loader. Never add app
  // classes to the trusted Android boot class path.
  jclass path_loader = (*env)->FindClass(env, "dalvik/system/PathClassLoader");
  if (!path_loader)
    goto failure;
  jmethodID ctor =
      (*env)->GetMethodID(env, path_loader, "<init>",
                          "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V");
  if (!ctor)
    goto failure;
  jstring apk = (*env)->NewStringUTF(env, profile ? profiles[profile].apk : paths[0]);
  if (!apk)
    goto failure;
  jstring search = game ? (*env)->NewStringUTF(env,"/system/lib64") : twofas ? (*env)->NewStringUTF(env,
      "/system/app/AXEStore2/AXEStore2.apk!/lib/x86_64") : NULL;
  if ((twofas || game) && !search) goto failure;
  jobject loader = (*env)->NewObject(env, path_loader, ctor, apk, search, NULL);
  if (!loader || (*env)->ExceptionCheck(env))
    goto failure;
  jmethodID load = (*env)->GetMethodID(env, path_loader, "loadClass",
                                       "(Ljava/lang/String;)Ljava/lang/Class;");
  if (!load)
    goto failure;
  if (game) {
    // Android installs the app loader on the main thread. GL workers inherit
    // it and use getResourceAsStream to resolve classpath entries in the APK.
    jclass thread_type = (*env)->FindClass(env, "java/lang/Thread");
    if (!thread_type) goto failure;
    jmethodID current = (*env)->GetStaticMethodID(env, thread_type, "currentThread",
                                                 "()Ljava/lang/Thread;");
    if (!current) goto failure;
    jobject main = (*env)->CallStaticObjectMethod(env, thread_type, current);
    if (!main || (*env)->ExceptionCheck(env)) goto failure;
    jmethodID set_loader = (*env)->GetMethodID(env, thread_type, "setContextClassLoader",
                                               "(Ljava/lang/ClassLoader;)V");
    if (!set_loader) goto failure;
    (*env)->CallVoidMethod(env, main, set_loader, loader);
    if ((*env)->ExceptionCheck(env)) goto failure;
  }
  // Constructor-only compatibility probes stop before application attach.
  // Never reuse the Aegis resources, profile or vault for another app.
  if (profile && !twofas && !game) {
    jobject instances[2];
    if (!check_constructors(env, loader, load, instances, profiles[profile].classes))
      goto failure;
    const char milestone[]="AXE_APP_CONSTRUCTORS_OK\n";
    write(1,milestone,sizeof milestone-1);
    _exit(0);
  }
  jobject account = NULL;
  if (diagnostic) {
    jstring name =
        (*env)->NewStringUTF(env, "com.beemdevelopment.aegis.otp.TotpInfo");
    if (!name)
      goto failure;
    jclass totp = (*env)->CallObjectMethod(env, loader, load, name);
    if (!totp || (*env)->ExceptionCheck(env))
      goto failure;
    jmethodID create = (*env)->GetMethodID(env, totp, "<init>", "([B)V");
    if (!create)
      goto failure;
    jmethodID get_otp =
        (*env)->GetMethodID(env, totp, "getOtp", "(J)Ljava/lang/String;");
    if (!get_otp)
      goto failure;

    // RFC 6238, Appendix B. Aegis defaults to six digits.
    const jbyte vector[] = "12345678901234567890";
    jbyteArray seed = (*env)->NewByteArray(env, sizeof vector - 1);
    if (!seed)
      goto failure;
    (*env)->SetByteArrayRegion(env, seed, 0, sizeof vector - 1, vector);
    if ((*env)->ExceptionCheck(env))
      goto failure;
    account = (*env)->NewObject(env, totp, create, seed);
    if (!account || (*env)->ExceptionCheck(env))
      goto failure;
    const char loaded[] = "AXE_AEGIS_LOADED TotpInfo\n";
    write(1, loaded, sizeof loaded - 1);
    jstring code = (*env)->CallObjectMethod(env, account, get_otp, (jlong)59);
    if (!code || (*env)->ExceptionCheck(env))
      goto failure;
    const char *digits = (*env)->GetStringUTFChars(env, code, NULL);
    if (!digits)
      goto failure;
    int mismatch = __builtin_strcmp(digits, "287082");
    (*env)->ReleaseStringUTFChars(env, code, digits);
    if (mismatch)
      goto failure;
    const char aegis_ok[] = "AXE_AEGIS_TOTP_OK RFC6238\n";
    write(1, aegis_ok, sizeof aegis_ok - 1);
  }
  jobject objects[2], file = NULL, key = NULL;
  if ((!twofas && !game && !check_vault(env, loader, load, account, &file, &key)) ||
      !check_constructors(env, loader, load, objects, profiles[profile].classes))
    goto failure;
  jobject thread = check_activity_thread(env);
  if (!thread || !check_assets(env) || !check_registry(env) ||
      !check_system_resources(env) || !check_context(env, thread) ||
      !check_application(env, thread, loader, objects) ||
      !check_startup(env, thread, objects[0]) ||
      !attach_activity(env, thread, objects[0], objects[1], file, key, NULL))
    goto failure;
#endif
  _exit(0);
#ifdef AXE_AEGIS
failure:
  if ((*env)->ExceptionCheck(env))
    (*env)->ExceptionDescribe(env);
  _exit(8);
#endif
}
