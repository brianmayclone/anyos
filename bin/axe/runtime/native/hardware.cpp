#include "hidl.h"

#include <android/log.h>
#include <dlfcn.h>
#include <errno.h>
#include <sched.h>
#include <stddef.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <functional>
#include <map>
#include <mutex>
#include <new>
#include <string>
#include <thread>

// Hardware services. The software codecs run in this process, too; Android's
// own registration publishes them here.
static std::recursive_mutex hardware_lock;
static std::map<std::string, void *> &hardware() { static auto *m = new std::map<std::string, void *>; return *m; }
// Android registers its codecs in a process of their own, which then only serves requests.
static thread_local bool registering;
V void serve_binder() __asm__("ABinderProcess_joinThreadPool");
void serve_binder() {
  static const auto next = (void (*)())symbol("libbinder_ndk.so", "ABinderProcess_joinThreadPool");
  if (!registering && next) next();
}
V void serve_hardware() __asm__("_ZN7android8hardware17joinRpcThreadpoolEv");
void serve_hardware() {
  static const auto next = (void (*)())symbol("libhidlbase.so", "_ZN7android8hardware17joinRpcThreadpoolEv");
  if (!registering && next) next();
}
V int hardware_register(void **base, const std::string &name) __asm__("_ZN7android8hardware7details25registerAsServiceInternalERKNS_2spINS_4hidl4base4V1_05IBaseEEERKNSt3__112basic_stringIcNSA_11char_traitsIcEENSA_9allocatorIcEEEE");
int hardware_register(void **base, const std::string &name) {
  std::lock_guard g(hardware_lock);
  hold(*base);
  hardware()[name] = *base;
  return 0;
}
V void **hardware_get(void **out, const std::string &type, const std::string &name, bool, bool)
    __asm__("_ZN7android8hardware7details21getRawServiceInternalERKNSt3__112basic_stringIcNS2_11char_traitsIcEENS2_9allocatorIcEEEESA_bb");
