// Local Binder objects for the optional Android 14 ActivityThread probe.
// These handles are owned by Java's NativeAllocationRegistry. They are
// AIBinder pointers specific to this probe, incompatible with the private
// holder class in libandroid_runtime. Do not mix the two registrations.
// Only lifecycle and ping are supported. No remote Java dispatch yet.
#include <linux/errno.h>
typedef struct AIBinder AIBinder;
typedef struct AIBinder_Class AIBinder_Class;
typedef struct AParcel AParcel;
extern AIBinder_Class *AIBinder_Class_define(
    const char *, void *(*)(void *), void (*)(void *),
    int32_t (*)(AIBinder *, uint32_t, const AParcel *, AParcel *));
extern AIBinder *AIBinder_new(const AIBinder_Class *, void *);
extern void AIBinder_decStrong(AIBinder *);
extern int32_t AIBinder_ping(AIBinder *);
extern bool AIBinder_isRemote(const AIBinder *);
static AIBinder_Class *local_class;
static atomic_int owner_count;
static void *local_create(void *state) {
  atomic_fetch_add(&owner_count, 1);
  return state;
}
static void local_destroy(void *state) { atomic_fetch_sub(&owner_count, 1); }
static int32_t local_transact(AIBinder *b, uint32_t code, const AParcel *in,
                              AParcel *out) {
  return -EBADMSG;
}
static void release_local(void *p) { AIBinder_decStrong(p); }
static jlong finalizer(JNIEnv *env, jclass c) {
  return (jlong)(intptr_t)release_local;
}
static jlong local_holder(JNIEnv *env, jclass c) {
  AIBinder *obj = AIBinder_new(local_class, local_class);
  if (!obj) {
    exception(env, "java/lang/OutOfMemoryError", "Binder allocation failed");
    return 0;
  }
  return (jlong)(intptr_t)obj;
}
// Android marks these methods CriticalNative. Register the real NDK
// calling identity entry points without JNI wrapper arguments.
extern int AIBinder_getCallingPid(void);
extern unsigned AIBinder_getCallingUid(void);
extern void *ax_ipc_self(void) __asm__("_ZN7android14IPCThreadState4selfEv");
extern void
ax_flush(void *) __asm__("_ZN7android14IPCThreadState13flushCommandsEv");
extern jlong
ax_clear(void *) __asm__("_ZN7android14IPCThreadState20clearCallingIdentityEv");
extern void ax_restore(void *, jlong) __asm__(
    "_ZN7android14IPCThreadState22restoreCallingIdentityEl");
static void flush(JNIEnv *e, jclass c) { ax_flush(ax_ipc_self()); }
static jlong clear(void) { return ax_clear(ax_ipc_self()); }
static void restore(jlong token) { ax_restore(ax_ipc_self(), token); }

extern void ax_set_policy(void *, jint) __asm__(
    "_ZN7android14IPCThreadState19setStrictModePolicyEi");
extern jint ax_get_policy(void *) __asm__(
    "_ZNK7android14IPCThreadState19getStrictModePolicyEv");
static void set_policy(jint mask) { ax_set_policy(ax_ipc_self(), mask); }
static jint get_policy(void) { return ax_get_policy(ax_ipc_self()); }
static int register_local(JNIEnv *env) {
  local_class = AIBinder_Class_define("org.anyos.axe.LocalBinder", local_create,
                                      local_destroy, local_transact);
  if (!local_class)
    return 0;
  AIBinder *obj = AIBinder_new(local_class, local_class);
  if (!obj)
    return 0;
  int ok = !AIBinder_isRemote(obj) && !AIBinder_ping(obj) &&
           atomic_load(&owner_count) == 1;
  AIBinder_decStrong(obj);
  if (!ok || atomic_load(&owner_count))
    return 0;
  const char done[] = "AXE_BINDER_NDK_OK local lifecycle and ping\n";
  write(1, done, sizeof done - 1);
  if (twofas || game) {
    // Parcel.writeStrongBinder requires the Binder class globals and
    // JavaBBinderHolder owned by this exact libandroid_runtime build.
    extern int binder(JNIEnv *) __asm__("_Z26register_android_os_BinderP7_JNIEnv");
    return binder(env) == 0 && !(*env)->ExceptionCheck(env);
  }
  JNINativeMethod methods[] = {
      {"setThreadStrictModePolicy", "(I)V", set_policy},
      {"getThreadStrictModePolicy", "()I", get_policy},
      {"flushPendingCommands", "()V", flush},
      {"clearCallingIdentity", "()J", clear},
      {"restoreCallingIdentity", "(J)V", restore},
      {"getCallingPid", "()I", AIBinder_getCallingPid},
      {"getCallingUid", "()I", AIBinder_getCallingUid},
      {"getNativeBBinderHolder", "()J", (void *)local_holder},
      {"getNativeFinalizer", "()J", (void *)finalizer}};
  jclass c = (*env)->FindClass(env, "android/os/Binder");
  return c &&
         (*env)->RegisterNatives(env, c, methods,
                                 sizeof methods / sizeof methods[0]) == JNI_OK;
}
static jobject check_activity_thread(JNIEnv *env) {
  if (!register_local(env))
    return 0;
  jclass at = (*env)->FindClass(env, "android/app/ActivityThread");
  if (!at)
    return 0;
  jmethodID ctor_at = (*env)->GetMethodID(env, at, "<init>", "()V");
  if (!ctor_at)
    return 0;
  jobject thread = (*env)->NewObject(env, at, ctor_at);
  if (!thread || (*env)->ExceptionCheck(env))
    return 0;
  if (!twofas && !game && atomic_load(&owner_count) <= 0)
    return 0;
  const char tm[] = "AXE_ACTIVITY_THREAD_OK\n";
  write(1, tm, sizeof tm - 1);
  return thread;
}
