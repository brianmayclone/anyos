// Graphics memory: replaces the allocator and the mapper of a device.
#include "services.h"

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>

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
struct mapper { void *implementation; int version; };
V void mapper_init(mapper *m) M("C1Ev");
void mapper_init(mapper *m) { m->implementation = nullptr; m->version = 3; }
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
// What the functions with a result in place of an error number return: std::variant of the value and
// ui::Error, which is a number and an empty text here.
template <class T> struct result {
  union { T value; struct { int code; uint64_t text[3]; } error; };
  unsigned failed;
};
template <class T> static result<T> outcome(const T *value) {
  result<T> r = {};
  if (value) r.value = *value;
  else { r.error.code = 2; r.failed = 1; }  // A bad buffer.
  return r;
}
struct locked { void *address; int pixel, line; };
static_assert(offsetof(result<locked>, failed) == 32 && offsetof(result<ycbcr>, failed) == 80);
static int taken(int *f) {
  int fd = f ? *f : -1;
  if (f) *f = -1;
  return fd;
}
#define FENCE "ONS_4base14unique_fd_implINS7_13DefaultCloserEEE"
V result<locked> mapper_lock0(void *, handle_t h, int64_t, const rect &, int *f) M("4lockEPK13native_handlelRKNS_4RectE" FENCE);
result<locked> mapper_lock0(void *, handle_t h, int64_t, const rect &, int *f) {
  locked l = {};
  return outcome(lock_buffer(h, &l.address, taken(f), &l.pixel, &l.line) ? nullptr : &l);
}
V result<ycbcr> mapper_yuv0(void *, handle_t h, int64_t, const rect &r, int *f) M("9lockYCbCrEPK13native_handlelRKNS_4RectE" FENCE);
result<ycbcr> mapper_yuv0(void *, handle_t h, int64_t, const rect &r, int *f) {
  ycbcr y;
  fence(taken(f));
  return outcome(plane(h, r, &y) ? nullptr : &y);
}
struct list { void *begin, *end, *limit; };
V result<list> mapper_planes(void *, handle_t) M("15getPlaneLayoutsEPK13native_handle");
result<list> mapper_planes(void *, handle_t) { return outcome<list>(nullptr); }
V int mapper_lock(void *, handle_t h, uint32_t, const rect &, void **o) M("4lockEPK13native_handlejRKNS_4RectEPPv");
int mapper_lock(void *, handle_t h, uint32_t, const rect &, void **o) { return lock_buffer(h, o, -1, nullptr, nullptr); }
V int mapper_lock2(void *, handle_t h, uint32_t, const rect &, void **o, int f) M("9lockAsyncEPK13native_handlejRKNS_4RectEPPvi");
int mapper_lock2(void *, handle_t h, uint32_t, const rect &, void **o, int f) { return lock_buffer(h, o, f, nullptr, nullptr); }
V int mapper_lock3(void *, handle_t h, uint64_t, uint64_t, const rect &, void **o, int f) M("9lockAsyncEPK13native_handlemmRKNS_4RectEPPvi");
int mapper_lock3(void *, handle_t h, uint64_t, uint64_t, const rect &, void **o, int f) { return lock_buffer(h, o, f, nullptr, nullptr); }
V int mapper_yuv(void *, handle_t h, uint32_t, const rect &r, ycbcr *y) M("9lockYCbCrEPK13native_handlejRKNS_4RectEP13android_ycbcr");
int mapper_yuv(void *, handle_t h, uint32_t, const rect &r, ycbcr *y) { return plane(h, r, y); }
V int mapper_yuv2(void *, handle_t h, uint32_t, const rect &r, ycbcr *y, int f) M("14lockAsyncYCbCrEPK13native_handlejRKNS_4RectEP13android_ycbcri");
int mapper_yuv2(void *, handle_t h, uint32_t, const rect &r, ycbcr *y, int f) { fence(f); return plane(h, r, y); }
V int mapper_unlock(void *, handle_t, int *f) M("6unlockEPK13native_handlePNS_4base14unique_fd_implINS4_13DefaultCloserEEE");
int mapper_unlock(void *, handle_t, int *f) { fence(taken(f)); return 0; }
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
