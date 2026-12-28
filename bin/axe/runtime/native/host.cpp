// What Java code of AXE asks for, and the start of this library.
#include "decoded.h"
#include "host.h"
#include "attach.h"
#include "binder.h"
#include "partner.h"
#include "camera.h"
#include "display.h"
#include "copies.h"
#include "images.h"
#include "library.h"
#include "process.h"
#include "queue.h"
#include "services.h"
#include "sound.h"
#include "stream.h"
#include "textures.h"
#include "transactions.h"
#include "prepared.h"

#include <android/log.h>
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>

#include <vector>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "AXE", __VA_ARGS__)

namespace axe {
JavaVM *vm;

jlong zero() { return 0; }

void bind(JNIEnv *e, const char *name, const std::vector<JNINativeMethod> &methods) {
  jclass c = e->FindClass(name);
  for (auto &m : methods) if (e->RegisterNatives(c, &m, 1)) {
    e->ExceptionClear();
    LOG("cannot replace %s.%s", name, m.name);
  }
}
void stub(JNIEnv *e, jclass, jclass type, jstring name, jstring sig) {
  const char *n = e->GetStringUTFChars(name, nullptr), *s = e->GetStringUTFChars(sig, nullptr);
  JNINativeMethod m = {n, s, (void *)zero};
  if (e->RegisterNatives(type, &m, 1)) e->ExceptionClear();
  e->ReleaseStringUTFChars(name, n);
  e->ReleaseStringUTFChars(sig, s);
}

// The framework may have created its registries before the replacements above
// were installed. Point them at the matching release functions.
void redirect(JNIEnv *e, const char *name, void (*f)(void *)) {
  jclass c = e->FindClass(name), k = e->FindClass("java/lang/Class"), fc = e->FindClass("java/lang/reflect/Field");
  jclass rc = e->FindClass("libcore/util/NativeAllocationRegistry");
  auto fields = (jobjectArray)e->CallObjectMethod(c, e->GetMethodID(k, "getDeclaredFields", "()[Ljava/lang/reflect/Field;"));
  jmethodID type = e->GetMethodID(fc, "getType", "()Ljava/lang/Class;"), mods = e->GetMethodID(fc, "getModifiers", "()I");
  for (jsize i = 0; i < e->GetArrayLength(fields); i++) {
    jobject field = e->GetObjectArrayElement(fields, i);
    if (!e->IsSameObject(e->CallObjectMethod(field, type), rc) || !(e->CallIntMethod(field, mods) & 8)) continue;
    jobject r = e->GetStaticObjectField(c, e->FromReflectedField(field));
    if (r) e->SetLongField(r, e->GetFieldID(rc, "freeFunction", "J"), (jlong)f);
  }
}

void host_bind(JNIEnv *e, jclass) {
  bind_queues(e);
  bind_transactions(e);
}

template <class F> F find(const char *library, const char *name) {
  void *h = dlopen(library, RTLD_NOW);
  return h ? (F)dlsym(h, name) : nullptr;
}
jobject host_token(JNIEnv *e, jclass) {
  using Make = void *(*)(const void *, void *);
  auto define = find<const void *(*)(const char *, void *(*)(void *), void (*)(void *), int (*)(void *, uint32_t, const void *, void *))>("libbinder_ndk.so", "AIBinder_Class_define");
  auto make = find<Make>("libbinder_ndk.so", "AIBinder_new");
  auto java = find<jobject (*)(JNIEnv *, void *)>("libbinder_ndk.so", "AIBinder_toJavaBinder");
  auto drop = find<void (*)(void *)>("libbinder_ndk.so", "AIBinder_decStrong");
  if (!define || !make || !java || !drop) { LOG("no tokens"); return nullptr; }
  static const void *type = define("android.view.IApplicationToken", [](void *) -> void * { return nullptr; }, [](void *) {},
                                   [](void *, uint32_t, const void *, void *) { return -EBADMSG; });
  void *binder = make(type, nullptr);
  jobject token = java(e, binder);  // This holds it from now on.
  drop(binder);
  return token;
}
// Keep an object of this process and tell its address to `offer`.
void offered(JNIEnv *e, jobject object, void (*offer)(uint64_t, uint64_t)) {
  auto native = find<void *(*)(void **, JNIEnv *, jobject)>("libandroid_runtime.so", "_ZN7android20ibinderForJavaObjectEP7_JNIEnvP8_jobject");
  auto local = find<void *(*)(void *)>("libbinder.so", "_ZN7android7BBinder11localBinderEv");
  auto weak = find<void *(*)(const void *)>("libutils.so", "_ZNK7android7RefBase11getWeakRefsEv");
  auto hold = find<void (*)(const void *, const void *)>("libutils.so", "_ZNK7android7RefBase9incStrongEPKv");
  if (!native || !local || !weak || !hold) return;
  void *binder = nullptr;
  native(&binder, e, object);
  if (!binder) return;
  // RefBase is a virtual base, its place is in the table of functions.
  auto base = [](void *o) { return (char *)o + (*(ptrdiff_t **)o)[-3]; };
  hold(base(binder), nullptr);
  offer((uint64_t)weak(base(binder)), (uint64_t)binder);
}
// To the other processes of the app, and to other containers.
void host_offer(JNIEnv *e, jclass, jobject object) { offered(e, object, axe_binder_root); }
void host_offer_peers(JNIEnv *e, jclass, jobject object) { offered(e, object, axe_binder_peer_root); }

jobject proxy_of(JNIEnv *e, int handle) {
  if (handle < 0) return nullptr;
  auto state = find<void (*)(void **)>("libbinder.so", "_ZN7android12ProcessState4selfEv");
  auto proxy = find<void (*)(void **, void *, int)>("libbinder.so", "_ZN7android12ProcessState23getStrongProxyForHandleEi");
  auto java = find<jobject (*)(JNIEnv *, void *const *)>("libandroid_runtime.so", "_ZN7android20javaObjectForIBinderEP7_JNIEnvRKNS_2spINS_7IBinderEEE");
  auto mark = find<void (*)(void *)>("libbinder.so", "_ZN7android8internal9Stability19markCompilationUnitEPNS_7IBinderE");
  if (!state || !proxy || !java || !mark) return nullptr;
  void *process = nullptr, *binder = nullptr;
  state(&process);
  proxy(&binder, process, handle);
  if (!binder) return nullptr;
  mark(binder);  // An object that did not come in a parcel says nothing about its stability.
  return java(e, &binder);
}
// What the first process offers. Null in that process.
jobject host_parent(JNIEnv *e, jclass) { return proxy_of(e, axe_binder_parent()); }
// What another container offers, through this socket.
jobject host_peer(JNIEnv *e, jclass, jint fd, jint user) { return proxy_of(e, axe_binder_connect(fd, user)); }
// The C library asks the name server itself, there is no daemon for it.
void host_network(JNIEnv *, jclass, jint server) {
  using Set = int (*)(unsigned, const char **, int, const char *, const void *);
  static const auto set = (Set)dlsym(RTLD_DEFAULT, "_resolv_set_nameservers_for_net");
  char text[16], number[16];
  const auto *b = (const unsigned char *)&server;
  snprintf(text, sizeof text, "%u.%u.%u.%u", b[0], b[1], b[2], b[3]);
  snprintf(number, sizeof number, "%d", server);
  setenv("AXE_NETWORK", number, 1);  // for processes that start later
  const char *servers[] = {text};
  // Without a network an app names 0, with one that of Network_.
  for (unsigned net : {0u, 100u}) if (set) set(net, servers, server ? 1 : 0, "", nullptr);
}

std::string bytes(JNIEnv *e, jbyteArray a) {
  std::string s(a ? e->GetArrayLength(a) : 0, 0);
  if (a) e->GetByteArrayRegion(a, 0, s.size(), (jbyte *)s.data());
  return s;
}
void host_restart(JNIEnv *e, jclass, jboolean wanted, jint w, jint h, jbyteArray request) {
  axe_restart(wanted, w, h, bytes(e, request));
}
jboolean host_order(JNIEnv *e, jclass, jbyteArray request) { return axe_order(bytes(e, request)); }
jbyteArray host_ordered(JNIEnv *e, jclass) {
  const std::string s = axe_ordered();
  jbyteArray a = s.empty() ? nullptr : e->NewByteArray(s.size());
  if (a) e->SetByteArrayRegion(a, 0, s.size(), (const jbyte *)s.data());
  return a;
}
}  // namespace axe

