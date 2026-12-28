// System properties of Android, from a file and a table.
#include "services.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/system_properties.h>
#include <unistd.h>

// Properties live in a fixed table. Entries are never removed.
struct prop_info { char name[96]; char value[PROP_VALUE_MAX * 4]; uint32_t serial; };
static prop_info props[1024];
static int count;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

static prop_info *lookup(const char *name) {
  for (int i = 0; i < count; i++)
    if (!strcmp(props[i].name, name)) return &props[i];
  return nullptr;
}
static void put(const char *name, const char *value) {
  prop_info *p = lookup(name);
  if (!p) {
    if (count == 1024 || strlen(name) >= sizeof p->name) return;
    p = &props[count];
    strcpy(p->name, name);
    count++;
  }
  strlcpy(p->value, value, sizeof p->value);
  p->serial += 2;
}
static void load(const char *path) {
  FILE *f = fopen(path, "re");
  char line[1024];
  while (f && fgets(line, sizeof line, f)) {
    line[strcspn(line, "\r\n")] = 0;
    char *eq = strchr(line, '=');
    if (line[0] == '#' || !eq) continue;
    *eq = 0;
    put(line, eq + 1);
  }
  if (f) fclose(f);
}
// Whether anyOS offers a graphics card, see docs/graphics-api.md. If not, the
// processor draws, with the same interface.
static bool graphics_card() {
  enum { VULKAN = 0x4159564e, CAPS = 7, ONLY_A_CARD = 1 };  // Lavapipe is here already, so no service for the processor.
  uint32_t caps[64] = {};
  return syscall(VULKAN, caps, sizeof caps, ONLY_A_CARD, 0, CAPS, 0) >= 156 && caps[4] && caps[38];  // The driver asks for the same.
}
static void init_props() {
  load("/system/build.prop");
  static const char *const values[][2] = {
      {"ro.product.model", "anyOS"}, {"ro.product.brand", "anyOS"}, {"ro.product.name", "axe"},
      {"ro.product.device", "axe"}, {"ro.product.manufacturer", "anyOS"}, {"ro.product.board", "axe"},
      {"ro.hardware", "axe"}, {"ro.board.platform", "axe"}, {"ro.build.characteristics", "default"},
      {"ro.build.fingerprint", "anyOS/axe/axe:14/UE1A.230829.036.A1/1:user/release-keys"},
      {"log.tag.FrameEvents", "S"}, // One line for each frame of the renderer, about times that nobody asks for.
      {"ro.build.type", "user"}, {"ro.build.tags", "release-keys"}, {"ro.debuggable", "0"}, {"ro.secure", "1"},
#if defined(__aarch64__)
      {"ro.product.cpu.abi", "arm64-v8a"}, {"ro.product.cpu.abilist", "arm64-v8a"},
      {"ro.product.cpu.abilist64", "arm64-v8a"}, {"ro.product.cpu.abilist32", ""},
      {"ro.zygote", "zygote64"}, {"ro.bionic.arch", "arm64"}, {"ro.dalvik.vm.isa.arm64", "arm64"},
      {"dalvik.vm.isa.arm64.variant", "generic"}, {"dalvik.vm.usejit", "true"},
#else
      {"ro.product.cpu.abi", "x86_64"}, {"ro.product.cpu.abilist", "x86_64,arm64-v8a"},
      {"ro.product.cpu.abilist64", "x86_64,arm64-v8a"}, {"ro.product.cpu.abilist32", ""},
      {"ro.zygote", "zygote64"}, {"ro.bionic.arch", "x86_64"}, {"ro.dalvik.vm.isa.arm64", "x86_64"},
      {"dalvik.vm.isa.x86_64.variant", "x86_64"}, {"dalvik.vm.usejit", "true"},
#endif
      {"dalvik.vm.heapsize", "512m"}, {"dalvik.vm.heapgrowthlimit", "384m"},
      {"dalvik.vm.heapstartsize", "16m"}, {"dalvik.vm.heapminfree", "2m"}, {"dalvik.vm.heapmaxfree", "16m"},
      {"dalvik.vm.heaptargetutilization", "0.75"}, {"dalvik.vm.dex2oat-Xms", "64m"}, {"dalvik.vm.dex2oat-Xmx", "512m"},
      {"dalvik.vm.extra-opts", "-Xnorelocate"}, {"dalvik.vm.lockprof.threshold", "500"},
      {"persist.sys.locale", "en-US"}, {"persist.sys.timezone", "UTC"}, {"ro.config.low_ram", "false"},
      {"sys.boot_completed", "1"}, {"servicemanager.ready", "true"}, {"hwservicemanager.ready", "true"}, {"sys.use_memfd", "true"}, {"dev.bootcomplete", "1"}, {"init.svc.bootanim", "stopped"},
      {"ro.opengles.version", "196609"},
      // There is no OMX service. Encoders get their input surface from Codec2.
      {"debug.stagefright.c2inputsurface", "-1"}, {"ro.hardware.egl", "angle"}, {"debug.stagefright.ccodec", "4"}, {"ro.crypto.state", "encrypted"},
      {"ro.vndk.version", "34"}, {"ro.surface_flinger.running_without_sync_framework", "true"},
  };
  for (auto &v : values) put(v[0], v[1]);
  put("ro.hardware.vulkan", graphics_card() ? "venus" : "lavapipe");
  if (const char *locale = getenv("AXE_LOCALE")) put("persist.sys.locale", locale);
  if (const char *zone = getenv("AXE_TIMEZONE")) put("persist.sys.timezone", zone);
  if (const char *extra = getenv("AXE_PROPERTIES")) load(extra);
}
#define READY() pthread_once(&once, init_props)

EXPORT const prop_info *__system_property_find(const char *name) {
  READY();
  pthread_mutex_lock(&lock);
  prop_info *p = lookup(name);
  pthread_mutex_unlock(&lock);
  return p;
}
EXPORT int __system_property_get(const char *name, char *value) {
  const prop_info *p = __system_property_find(name);
  value[0] = 0;
  return p ? strlcpy(value, p->value, PROP_VALUE_MAX) : 0;
}
EXPORT void __system_property_read_callback(const prop_info *p,
    void (*cb)(void *, const char *, const char *, uint32_t), void *cookie) {
  cb(cookie, p->name, p->value, p->serial);
}
EXPORT int __system_property_read(const prop_info *p, char *name, char *value) {
  if (name) strlcpy(name, p->name, PROP_NAME_MAX);
  return strlcpy(value, p->value, PROP_VALUE_MAX);
}
EXPORT int __system_property_set(const char *name, const char *value) {
  READY();
  pthread_mutex_lock(&lock);
  put(name, value ? value : "");
  pthread_mutex_unlock(&lock);
  return 0;
}
EXPORT int __system_property_foreach(void (*cb)(const prop_info *, void *), void *cookie) {
  READY();
  for (int i = 0; i < count; i++) cb(&props[i], cookie);
  return 0;
}
EXPORT uint32_t __system_property_serial(const prop_info *p) { return p->serial; }
EXPORT uint32_t __system_property_area_serial() { READY(); return count; }
// Values never change on their own, so a wait lasts until its timeout.
EXPORT bool __system_property_wait(const prop_info *, uint32_t old, uint32_t *serial, const timespec *timeout) {
  timespec t = {1, 0};
  nanosleep(timeout ? timeout : &t, nullptr);
  if (serial) *serial = old;
  return !timeout;
}
