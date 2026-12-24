#include <atomic>
#include <sched.h>
// Replacements for Android platform services that need a device: system
// properties, the Binder driver and graphics memory. Loaded ahead of the
// system libraries, whose calls resolve here first.
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <android/log.h>
#include <time.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/system_properties.h>
#include <unistd.h>

#define EXPORT extern "C" __attribute__((visibility("default")))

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
static void init_props() {
  load("/system/build.prop");
  static const char *const values[][2] = {
      {"ro.product.model", "anyOS"}, {"ro.product.brand", "anyOS"}, {"ro.product.name", "axe"},
      {"ro.product.device", "axe"}, {"ro.product.manufacturer", "anyOS"}, {"ro.product.board", "axe"},
      {"ro.hardware", "axe"}, {"ro.board.platform", "axe"}, {"ro.build.characteristics", "default"},
      {"ro.build.fingerprint", "anyOS/axe/axe:14/UE1A.230829.036.A1/1:user/release-keys"},
      {"ro.build.type", "user"}, {"ro.build.tags", "release-keys"}, {"ro.debuggable", "0"}, {"ro.secure", "1"},
      {"ro.product.cpu.abi", "x86_64"}, {"ro.product.cpu.abilist", "x86_64,arm64-v8a"},
      {"ro.product.cpu.abilist64", "x86_64,arm64-v8a"}, {"ro.product.cpu.abilist32", ""},
      {"ro.zygote", "zygote64"}, {"ro.bionic.arch", "x86_64"}, {"ro.dalvik.vm.isa.arm64", "x86_64"},
      {"dalvik.vm.isa.x86_64.variant", "x86_64"}, {"dalvik.vm.usejit", "true"},
      {"dalvik.vm.heapsize", "512m"}, {"dalvik.vm.heapgrowthlimit", "384m"},
      {"dalvik.vm.heapstartsize", "16m"}, {"dalvik.vm.heapminfree", "2m"}, {"dalvik.vm.heapmaxfree", "16m"},
      {"dalvik.vm.heaptargetutilization", "0.75"}, {"dalvik.vm.dex2oat-Xms", "64m"}, {"dalvik.vm.dex2oat-Xmx", "512m"},
      {"dalvik.vm.extra-opts", "-Xnorelocate"}, {"dalvik.vm.lockprof.threshold", "500"},
      {"persist.sys.locale", "en-US"}, {"persist.sys.timezone", "UTC"}, {"ro.config.low_ram", "false"},
      {"sys.boot_completed", "1"}, {"servicemanager.ready", "true"}, {"hwservicemanager.ready", "true"}, {"sys.use_memfd", "true"}, {"dev.bootcomplete", "1"}, {"init.svc.bootanim", "stopped"},
      {"ro.opengles.version", "196609"},
      // There is no OMX service. Encoders get their input surface from Codec2.
      {"debug.stagefright.c2inputsurface", "-1"}, {"ro.hardware.egl", "angle"}, {"ro.hardware.vulkan", "lavapipe"}, {"debug.stagefright.ccodec", "4"}, {"ro.crypto.state", "encrypted"},
      {"ro.vndk.version", "34"}, {"ro.surface_flinger.running_without_sync_framework", "true"},
  };
  for (auto &v : values) put(v[0], v[1]);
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

// Graphics buffers are ordinary shared memory. A handle carries one
// descriptor and the integers below.
struct native_handle { int version, numFds, numInts, data[0]; };
enum { MAGIC = 0x41584547, INTS = 14 };
struct buffer { int fd, magic, width, height, stride, format, layers, size, usage_lo, usage_hi, id_lo, id_hi, map_lo, map_hi, bpp; };
typedef const native_handle *handle_t;

static buffer *info(handle_t h) {
  auto *b = h ? (buffer *)h->data : nullptr;
  return b && h->numFds == 1 && h->numInts == INTS && b->magic == MAGIC ? b : nullptr;
}
static void *address(buffer *b) { return (void *)((uint64_t)(uint32_t)b->map_lo | (uint64_t)(uint32_t)b->map_hi << 32); }
static void map(buffer *b) {
  void *p = mmap(nullptr, b->size, PROT_READ | PROT_WRITE, MAP_SHARED, b->fd, 0);
  if (p == MAP_FAILED) p = nullptr;
  b->map_lo = (uint32_t)(uint64_t)p;
  b->map_hi = (uint64_t)p >> 32;
}
static native_handle *make() {
  auto *h = (native_handle *)malloc(sizeof(native_handle) + sizeof(buffer));
  h->version = sizeof(native_handle);
  h->numFds = 1;
  h->numInts = INTS;
  return h;
}
static int bytes(int format) {
  switch (format) {
    case 1: case 2: case 5: case 43: case 34: return 4;
    case 3: return 3;
    case 4: case 48: return 2;
    case 22: return 8;
    case 33: case 53: case 0x38: case 0x20203859: return 1;
    case 0x32315659: case 35: case 17: return 0;  // Planar 4:2:0.
    case 54: return 2;
    default: return 4;
  }
}
static int allocate(uint32_t w, uint32_t h, int format, uint32_t layers, uint64_t usage, handle_t *out, uint32_t *stride) {
  static int next;
  if (!w || !h) w = h = 1;
  if (w > 16384 && format != 33) return -22;
  int bpp = bytes(format);
  uint32_t row = format == 33 ? w : (w + 15) & ~15u;
  uint64_t size = bpp ? (uint64_t)row * h * bpp : (uint64_t)row * h + (uint64_t)row * ((h + 1) / 2);
  size *= layers ? layers : 1;
  // Graphics drivers read and write whole blocks of 4 by 4 pixels.
  if (bpp && format != 33) size += (uint64_t)row * bpp * 3;
  size = (size + 4095) & ~4095ull;
  if (size > (1u << 30)) return -12;
  int fd = syscall(__NR_memfd_create, "gralloc", 1);
  if (fd < 0 || ftruncate(fd, size)) { if (fd >= 0) close(fd); return -12; }
  native_handle *n = make();
  auto *b = (buffer *)n->data;
  *b = {fd, MAGIC, (int)w, (int)h, (int)row, format, (int)layers, (int)size, (int)usage, (int)(usage >> 32),
        __atomic_add_fetch(&next, 1, __ATOMIC_RELAXED), getpid(), 0, 0, bpp};
  map(b);
  if (!address(b)) { close(fd); free(n); return -12; }
  *out = n;
  *stride = row;
  return 0;
}
static int release(handle_t h) {
  buffer *b = info(h);
  if (!b) return -22;
  if (address(b)) munmap(address(b), b->size);
  close(b->fd);
  free((void *)h);
  return 0;
}
static int import(handle_t raw, handle_t *out) {
  buffer *b = info(raw);
  if (!b) return -22;
  native_handle *n = make();
  auto *c = (buffer *)n->data;
  *c = *b;
  c->fd = fcntl(b->fd, F_DUPFD_CLOEXEC, 0);
  map(c);
  if (c->fd < 0 || !address(c)) { free(n); return -12; }
  *out = n;
  return 0;
}
struct rect { int left, top, right, bottom; };
struct ycbcr { void *y, *cb, *cr; size_t ystride, cstride, step; uint32_t reserved[8]; };
static void fence(int fd) {
  if (fd >= 0) close(fd);  // The software renderer completes work before queueing.
}
static int plane(handle_t h, const rect &r, ycbcr *y) {
  buffer *b = info(h);
  if (!b || b->bpp) return -22;
  auto *p = (uint8_t *)address(b);
  uint8_t *chroma = p + b->stride * b->height;
  *y = {};
  y->y = p;
  y->ystride = b->stride;
  if (b->format == 0x32315659) {  // YV12
    y->cr = chroma;
    y->cb = chroma + b->stride / 2 * ((b->height + 1) / 2);
    y->cstride = b->stride / 2;
    y->step = 1;
  } else {
    y->cr = chroma;
    y->cb = chroma + 1;
    y->cstride = b->stride;
    y->step = 2;
  }
  return 0;
}

#define M(name) __asm__("_ZN7android19GraphicBufferMapper" name)
#define A(name) __asm__("_ZN7android22GraphicBufferAllocator" name)
#define V __attribute__((visibility("default")))
struct mapper { void *implementation; int version; };
V void mapper_init(mapper *m) M("C1Ev");
void mapper_init(mapper *m) { m->implementation = nullptr; m->version = 4; }
V void mapper_init2(mapper *m) M("C2Ev");
void mapper_init2(mapper *m) { mapper_init(m); }
V void mapper_preload() M("10preloadHalEv");
void mapper_preload() {}
V void allocator_init(void *) A("C1Ev");
void allocator_init(void *) {}
V void allocator_init2(void *) A("C2Ev");
void allocator_init2(void *) {}
V int allocator_help(void *, uint32_t w, uint32_t h, int f, uint32_t l, uint64_t u, handle_t *o, uint32_t *s, void *, bool)
    A("14allocateHelperEjjijmPPK13native_handlePjNSt3__112basic_stringIcNS6_11char_traitsIcEENS6_9allocatorIcEEEEb");
int allocator_help(void *, uint32_t w, uint32_t h, int f, uint32_t l, uint64_t u, handle_t *o, uint32_t *s, void *, bool) {
  return allocate(w, h, f, l, u, o, s);
}
V int allocator_free(void *, handle_t h) A("4freeEPK13native_handle");
int allocator_free(void *, handle_t h) { return release(h); }
V int mapper_import(void *, handle_t raw, uint32_t, uint32_t, uint32_t, int, uint64_t, uint32_t, handle_t *out)
    M("12importBufferEPK13native_handlejjjimjPS3_");
int mapper_import(void *, handle_t raw, uint32_t, uint32_t, uint32_t, int, uint64_t, uint32_t, handle_t *out) { return import(raw, out); }
V int mapper_import2(void *, handle_t raw, handle_t *out) M("22importBufferNoValidateEPK13native_handlePS3_");
int mapper_import2(void *, handle_t raw, handle_t *out) { return import(raw, out); }
V int mapper_free(void *, handle_t h) M("10freeBufferEPK13native_handle");
int mapper_free(void *, handle_t h) { return release(h); }
V void mapper_transport(void *, handle_t h, uint32_t *fds, uint32_t *ints) M("16getTransportSizeEPK13native_handlePjS4_");
void mapper_transport(void *, handle_t h, uint32_t *fds, uint32_t *ints) { *fds = h->numFds; *ints = h->numInts; }
static int lock_buffer(handle_t h, void **out, int f, int *bpp, int *bps) {
  buffer *b = info(h);
  if (!b) return -22;
  fence(f);
  *out = address(b);
  if (bpp) *bpp = b->bpp ? b->bpp : -1;
  if (bps) *bps = b->bpp ? b->bpp * b->stride : -1;
  return 0;
}
V int mapper_lock(void *, handle_t h, uint32_t, const rect &, void **o, int *p, int *s) M("4lockEPK13native_handlejRKNS_4RectEPPvPiS9_");
int mapper_lock(void *, handle_t h, uint32_t, const rect &, void **o, int *p, int *s) { return lock_buffer(h, o, -1, p, s); }
V int mapper_lock2(void *, handle_t h, uint32_t, const rect &, void **o, int f, int *p, int *s) M("9lockAsyncEPK13native_handlejRKNS_4RectEPPviPiS9_");
int mapper_lock2(void *, handle_t h, uint32_t, const rect &, void **o, int f, int *p, int *s) { return lock_buffer(h, o, f, p, s); }
V int mapper_lock3(void *, handle_t h, uint64_t, uint64_t, const rect &, void **o, int f, int *p, int *s) M("9lockAsyncEPK13native_handlemmRKNS_4RectEPPviPiS9_");
int mapper_lock3(void *, handle_t h, uint64_t, uint64_t, const rect &, void **o, int f, int *p, int *s) { return lock_buffer(h, o, f, p, s); }
V int mapper_yuv(void *, handle_t h, uint32_t, const rect &r, ycbcr *y) M("9lockYCbCrEPK13native_handlejRKNS_4RectEP13android_ycbcr");
int mapper_yuv(void *, handle_t h, uint32_t, const rect &r, ycbcr *y) { return plane(h, r, y); }
V int mapper_yuv2(void *, handle_t h, uint32_t, const rect &r, ycbcr *y, int f) M("14lockAsyncYCbCrEPK13native_handlejRKNS_4RectEP13android_ycbcri");
int mapper_yuv2(void *, handle_t h, uint32_t, const rect &r, ycbcr *y, int f) { fence(f); return plane(h, r, y); }
V int mapper_unlock(void *, handle_t) M("6unlockEPK13native_handle");
int mapper_unlock(void *, handle_t) { return 0; }
V int mapper_unlock2(void *, handle_t, int *f) M("11unlockAsyncEPK13native_handlePi");
int mapper_unlock2(void *, handle_t, int *f) { if (f) *f = -1; return 0; }
V int mapper_supported(void *, uint32_t, uint32_t, int, uint32_t, uint64_t, bool *out) M("11isSupportedEjjijmPb");
int mapper_supported(void *, uint32_t, uint32_t, int, uint32_t, uint64_t, bool *out) { *out = true; return 0; }
#define GET(fn, sym, type, field) \
  V int fn(void *, handle_t h, type *out) M(sym); \
  int fn(void *, handle_t h, type *out) { buffer *b = info(h); if (!b) return -22; *out = (type)(field); return 0; }
GET(get_id, "11getBufferIdEPK13native_handlePm", uint64_t, ((uint64_t)b->id_hi << 32 | (uint32_t)b->id_lo))
GET(get_width, "8getWidthEPK13native_handlePm", uint64_t, b->width)
GET(get_height, "9getHeightEPK13native_handlePm", uint64_t, b->height)
GET(get_layers, "13getLayerCountEPK13native_handlePm", uint64_t, b->layers)
GET(get_usage, "8getUsageEPK13native_handlePm", uint64_t, ((uint64_t)b->usage_hi << 32 | (uint32_t)b->usage_lo))
GET(get_size, "17getAllocationSizeEPK13native_handlePm", uint64_t, b->size)
GET(get_protected, "19getProtectedContentEPK13native_handlePm", uint64_t, 0)
GET(get_dataspace, "12getDataspaceEPK13native_handlePNS_8hardware8graphics6common4V1_29DataspaceE", int, 0)

// Android lets an app raise its own threads back to normal priority. Without
// that right the request has no effect instead of ending the app.
#include <sys/resource.h>
EXPORT int setpriority(int which, id_t who, int value) {
  if (syscall(__NR_setpriority, which, who, value) && errno != EACCES && errno != EPERM) return -1;
  return 0;
}

// Metadata that ordinary memory does not have.
V int set_dataspace(void *, handle_t, int) M("12setDataspaceEPK13native_handleNS_8hardware8graphics6common4V1_29DataspaceE");
int set_dataspace(void *, handle_t, int) { return 0; }
#define NONE(n, sym) V int none##n() M(sym); int none##n() { return -38; }
NONE(0, "11getCta861_3EPK13native_handlePNSt3__18optionalIN4aidl7android8hardware8graphics6common8Cta861_3EEE")
NONE(1, "11setCta861_3EPK13native_handleNSt3__18optionalIN4aidl7android8hardware8graphics6common8Cta861_3EEE")
NONE(2, "12getBlendModeEPK13native_handlePN4aidl7android8hardware8graphics6common9BlendModeE")
NONE(3, "12getSmpte2086EPK13native_handlePNSt3__18optionalIN4aidl7android8hardware8graphics6common9Smpte2086EEE")
NONE(4, "12setSmpte2086EPK13native_handleNSt3__18optionalIN4aidl7android8hardware8graphics6common9Smpte2086EEE")
NONE(5, "13getInterlacedEPK13native_handlePN4aidl7android8hardware8graphics6common10InterlacedE")
NONE(6, "13getInterlacedEPK13native_handlePN4aidl7android8hardware8graphics6common14ExtendableTypeE")
NONE(7, "14getCompressionEPK13native_handlePN4aidl7android8hardware8graphics6common11CompressionE")
NONE(8, "14getCompressionEPK13native_handlePN4aidl7android8hardware8graphics6common14ExtendableTypeE")
NONE(9, "15getChromaSitingEPK13native_handlePN4aidl7android8hardware8graphics6common12ChromaSitingE")
NONE(10, "15getChromaSitingEPK13native_handlePN4aidl7android8hardware8graphics6common14ExtendableTypeE")
NONE(11, "15getPlaneLayoutsEPK13native_handlePNSt3__16vectorIN4aidl7android8hardware8graphics6common11PlaneLayoutENS4_9allocatorISB_EEEE")
NONE(12, "15getSmpte2094_10EPK13native_handlePNSt3__18optionalINS4_6vectorIhNS4_9allocatorIhEEEEEE")
NONE(13, "15getSmpte2094_40EPK13native_handlePNSt3__18optionalINS4_6vectorIhNS4_9allocatorIhEEEEEE")
NONE(14, "15setSmpte2094_10EPK13native_handleNSt3__18optionalINS4_6vectorIhNS4_9allocatorIhEEEEEE")
NONE(15, "15setSmpte2094_40EPK13native_handleNSt3__18optionalINS4_6vectorIhNS4_9allocatorIhEEEEEE")
NONE(16, "20getPixelFormatFourCCEPK13native_handlePj")
NONE(17, "21dumpBufferToSystemLogEPK13native_handleb")
NONE(18, "22getPixelFormatModifierEPK13native_handlePm")
NONE(19, "23getPixelFormatRequestedEPK13native_handlePNS_8hardware8graphics6common4V1_211PixelFormatE")
NONE(20, "7getNameEPK13native_handlePNSt3__112basic_stringIcNS4_11char_traitsIcEENS4_9allocatorIcEEEE")

// Frame clock. Android receives display events through a descriptor that
// SurfaceFlinger writes to. Here a timer descriptor takes that place. Android's
// libraries inline parts of the channel, so a genuine object holds the timer.
#include <sys/socket.h>
#include <sys/timerfd.h>
#include <stddef.h>
#include <new>
#include <time.h>
struct timeline { int64_t id, deadline, present; };
struct vsync_data { int64_t interval; uint32_t preferred, length; timeline lines[7]; };
struct tube { void *table; int send, receive; };
struct receiver { void *connection; tube *channel; uint64_t error; };
struct dispatcher { void *table, *looper; receiver input; bool waiting; };
enum : int64_t { FRAME = 16666667 };
static int64_t now() {
  timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000000000LL + t.tv_nsec;
}
static void fill(vsync_data *v, int64_t at) {
  static int64_t id;
  *v = {};
  v->interval = FRAME;
  v->length = 1;
  v->lines[0] = {__atomic_add_fetch(&id, 1, __ATOMIC_RELAXED), at + FRAME, at + 2 * FRAME};
}
#define R(name) __asm__("_ZN7android20DisplayEventReceiver" name)
#define RC(name) __asm__("_ZNK7android20DisplayEventReceiver" name)
#define INIT "ENS_3gui16ISurfaceComposer11VsyncSourceENS_3ftl5FlagsINS2_17EventRegistrationEEERKNS_2spINS_7IBinderEEE"
extern "C" void tube_init(tube *, uint32_t) __asm__("_ZN7android3gui7BitTubeC1ENS1_15DefaultSizeTypeE");
static int arm(tube *channel) {
  int fd = channel->receive;
  itimerspec t = {};
  timerfd_gettime(fd, &t);
  if (t.it_value.tv_sec || t.it_value.tv_nsec) return 0;
  int64_t at = (now() / FRAME + 1) * FRAME;
  t.it_value = {at / 1000000000, at % 1000000000};
  return timerfd_settime(fd, TFD_TIMER_ABSTIME, &t, nullptr);
}
// Inlined code requests a frame from the connection object directly. This one
// has the layout of a RefBase object with a single working method.
extern "C" void ref_init(void *) __asm__("_ZN7android7RefBaseC2Ev");
extern "C" void ref_acquire(const void *base, const void *owner) __asm__("_ZNK7android7RefBase9incStrongEPKv");
extern "C" void string8_init(void *) __asm__("_ZN7android7String8C1Ev");
struct connection { void **table; tube *channel; void *base[2]; };
struct status { int exception, code; void *message; };
static status *connection_request(status *s, connection *c) {
  s->exception = s->code = 0;
  string8_init(&s->message);
  arm(c->channel);
  return s;
}
static connection *connect(tube *channel) {
  static void *table[3 + 16] = {(void *)offsetof(connection, base)};
  table[3 + 6] = (void *)connection_request;
  auto *c = new connection{table + 3, channel, {}};
  ref_init(c->base);
  ref_acquire(c->base, c);
  return c;
}
EXPORT ssize_t recvfrom(int fd, void *data, size_t size, int flags, sockaddr *from, socklen_t *length) {
  ssize_t n = syscall(__NR_recvfrom, fd, data, size, flags, from, length);
  if (n < 0 && errno == ENOTSOCK && size == 0x5460) errno = EAGAIN;  // The frame timer holds no events.
  return n;
}
V void receiver_init(receiver *r, int, uint32_t, void *) R("C1" INIT);
void receiver_init(receiver *r, int, uint32_t, void *) {
  *r = {nullptr, (tube *)::operator new(64), 0};
  tube_init(r->channel, 0);
  int fd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
  dup3(fd, r->channel->receive, O_CLOEXEC);
  close(fd);
  r->connection = connect(r->channel);
}
V void receiver_init2(receiver *r, int a, uint32_t b, void *c) R("C2" INIT);
void receiver_init2(receiver *r, int a, uint32_t b, void *c) { receiver_init(r, a, b, c); }

#define D(name) __asm__("_ZN7android22DisplayEventDispatcher" name)
V int dispatcher_schedule(dispatcher *) D("13scheduleVsyncEv");
int dispatcher_schedule(dispatcher *d) { return arm(d->input.channel); }
V int dispatcher_handle(dispatcher *, int, int, void *) D("11handleEventEiiPv");
int dispatcher_handle(dispatcher *d, int, int events, void *) {
  static uint32_t count;
  uint64_t fired;
  if (events & 0xc) return 0;  // The descriptor was closed.
  if (read(d->input.channel->receive, &fired, sizeof fired) != sizeof fired) return 1;
  d->waiting = false;
  int64_t at = now() / FRAME * FRAME;
  vsync_data v;
  fill(&v, at);
  // dispatchVsync is the fourth virtual method.
  auto dispatch = (*(void (***)(dispatcher *, int64_t, uint64_t, uint32_t, vsync_data))d)[3];
  dispatch(d, at, 0, __atomic_add_fetch(&count, 1, __ATOMIC_RELAXED), v);
  return 1;
}
V int dispatcher_latest(const dispatcher *, void **) __asm__("_ZNK7android22DisplayEventDispatcher23getLatestVsyncEventDataEPNS_3gui24ParcelableVsyncEventDataE");
int dispatcher_latest(const dispatcher *, void **out) { fill((vsync_data *)(out + 1), now() / FRAME * FRAME); return 0; }
V int receiver_latest(const receiver *, void **) RC("23getLatestVsyncEventDataEPNS_3gui24ParcelableVsyncEventDataE");
int receiver_latest(const receiver *, void **out) { return dispatcher_latest(nullptr, out); }

// The log goes to where stderr was at the start. Many apps replace stderr by a
// pipe and log what comes out of it, which must not end up in the pipe again.
static int log_file = -1;
static void write_log(const struct __android_log_message *m) {
  char time_text[24], line[4096];
  const time_t seconds = time(nullptr);
  struct tm parts;
  localtime_r(&seconds, &parts);
  strftime(time_text, sizeof time_text, "%m-%d %H:%M:%S", &parts);
  const int level = m->priority >= 0 && m->priority <= ANDROID_LOG_SILENT ? m->priority : 0;
  const char *text = m->message ? m->message : "";
  do {
    const int length = strcspn(text, "\n");
    int n = snprintf(line, sizeof line, "%s %c %s %5d %5d %.*s", m->tag ? m->tag : "", "??VDIWEFS"[level], time_text,
                     getpid(), gettid(), length, text);
    if (n >= (int)sizeof line) n = sizeof line - 1;
    line[n++] = '\n';
    (void)!write(log_file, line, n);
    text += length;
  } while (*text++);
}
void keep_log() {
  log_file = fcntl(STDERR_FILENO, F_DUPFD_CLOEXEC, 100);
  if (log_file >= 0) __android_log_set_logger(write_log);
  // The runtime was started with the lowest level. Apps and the framework ask
  // before they collect details, such as the time of each database command.
  __android_log_set_minimum_priority(ANDROID_LOG_DEFAULT);
}

// Native services. Those an app needs run inside its own process and start with
// their first lookup. No other process will ever publish one, so every other
// lookup ends at once.
#include <dlfcn.h>
#include <jni.h>
#include <condition_variable>
#include <deque>
#include <mutex>
#include <string>
#include <thread>
#include <map>
extern "C" void ref_release(const void *base, const void *owner) __asm__("_ZNK7android7RefBase9decStrongEPKv");
extern "C" void ref_acquire(const void *base, const void *owner) __asm__("_ZNK7android7RefBase9incStrongEPKv");
extern "C" void binder_init(void *) __asm__("_ZN7android7BBinderC1Ev");
static void hold(void *object) {  // RefBase is a virtual base; its offset precedes the virtual methods.
  ref_acquire((char *)object + (*(intptr_t **)object)[-3], object);
}
static void *symbol(const char *library, const char *name) {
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
V void **audio_devices(void **out) __asm__("_ZN7android26DevicesFactoryHalInterface6createEv");
void **audio_devices(void **out) {
  auto make = (void *(*)())symbol("libaudiohal@7.1.so", "createIDevicesFactory");
  if ((*out = make ? make() : nullptr)) hold(*out);
  return out;
}
V void **audio_effects(void **out) __asm__("_ZN7android26EffectsFactoryHalInterface6createEv");
void **audio_effects(void **out) { *out = nullptr; return out; }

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
static void lookup(void **out, const char16_t *name) {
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
#define LOOKUP(n, sym) V void **n(void **out, void *, const char16_t **name) __asm__(sym "ServiceERKNS_8String16E"); \
  void **n(void **out, void *, const char16_t **name) { lookup(out, *name); return out; }
LOOKUP(service_get, "_ZNK7android18ServiceManagerShim10get")
LOOKUP(service_check, "_ZNK7android18ServiceManagerShim12check")
LOOKUP(service_wait, "_ZN7android18ServiceManagerShim14waitFor")
V int no_sensor_service(void *) __asm__("_ZN7android13SensorManager20waitForSensorServiceEPNS_2spINS_13ISensorServerEEE");
int no_sensor_service(void *) { return -2; }
V int no_sensors(void *) __asm__("_ZN7android13SensorManager17assertStateLockedEv");
int no_sensors(void *) { return -2; }
V int surface_refresh(void *, int64_t *) __asm__("_ZN7android7Surface30getDisplayRefreshCycleDurationEPl");
int surface_refresh(void *, int64_t *out) { *out = FRAME; return 0; }

// Hardware services. The software codecs run in this process, too; Android's
// own registration publishes them here.
#include <vector>
static std::recursive_mutex hardware_lock;
static std::map<std::string, void *> &hardware() { static auto *m = new std::map<std::string, void *>; return *m; }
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
  if (!type.starts_with("android.hardware.media.c2@")) return out;
  static bool started;  // Registration itself looks for an existing service.
  if (!started) {
    started = true;
    auto start = (void (*)())symbol("libmedia_codecserviceregistrant.so", "RegisterCodecServices");
    if (start) start();
  }
  if ((*out = hardware()[name])) hold(*out);
  return out;
}
// The list of hardware services. Only one method is in use: the names under
// which codecs are registered.
#include <functional>
struct hidl_text { const char *data; uint32_t size; bool owned; };
struct hidl_list { const hidl_text *data; uint32_t size; bool owned; };
struct hidl_status { int exception, code; std::string message; bool checked; };
static void *manifest_unknown(void *out) {
  __android_log_print(ANDROID_LOG_WARN, "AXE", "AXE_UNIMPLEMENTED hardware service manager");
  return memset(out, 0, sizeof(hidl_status));
}
static hidl_status *manifest_names(hidl_status *out, void *, const hidl_text *type, std::function<void(const hidl_list &)> &found) {
  static const hidl_text software = {"software", 8, false};
  hidl_list names = {&software, strstr(type->data, "android.hardware.media.c2@") ? 1u : 0u, false};
  found(names);
  return new (out) hidl_status{};
}
V void **manifest(void **out) __asm__("_ZN7android4hidl7manager4V1_215IServiceManager10getServiceERKNSt3__112basic_stringIcNS4_11char_traitsIcEENS4_9allocatorIcEEEEb");
void **manifest(void **out) {
  static void *list = [] {
    static void *table[3 + 48];
    for (auto &method : table) method = (void *)manifest_unknown;
    table[0] = (void *)offsetof(connection, base);
    table[1] = table[2] = nullptr;
    table[3 + 25] = (void *)manifest_names;
    auto *c = new connection{table + 3, nullptr, {}};
    ref_init(c->base);
    hold(c);
    return c;
  }();
  hold(list);
  *out = list;
  return out;
}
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

// Apps that record ask for the formats of the microphone first. The mixer knows
// them from the driver, which only the policy loads.
V int record_size(size_t *, unsigned, int, unsigned) __asm__("_ZN7android11AudioRecord16getMinFrameCountEPmj14audio_format_t20audio_channel_mask_t");
int record_size(size_t *frames, unsigned rate, int format, unsigned channels) {
  static auto ask = (decltype(&record_size))symbol("libaudioclient.so", "_ZN7android11AudioRecord16getMinFrameCountEPmj14audio_format_t20audio_channel_mask_t");
  void *policy = nullptr;
  lookup(&policy, u"media.audio_policy");
  return ask ? ask(frames, rate, format, channels) : -38;
}

// A request for the media player starts with the name of its interface, which
// the receiving process would take off. Here both are the same process.
V int player_invoke(void *, const void *request, void *reply) __asm__("_ZN7android11MediaPlayer6invokeERKNS_6ParcelEPS1_");
int player_invoke(void *player, const void *request, void *reply) {
  static auto invoke = (int (*)(void *, const void *, void *))symbol("libmedia.so", "_ZN7android11MediaPlayer6invokeERKNS_6ParcelEPS1_");
  static auto rewind = (void (*)(const void *, size_t))symbol("libbinder.so", "_ZNK7android6Parcel15setDataPositionEm");
  static auto skip = (bool (*)(const void *, const void *, void *))symbol("libbinder.so", "_ZNK7android6Parcel16enforceInterfaceERKNS_8String16EPNS_14IPCThreadStateE");
  static auto text = (void (*)(void *, const char *))symbol("libutils.so", "_ZN7android8String16C1EPKc");
  if (!invoke) return -38;
  if (rewind && skip && text) {
    static void *name = [] { void *s = nullptr; text(&s, "android.media.IMediaPlayer"); return s; }();
    rewind(request, 0);
    if (!skip(request, &name, nullptr)) rewind(request, 0);
  }
  return invoke(player, request, reply);
}

// --- Sound output -----------------------------------------------------------
// The audio driver of Android writes 48 kHz stereo to a sound card. This one
// hands the frames to the mixer of the desktop. Without one, time still passes.
static long desktop_pcm(int request, const void *data = nullptr, size_t frames = 0) {
  return syscall(0x41595043, request, data, frames);
}
struct Output { bool device; int64_t due; bool in = false; };
static int64_t now_us() { timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000ll + t.tv_nsec / 1000; }
// The driver opens the input when an app starts to record. The desktop asks the
// user then. Until the sound comes, and without consent, there is silence.
// Sound arrives in uneven portions, so some is kept back.
static constexpr size_t RESERVE = 48000 * 4 / 25, HEARD = 48000 * 4 / 5;
static struct { std::mutex lock; std::condition_variable more; std::deque<char> sound; int readers; bool started; } microphone;
void axe_record(bool on);  // display.cpp
void axe_heard(const char *sound, size_t size) {
  std::lock_guard g(microphone.lock);
  auto &s = microphone.sound;
  if (microphone.readers) s.insert(s.end(), sound, sound + size);
  microphone.started = size && (microphone.started || s.size() >= RESERVE);
  // The clock of the device may be faster. One gap now and then disturbs less
  // than a tiny one every time.
  if (s.size() > HEARD) s.erase(s.begin(), s.end() - RESERVE);
  microphone.more.notify_all();
}
extern "C" {
V Output *pcm_open(unsigned, unsigned, unsigned flags, const void *) {
  constexpr unsigned IN = 0x10000000;
  if (flags & IN) {
    std::lock_guard g(microphone.lock);
    if (!microphone.readers++) {
      microphone.sound.clear();
      microphone.started = false;
      axe_record(true);
    }
    return new Output{true, 0, true};
  }
  return new Output{desktop_pcm(0) == 48000, 0};
}
V int pcm_is_ready(const Output *out) { return out != nullptr; }
V int pcm_prepare(Output *) { return 0; }
V const char *pcm_get_error(const Output *) { return "no sound device"; }
V int pcm_close(Output *out) {
  if (out && out->in) {
    std::lock_guard g(microphone.lock);
    if (!--microphone.readers) axe_record(false);
  }
  delete out;
  return 0;
}
V int pcm_readi(Output *in, void *data, unsigned frames) {
  if (!in || !in->in) return -ENODEV;
  const size_t size = (size_t)frames * 4;
  const int64_t length = frames * 1000000ll / 48000;
  // As fast as a real device, in silence as well.
  in->due = std::max(in->due + length, now_us() - 100000);
  if (const int64_t early = in->due - now_us(); early > 0) usleep(early);
  std::unique_lock g(microphone.lock);
  auto &s = microphone.sound;
  if (microphone.started && !microphone.more.wait_for(g, std::chrono::milliseconds(100), [&] { return s.size() >= size; }))
    microphone.started = false;  // Collects a reserve again.
  const size_t n = microphone.started ? size : 0;
  std::copy_n(s.begin(), n, (char *)data);
  s.erase(s.begin(), s.begin() + n);
  memset((char *)data + n, 0, size - n);
  return frames;
}
V int pcm_writei(Output *out, const void *data, unsigned frames) {
  if (!out || out->in) return -ENODEV;
  unsigned done = 0;
  for (int stalls = 0; out->device && done < frames && stalls < 100;) {
    long n = desktop_pcm(1, (const char *)data + done * 4, std::min(frames - done, 4096u));
    if (n < 0) out->device = false;
    else if (n) done += n, stalls = 0;
    else usleep(2000), stalls++;
  }
  if (!out->device) {
    int64_t now = now_us();
    out->due = std::max(out->due, now - 100000) + (frames - done) * 1000000ll / 48000;
    if (out->due > now) usleep(out->due - now);
  }
  return frames;
}
V void *mixer_open(unsigned) { static int none; return &none; }
V void mixer_close(void *) {}
V void *mixer_get_ctl_by_name(void *, const char *) { return nullptr; }
V unsigned mixer_ctl_get_num_values(const void *) { return 0; }
V int mixer_ctl_set_percent(void *, unsigned, int) { return 0; }
V int mixer_ctl_set_value(void *, unsigned, int) { return 0; }
// Thread groups of a device do not exist here. The driver gives up without its own.
V int set_sched_policy(int, int) { return 0; }
}
// An object of the same process has no process number (-1). The mixer asks for
// it before the first write to give the writing thread its priority.
struct DebugInfo { int32_t pid; uint64_t object; int32_t arch; };
V void **stream_info(void **out, void *stream, void **answer) __asm__("_ZN7android8hardware5audio4V7_110IStreamOut12getDebugInfoENSt3__18functionIFvRKNS_4hidl4base4V1_09DebugInfoEEEE");
void **stream_info(void **out, void *, void **answer) {
  DebugInfo info = {getpid(), 0, 1};
  // The call operator of a std::function: its object, then the seventh entry.
  if (void *target = answer[4]) (*(void (***)(void *, const DebugInfo *))target)[6](target, &info);
  memset(out, 0, 0x28);  // "No error".
  return out;
}
V void **input_info(void **out, void *stream, void **answer) __asm__("_ZN7android8hardware5audio4V7_09IStreamIn12getDebugInfoENSt3__18functionIFvRKNS_4hidl4base4V1_09DebugInfoEEEE");
void **input_info(void **out, void *stream, void **answer) { return stream_info(out, stream, answer); }
// Any app may play sound. The user turns it down in the desktop.
V int may_play(void *, int, int, int, const void *) __asm__("_ZN7android13AppOpsManager19checkAudioOpNoThrowEiiiRKNS_8String16E");
int may_play(void *, int, int, int, const void *) { return 0; }
// The mixer asks the permission service of a device. An app needs to announce that
// it records. Whether it hears something is up to the user, see pcm_open.
static std::atomic<bool> may_record;
void axe_may_record(bool yes) { may_record = yes; }
static int record_right(const char16_t *right) {
  return may_record && !std::u16string_view(right).compare(u"android.permission.RECORD_AUDIO") ? 0 : 2;  // Granted or denied.
}
#define RIGHT(n, sym) V int n(void *, const char16_t **right, const void *, const void *, int) __asm__(sym); \
  int n(void *, const char16_t **right, const void *, const void *, int) { return record_right(*right); }
RIGHT(right_0, "_ZN7android10permission17PermissionChecker27checkPermissionForPreflightERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_1, "_ZN7android10permission17PermissionChecker41checkPermissionForPreflightFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_2, "_ZN7android10permission17PermissionChecker44checkPermissionForDataDeliveryFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_3, "_ZN7android10permission17PermissionChecker49checkPermissionForStartDataDeliveryFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
V int right_now(void *, int, int, const void *) __asm__("_ZN7android13AppOpsManager7checkOpEiiRKNS_8String16E");
int right_now(void *, int operation, int, const void *) { return operation == 27 && may_record ? 0 : 1; }  // OP_RECORD_AUDIO
// Apps in the background are not heard. There is no other app here.
V bool app_active(void *, unsigned, const void *) __asm__("_ZN7android15ActivityManager11isUidActiveEjRKNS_8String16E");
bool app_active(void *, unsigned, const void *) { return true; }
V int app_state(void *, unsigned, const void *) __asm__("_ZN7android15ActivityManager18getUidProcessStateEjRKNS_8String16E");
int app_state(void *, unsigned, const void *) { return 2; }  // PROCESS_STATE_TOP
V void right_end(void *, int, const void *) __asm__("_ZN7android10permission17PermissionChecker32finishDataDeliveryFromDatasourceEiRKNS_7content22AttributionSourceStateE");
void right_end(void *, int, const void *) {}
// A native program does not name itself, and the mixer silences whoever it
// cannot find. There is one app here.
V void app_packages(void *, unsigned, void *names) __asm__("_ZN7android20PermissionController17getPackagesForUidEjRNS_6VectorINS_8String16EEE");
void app_packages(void *, unsigned, void *names) {
  static auto text = (void (*)(void *, const char *))symbol("libutils.so", "_ZN7android8String16C1EPKc");
  static auto add = (ssize_t (*)(void *, const void *))symbol("libutils.so", "_ZN7android10VectorImpl3addEPKv");
  if (!text || !add) return;
  static void *name = [] { void *s = nullptr; text(&s, "app"); return s; }();
  add(names, &name);
}
// That right never changes. Watching it would wait for a missing service.
V void watch_right(void *, int, const void *, const void *) __asm__("_ZN7android13AppOpsManager17startWatchingModeEiRKNS_8String16ERKNS_2spINS_15IAppOpsCallbackEEE");
void watch_right(void *, int, const void *, const void *) {}
V void watch_right_with(void *, int, const void *, int, const void *) __asm__("_ZN7android13AppOpsManager17startWatchingModeEiRKNS_8String16EiRKNS_2spINS_15IAppOpsCallbackEEE");
void watch_right_with(void *, int, const void *, int, const void *) {}
V void unwatch_right(void *, const void *) __asm__("_ZN7android13AppOpsManager16stopWatchingModeERKNS_2spINS_15IAppOpsCallbackEEE");
void unwatch_right(void *, const void *) {}

extern JavaVM *axe_vm();
// The mixer tells a recording or a player its device while the start of the same
// one waits for the mixer. Between two processes this would never wait. The
// recorder calls from threads of its own, where no Java code can run.
struct DeviceNews { void (*tell)(void *, int, int, int); void *who; int a, b, c; };
static void device_news(DeviceNews news) {
  static auto &lock = *new std::mutex;
  static auto &wake = *new std::condition_variable;
  static auto &all = *new std::deque<DeviceNews>;
  if (!news.tell) return;
  hold(news.who);
  std::lock_guard g(lock);
  static bool started = [] {
    std::thread([] {
      pthread_setname_np(pthread_self(), "axe-device");
      JNIEnv *env;
      axe_vm()->AttachCurrentThreadAsDaemon(&env, nullptr);
      for (;;) {
        DeviceNews n;
        {
          std::unique_lock u(lock);
          wake.wait(u, [] { return !all.empty(); });
          n = all.front();
          all.pop_front();
        }
        n.tell(n.who, n.a, n.b, n.c);
        ref_release((char *)n.who + (*(intptr_t **)n.who)[-3], n.who);
      }
    }).detach();
    return true;
  }();
  (void)started;
  all.push_back(news);
  wake.notify_one();
}
#define DEVICE_NEWS(n, library, sym) V void n(void *, int, int, int) __asm__(sym); \
  void n(void *who, int a, int b, int c) { \
    static auto tell = (decltype(&n))symbol(library, sym); \
    device_news({tell, who, a, b, c}); \
  }
DEVICE_NEWS(record_device, "libaudioclient.so", "_ZN7android11AudioRecord19onAudioDeviceUpdateEii")
DEVICE_NEWS(track_device, "libaudioclient.so", "_ZN7android10AudioTrack19onAudioDeviceUpdateEii")
DEVICE_NEWS(recorder_event, "libmedia.so", "_ZN7android13MediaRecorder6notifyEiii")

// --- Events of the media player ---------------------------------------------
// The player calls back from its own thread while the app may hold the lock of
// the player object and wait for an answer. Between two processes a callback
// never waits, and neither may it here: one thread passes them on in order.
struct PlayerEvent { void *player; int message, ext1, ext2; void *parcel; };
V void player_notify(void *, int, int, int, const void *) __asm__("_ZN7android11MediaPlayer6notifyEiiiPKNS_6ParcelE");
void player_notify(void *player, int message, int ext1, int ext2, const void *parcel) {
  static auto parcel_new = (void (*)(void *))symbol("libbinder.so", "_ZN7android6ParcelC1Ev");
  static auto parcel_end = (void (*)(void *))symbol("libbinder.so", "_ZN7android6ParcelD1Ev");
  static auto parcel_size = (size_t (*)(const void *))symbol("libbinder.so", "_ZNK7android6Parcel8dataSizeEv");
  static auto parcel_copy = (int (*)(void *, const void *, size_t, size_t))symbol("libbinder.so", "_ZN7android6Parcel10appendFromEPKS0_mm");
  static auto parcel_seek = (void (*)(const void *, size_t))symbol("libbinder.so", "_ZNK7android6Parcel15setDataPositionEm");
  static auto deliver = (decltype(&player_notify))symbol("libmedia.so", "_ZN7android11MediaPlayer6notifyEiiiPKNS_6ParcelE");
  static auto &lock = *new std::mutex;
  static auto &wake = *new std::condition_variable;
  static auto &events = *new std::deque<PlayerEvent>;
  if (!deliver) return;
  PlayerEvent event{player, message, ext1, ext2, nullptr};
  if (parcel && parcel_new && parcel_end && parcel_size && parcel_copy && parcel_seek) {
    parcel_new(event.parcel = calloc(1, 512));
    parcel_copy(event.parcel, parcel, 0, parcel_size(parcel));
    parcel_seek(event.parcel, 0);
  }
  hold(player);
  std::lock_guard g(lock);
  static bool started = [] {
    std::thread([] {
      pthread_setname_np(pthread_self(), "axe-player");
      JNIEnv *env;
      axe_vm()->AttachCurrentThreadAsDaemon(&env, nullptr);  // The app's listeners are Java objects.
      for (;;) {
        PlayerEvent e;
        {
          std::unique_lock u(lock);
          wake.wait(u, [] { return !events.empty(); });
          e = events.front();
          events.pop_front();
        }
        deliver(e.player, e.message, e.ext1, e.ext2, e.parcel);
        if (e.parcel) parcel_end(e.parcel), free(e.parcel);
        ref_release((char *)e.player + (*(intptr_t **)e.player)[-3], e.player);
      }
    }).detach();
    return true;
  }();
  (void)started;
  events.push_back(event);
  wake.notify_one();
}