using namespace axe;

JavaVM *axe_vm() { return vm; }
extern "C" __attribute__((visibility("default"))) jint JNI_OnLoad(JavaVM *v, void *) {
  keep_log();
  vm = v;
  axe_attach(v);
  JNIEnv *e;
  if (v->GetEnv((void **)&e, JNI_VERSION_1_6)) return -1;
  axe_images(e);
  axe_decoded(e);
  axe_camera(e);
  axe_textures(e);
  axe_copies(e);
  axe_library(e);
  bind(e, "org/anyos/axe/Host", {
      {"bind", "()V", (void *)host_bind},
      {"stub", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;)V", (void *)stub},
      {"connect", "()Z", (void *)host_connect},
      {"attach", "(I)V", (void *)host_attach},
      {"detach", "()V", (void *)host_detach},
      {"next", "()[J", (void *)host_next},
      {"send", "(I[B)V", (void *)host_send},
      {"size", "(II)V", (void *)host_size},
      {"setRoot", "(J)V", (void *)host_root},
      {"token", "()Landroid/os/IBinder;", (void *)host_token},
      {"offer", "(Landroid/os/IBinder;)V", (void *)host_offer},
      {"parent", "()Landroid/os/IBinder;", (void *)host_parent},
      {"offerPeers", "(Landroid/os/IBinder;)V", (void *)host_offer_peers},
      {"peer", "(II)Landroid/os/IBinder;", (void *)host_peer},
      {"spawn", "(Ljava/lang/String;ZZ)I", (void *)host_spawn},
      {"front", "(I)V", (void *)host_front},
      {"network", "(I)V", (void *)host_network},
      {"mayRecord", "(Z)V", (void *)+[](JNIEnv *, jclass, jboolean yes) { axe_may_record(yes); }},
      {"prepared", "()Z", (void *)+[](JNIEnv *, jclass) -> jboolean { return axe_prepared(); }},
      {"order", "([B)Z", (void *)host_order},
      {"ordered", "()[B", (void *)host_ordered},
      {"restart", "(ZII[B)V", (void *)host_restart}});
  axe_partner_register(e, e->FindClass("org/anyos/axe/Host"));
  return e->ExceptionCheck() ? -1 : JNI_VERSION_1_6;
}
