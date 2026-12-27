#include "hidl.h"

#include <android/log.h>
#include <dlfcn.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <functional>

// Equalizer, bass, reverb, loudness and the other effects of Android. The mixer
// asks for them as a hardware service. Its implementation is a library.
void *effects_factory() {
  static void *factory = [] {
    // Apps have no search path for these libraries. Loaded ones are found by name.
    for (const char *part : {"android.hardware.audio.common@7.0", "android.hardware.audio.effect@7.0", "android.hardware.audio.common@7.0-enums",
                             "android.hardware.audio.common@7.0-util", "android.hardware.audio.effect@7.0-util", "libeffects"})
      if (!dlopen(("/vendor/lib64/" + std::string(part) + ".so").c_str(), RTLD_NOW))
        __android_log_print(ANDROID_LOG_ERROR, "AXE", "sound effects: %s", dlerror());
    auto make = (void *(*)(const char *))symbol("/vendor/lib64/hw/android.hardware.audio.effect@7.0-impl.so", "HIDL_FETCH_IEffectsFactory");
    return make ? make("default") : nullptr;
  }();
  return factory;
}

void *memory_mapper() {
  static void *mapper = [] {
    auto make = (void *(*)(const char *))symbol("/system/lib64/hw/android.hidl.memory@1.0-impl.so", "HIDL_FETCH_IMapper");
    return make ? make("ashmem") : nullptr;
  }();
  return mapper;
}

V void **audio_effects(void **out) __asm__("_ZN7android26EffectsFactoryHalInterface6createEv");
void **audio_effects(void **out) {
  auto make = (void *(*)())symbol("libaudiohal@7.0.so", "createIEffectsFactory");
  if ((*out = make ? make() : nullptr)) hold(*out);
  return out;
}

// Memory for the sound comes from a service on a device.
static hidl_status *allocate(hidl_status *out, void *, uint64_t size, std::function<void(bool, const hidl_memory &)> &done) {
  const int fd = syscall(__NR_memfd_create, "sound", 1);
  const bool good = fd >= 0 && !ftruncate(fd, size);
  const int handle[] = {3 * sizeof(int), 1, 0, fd};  // Its size, files, numbers and the file itself.
  done(good, good ? hidl_memory{handle, false, size, {"ashmem", 6, false}} : hidl_memory{nullptr, false, 0, {"", 0, false}});
  if (fd >= 0) close(fd);  // The receiver has its own copy.
  return new (out) hidl_status{};
}
V void **allocator(void **out, const std::string &, bool) __asm__("_ZN7android4hidl9allocator4V1_010IAllocator10getServiceERKNSt3__112basic_stringIcNS4_11char_traitsIcEENS4_9allocatorIcEEEEb");
void **allocator(void **out, const std::string &, bool) {
  static hidl_table table;
  static void *service = hidl_object(table, 13, (void *)allocate);
  hold(*out = service);
  return out;
}
