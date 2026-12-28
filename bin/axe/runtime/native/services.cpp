#include "services.h"

#include <android/log.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <unistd.h>

#include <condition_variable>
#include <map>
#include <mutex>
#include <string>
#include <thread>

// Native services. Those an app needs run inside its own process and start with
// their first lookup. No other process will ever publish one, so every other
// lookup ends at once.
extern "C" void binder_init(void *) __asm__("_ZN7android7BBinderC1Ev");
void hold(void *object) {  // RefBase is a virtual base; its offset precedes the virtual methods.
  ref_acquire((char *)object + (*(intptr_t **)object)[-3], object);
}
strong held(void *object) {
  if (object) hold(object);
  return strong(object);
}
void *symbol(const char *library, const char *name) {
  void *lib = dlopen(library, RTLD_NOW);
  void *s = lib ? dlsym(lib, name) : nullptr;
  if (!s) __android_log_print(ANDROID_LOG_ERROR, "AXE", "missing %s in %s: %s", name, library, dlerror());
  return s;
}
static void *create(const char *library, const char *constructor, size_t size) {
  auto init = (void (*)(void *))symbol(library, constructor);
  if (!init) return nullptr;
  void *object = calloc(1, size);
  init(object);
  return (char *)object + sizeof(void *);  // The Binder part follows the interface part.
}
// Never held while a service starts. Starting one takes locks of the media
// libraries, and holders of those look up services as well.
static std::mutex services_lock;
static std::condition_variable services_changed;
struct Service {
  void *binder = nullptr;
  pid_t starting = 0;  // The thread that does it.
};
static std::map<std::u16string, Service> &services() { static auto *m = new std::map<std::u16string, Service>; return *m; }
static void *services_find(const std::u16string &name) {
  std::lock_guard g(services_lock);
  auto i = services().find(name);
  return i == services().end() ? nullptr : i->second.binder;
}
static void publish(const char16_t *name, void *binder);
// Android's own mixer runs in this process. Its driver writes to ALSA, which
// anyOS connects to the mixer of the desktop.
// Clients hold a lock during the lookup, so each part starts by itself.
static void *start_mixer() {
  if (auto start = (void (*)())symbol("libaudioflinger.so", "_ZN7android12AudioFlinger11instantiateEv")) start();
  return services_find(u"media.audio_flinger");  // Published itself.
}
// The system server sets these on a device. The volume of an app is up to the desktop.
static void set_volumes() {
  auto range = (int (*)(int, int, int))symbol("libaudioclient.so", "_ZN7android11AudioSystem16initStreamVolumeE19audio_stream_type_tii");
  auto level = (int (*)(int, int, unsigned))symbol("libaudioclient.so", "_ZN7android11AudioSystem20setStreamVolumeIndexE19audio_stream_type_ti15audio_devices_t");
  auto ready = (int (*)())symbol("libaudioclient.so", "_ZN7android11AudioSystem11systemReadyEv");
  if (range && level) for (int stream = 0; stream <= 11; stream++) {
    range(stream, 0, 15);
    level(stream, 15, 0x40000000);  // Every device without its own value.
    level(stream, 15, 2);           // Speaker.
  }
  if (ready) ready();
}
V strong audio_devices() __asm__("_ZN7android26DevicesFactoryHalInterface6createEv");
strong audio_devices() {
  auto make = (void *(*)())symbol("libaudiohal@7.1.so", "createIDevicesFactory");
  return held(make ? make() : nullptr);
}

