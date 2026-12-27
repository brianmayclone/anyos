// The interface Android calls: see art/libnativebridge.
#include "bridge.h"

#include <csignal>
#include <cstring>
#include <dlfcn.h>
#include <jni.h>

namespace {

struct Values { const char *arch, *abi, *second_abi; const char** abis; int count; };
struct Runtime {
  const char* (*method_shorty)(JNIEnv*, jmethodID);
  uint32_t (*method_count)(JNIEnv*, jclass);
  uint32_t (*methods)(JNIEnv*, jclass, JNINativeMethod*, uint32_t);
};
struct Namespace { std::string name; };

// ART asks before the framework is ready. Main describes the device to the app.
const Values values{};

bool handles(const std::string& path) { return path.find("/arm64") != std::string::npos; }

const Runtime* runtime;
bool initialize(const Runtime* r, const char*, const char*) {
  runtime = r;
  return true;
}
void* load(const char* path, int) { return load_library(path); }

// Android asks for functions of a library on a thread of Java.
void prepare_java() {
  static bool done;
  JavaVM* vm;
  JNIEnv* env;
  jsize count = 0;
  if (done || !runtime) return;
  void* helper = dlopen("libnativehelper.so", RTLD_NOW);
  const auto created = reinterpret_cast<decltype(&JNI_GetCreatedJavaVMs)>(helper ? dlsym(helper, "JNI_GetCreatedJavaVMs") : nullptr);
  if (!created || created(&vm, 1, &count) || !count || vm->GetEnv(reinterpret_cast<void**>(&env), JNI_VERSION_1_6)) return;
  add_jni(env, reinterpret_cast<const char* (*)(void*, void*)>(runtime->method_shorty));
  done = true;
}

void* trampoline(void* handle, const char* name, const char* shorty, uint32_t) {
  const u64 function = find_symbol(static_cast<Library*>(handle), name);
  if (!function) return nullptr;
  prepare_java();
  return callable(function, shorty);
}

bool supported(const char* path) { return path && handles(path); }

const Values* environment(const char*) { return &values; }
bool compatible(uint32_t version) { return version <= 6; }

bool on_fault(int signal, siginfo_t* info, void* context) {
  if (enter_guest_fault(signal, info, context)) return true;
  if (guest_fault(signal, info, context)) return true;
  report_fault(info->si_addr);
  return false;
}
using Handler = bool (*)(int, siginfo_t*, void*);
Handler signal_handler(int signal) { return signal == SIGSEGV ? on_fault : nullptr; }

int unload(void*) { return 0; }
const char* get_error() { return load_error(); }

bool path_supported(const char* paths) { return paths && handles(paths); }
bool anonymous_namespace(const char*, const char*) { return true; }

Namespace* create_namespace(const char* name, const char* paths, const char* defaults, uint64_t, const char*, Namespace*) {
  for (const char* p : {paths, defaults}) if (p) add_search_path(p);
  return new Namespace{name ? name : ""};
}

bool link_namespaces(Namespace*, Namespace*, const char*) { return true; }
void* load_extended(const char* path, int, Namespace*) { return load_library(path); }
Namespace* vendor_namespace() { return nullptr; }
Namespace* exported_namespace(const char* name) {
  static Namespace system{"system"};
  return &system;
}
void before_fork() {}

}  // namespace

struct Interface {
  uint32_t version = 6;
  bool (*initialize)(const Runtime*, const char*, const char*) = ::initialize;
  void* (*load)(const char*, int) = ::load;
  void* (*trampoline)(void*, const char*, const char*, uint32_t) = ::trampoline;
  bool (*supported)(const char*) = ::supported;
  const Values* (*environment)(const char*) = ::environment;
  bool (*compatible)(uint32_t) = ::compatible;
  Handler (*signal_handler)(int) = ::signal_handler;
  int (*unload)(void*) = ::unload;
  const char* (*error)() = get_error;
  bool (*path_supported)(const char*) = ::path_supported;
  bool (*anonymous)(const char*, const char*) = anonymous_namespace;
  Namespace* (*create)(const char*, const char*, const char*, uint64_t, const char*, Namespace*) = create_namespace;
  bool (*link)(Namespace*, Namespace*, const char*) = link_namespaces;
  void* (*load_extended)(const char*, int, Namespace*) = ::load_extended;
  Namespace* (*vendor)() = vendor_namespace;
  Namespace* (*exported)(const char*) = exported_namespace;
  void (*before_fork)() = ::before_fork;
};
extern "C" [[gnu::visibility("default")]] const Interface NativeBridgeItf;
const Interface NativeBridgeItf;