void **hardware_get(void **out, const std::string &type, const std::string &name, bool, bool) {
  *out = nullptr;
  std::lock_guard g(hardware_lock);
  if (type == "android.hardware.audio@7.1::IDevicesFactory") {
    static void *factory = [] {
      // Apps have no search path for the libraries of a driver. Loaded ones are found by name.
      for (const char *part : {"common@7.0", "effect@7.0", "@7.0", "common@7.0-enums", "common@7.0-util", "@7.0-util",
                               "libtinyalsav2", "@7.1", "common@7.1-enums", "common@7.1-util", "@7.1-util", "libmediautils_vendor",
                               "hw/android.hardware.audio.legacy@7.1-impl.ranchu"}) {
        std::string file = part;
        if (!file.starts_with("lib") && !file.starts_with("hw/")) file = (file[0] == '@' ? "android.hardware.audio" : "android.hardware.audio.") + file;
        if (!dlopen(("/vendor/lib64/" + file + ".so").c_str(), RTLD_NOW))
          __android_log_print(ANDROID_LOG_ERROR, "AXE", "audio driver: %s", dlerror());
      }
      auto make = (void *(*)(const char *))symbol("/vendor/lib64/hw/android.hardware.audio@7.1-impl.ranchu.so", "HIDL_FETCH_IDevicesFactory");
      // The driver names its other half relative to the root, but apps change
      // their folder. A thread can have a folder of its own.
      void *made = nullptr;
      if (make) std::thread([&] {
        if (unshare(CLONE_FS) || chdir("/")) __android_log_print(ANDROID_LOG_ERROR, "AXE", "audio driver: %s", strerror(errno));
        made = make("default");
      }).join();
      return made;
    }();
    if ((*out = factory)) hold(factory);
    return out;
  }
  if (type == "android.hardware.audio.effect@7.0::IEffectsFactory" || type == "android.hidl.memory@1.0::IMapper") {
    if ((*out = type.ends_with("IMapper") ? memory_mapper() : effects_factory())) hold(*out);
    return out;
  }
  if (!type.starts_with("android.hardware.media.c2@")) return out;
  static bool started;  // Registration itself looks for an existing service.
  if (!started) {
    started = true;
    auto start = (void (*)())symbol("libmedia_codecserviceregistrant.so", "RegisterCodecServices");
    registering = true;
    if (start) start();
    registering = false;
  }
  if ((*out = hardware()[name])) hold(*out);
  return out;
}
// The list of hardware services. Only one method is in use: the names under
// which codecs are registered.
static void *method_unknown(void *out) {
  __android_log_print(ANDROID_LOG_WARN, "AXE", "AXE_UNIMPLEMENTED method of a hardware service");
  return memset(out, 0, sizeof(hidl_status));
}
void *hidl_object(hidl_table &table, int slot, void *method) {
  for (auto &unknown : table.slots) unknown = (void *)method_unknown;
  table.slots[0] = (void *)offsetof(connection, base);
  table.slots[1] = table.slots[2] = nullptr;
  table.slots[3 + slot] = method;
  auto *c = new connection{table.slots + 3, nullptr, {}};
  ref_init(c->base);
  hold(c);
  return c;
}
static hidl_status *manifest_names(hidl_status *out, void *, const hidl_text *type, std::function<void(const hidl_list &)> &found) {
  static const hidl_text software = {"software", 8, false};
  hidl_list names = {&software, strstr(type->data, "android.hardware.media.c2@") ? 1u : 0u, false};
  found(names);
  return new (out) hidl_status{};
}
struct hidl_transport : hidl_status { uint8_t value; };
static hidl_transport *manifest_transport(hidl_transport *out, void *, const hidl_text *, const hidl_text *) {
  new (out) hidl_transport{};
  out->value = 1;  // Served by a process, as the codecs expect it.
  return out;
}
V void **manifest(void **out) __asm__("_ZN7android4hidl7manager4V1_215IServiceManager10getServiceERKNSt3__112basic_stringIcNS4_11char_traitsIcEENS4_9allocatorIcEEEEb");
void **manifest(void **out) {
  static hidl_table table;
  static void *list = hidl_object(table, 25, (void *)manifest_names);
  table.slots[3 + 15] = (void *)manifest_transport;
  hold(list);
  *out = list;
  return out;
}
V void **manifest_default(void **out) __asm__("_ZN7android8hardware24defaultServiceManager1_2Ev");
void **manifest_default(void **out) { return manifest(out); }
V void **manifest_old(void **out) __asm__("_ZN7android4hidl7manager4V1_015IServiceManager10getServiceERKNSt3__112basic_stringIcNS4_11char_traitsIcEENS4_9allocatorIcEEEEb");
void **manifest_old(void **out) { return manifest(out); }

// Codec buffers normally come from a kernel heap for devices.
V int heap_alloc(void *, const std::string &, size_t size, unsigned, size_t) __asm__("_ZN15BufferAllocator5AllocERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEEmjm");
int heap_alloc(void *, const std::string &, size_t size, unsigned, size_t) {
  int fd = syscall(__NR_memfd_create, "codec", 1);
  if (fd >= 0 && ftruncate(fd, size)) { close(fd); return -ENOMEM; }
  return fd < 0 ? -errno : fd;
}
V int heap_sync(void *, unsigned, bool, int, void *, void *) __asm__("_ZN15BufferAllocator6DoSyncEjb8SyncTypeRKNSt3__18functionIFiiiPvEEES3_");
int heap_sync(void *, unsigned, bool, int, void *, void *) { return 0; }
V int heap_begin(void *, unsigned, int, void *, void *) __asm__("_ZN15BufferAllocator12CpuSyncStartEj8SyncTypeRKNSt3__18functionIFiiiPvEEES3_");
int heap_begin(void *, unsigned, int, void *, void *) { return 0; }
V int heap_end(void *, unsigned, int, void *, void *) __asm__("_ZN15BufferAllocator10CpuSyncEndEj8SyncTypeRKNSt3__18functionIFiiiPvEEES3_");
int heap_end(void *, unsigned, int, void *, void *) { return 0; }

// Every codec belongs to this app, so all requests have equal priority.
V bool process_priority(void *, int, int *out) __asm__("_ZN7android11ProcessInfo11getPriorityEiPi");
bool process_priority(void *, int, int *out) { *out = 0; return true; }