static void *start_service(const std::u16string &name) {
  // SurfaceFlinger's clients expect an object. A plain Binder object refuses
  // each request as unknown, which they handle.
  // The same goes for the camera service, whose callers would wait forever.
  if (name == u"SurfaceFlinger" || name == u"SurfaceFlingerAIDL" || name == u"media.camera" ||
      name == u"activity" || name == u"audio" || name == u"permission" || name == u"sensor_privacy") {
    void *b = calloc(1, 256);
    binder_init(b);
    return b;
  }
  if (name == u"media.audio_flinger") return start_mixer();
  if (name == u"media.audio_policy") {
    std::thread(set_volumes).detach();  // Waits until the policy is ready.
    return create("libaudiopolicyservice.so", "_ZN7android18AudioPolicyServiceC1Ev", 65536);
  }
  if (name == u"media.player") return create("libmediaplayerservice.so", "_ZN7android18MediaPlayerServiceC1Ev", 4096);
  if (name == u"media.extractor") return create("libmediaextractorservice.so", "_ZN7android21MediaExtractorServiceC1Ev", 4096);
  if (name == u"media.resource_manager") {  // Publishes itself.
    if (auto start = (void (*)())symbol("libresourcemanagerservice.so", "_ZN7android22ResourceManagerService11instantiateEv")) start();
  }
  return nullptr;
}
static void publish(const char16_t *name, void *binder) {
  if (binder) hold(binder);
  std::lock_guard g(services_lock);
  services()[name] = {binder, 0};
  services_changed.notify_all();
}
void lookup(void **out, const char16_t *name) {
  std::unique_lock g(services_lock);
  auto [i, first] = services().try_emplace(name);
  Service &service = i->second;  // Entries stay where they are.
  if (first) {
    service.starting = gettid();
    g.unlock();
    void *binder = start_service(name);
    if (binder && services_find(name) != binder) publish(name, binder);
    g.lock();
    service.starting = 0;
    services_changed.notify_all();
  }
  // A service that asks for itself while it starts gets nothing.
  services_changed.wait(g, [&] { return !service.starting || service.starting == gettid(); });
  if ((*out = service.binder)) hold(*out);
}
V int service_add(void *, const char16_t **name, void **binder, bool, int) __asm__("_ZN7android18ServiceManagerShim10addServiceERKNS_8String16ERKNS_2spINS_7IBinderEEEbi");
int service_add(void *, const char16_t **name, void **binder, bool, int) { publish(*name, *binder); return 0; }
#define LOOKUP(n, sym) V strong n(void *, const char16_t **name) __asm__(sym "ServiceERKNS_8String16E"); \
  strong n(void *, const char16_t **name) { void *found; lookup(&found, *name); return strong(found); }
LOOKUP(service_get, "_ZNK7android18ServiceManagerShim10get")
LOOKUP(service_check, "_ZNK7android18ServiceManagerShim12check")
LOOKUP(service_wait, "_ZN7android18ServiceManagerShim14waitFor")
V int no_sensor_service(void *) __asm__("_ZN7android13SensorManager20waitForSensorServiceEPNS_2spINS_13ISensorServerEEE");
int no_sensor_service(void *) { return -2; }
V int no_sensors(void *) __asm__("_ZN7android13SensorManager17assertStateLockedEv");
int no_sensors(void *) { return -2; }
// These use the service without looking whether there is one.
#define SENSOR(n, sym, result, ...) V long n(__VA_ARGS__) __asm__("_ZN7android13SensorManager" sym); long n(__VA_ARGS__) { return result; }
SENSOR(sensors_dynamic, "20getDynamicSensorListERNS_6VectorINS_6SensorEEE", 0, void *, void *)
SENSOR(sensors_dynamic_list, "20getDynamicSensorListEPPKPKNS_6SensorE", (*list = nullptr, 0), void *, void **list)
SENSOR(sensors_runtime, "20getRuntimeSensorListEiRNS_6VectorINS_6SensorEEE", 0, void *, int, void *)
SENSOR(sensor_channel, "19createDirectChannelEimiPK13native_handle", -ENODEV, void *, int, size_t, int, const void *)
SENSOR(sensor_channel_first, "19createDirectChannelEmiPK13native_handle", -ENODEV, void *, size_t, int, const void *)
SENSOR(sensor_configure, "22configureDirectChannelEiii", -ENODEV, void *, int, int, int)
SENSOR(sensor_parameter, "21setOperationParameterEiiRKNS_6VectorIfEERKNS1_IiEE", -ENODEV, void *, int, int, const void *, const void *)
SENSOR(sensor_injection, "22isDataInjectionEnabledEv", 0, void *)
V int surface_refresh(void *, int64_t *) __asm__("_ZN7android7Surface30getDisplayRefreshCycleDurationEPl");
int surface_refresh(void *, int64_t *out) { *out = FRAME; return 0; }
