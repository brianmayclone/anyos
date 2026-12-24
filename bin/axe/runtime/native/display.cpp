// The layer tree of one app and its connection to an anyOS window. JNI entry
// points replace those that would contact a separate SurfaceFlinger process.
#include "library.h"
#include <dlfcn.h>
#include <android/hardware_buffer.h>
#include <android/log.h>
#include <android/native_window_jni.h>
#include <errno.h>
#include <fcntl.h>
#include <jni.h>
#include <media/NdkImageReader.h>
#include <signal.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <condition_variable>
#include <functional>
#include <map>
#include <mutex>
#include <thread>
#include <vector>

#include "protocol.h"

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "AXE", __VA_ARGS__)

namespace {
JavaVM *vm;
std::mutex mutex;  // Guards the tree and every buffer reference.
std::condition_variable changed;
bool dirty, acknowledged = true;
bool drawn;     // The last picture has something from the app.
bool whole;     // Send everything, the desktop has the picture of another process.
int front;      // The process whose activity is on top, 0 for this one.
int out_fd = -1, in_fd = -1;

struct Rect { int l = 0, t = 0, r = -1, b = -1; bool valid() const { return r > l && b > t; } };
struct Queue;
std::vector<Queue *> orphans;  // To be destroyed without the mutex.
struct Layer {
  std::atomic<int> refs{1};
  Layer *parent = nullptr, *relative = nullptr;
  std::vector<Layer *> children;
  std::vector<Layer *> relatives;  // Drawn in the order of this layer, but placed by their parents.
  int z = 0;
  float x = 0, y = 0, a = 1, b = 0, c = 0, d = 1, alpha = 1;
  float color[3] = {-1, -1, -1};
  bool hidden = false, opaque = false, solid = false;
  Rect crop, dest, source;
  AHardwareBuffer *buffer = nullptr;
  int width = 0, height = 0;
  Queue *own = nullptr;  // For an app that draws into the layer itself.
};
Layer *root;

void retain(Layer *l) { if (l) l->refs++; }
void attach(Layer *l, Layer *parent) {
  if (l->parent) {
    auto &v = l->parent->children;
    v.erase(std::remove(v.begin(), v.end(), l), v.end());
  }
  l->parent = parent;
  if (parent) parent->children.push_back(l);
}
void release(Layer *l);
void order_by(Layer *l, Layer *other) {  // Caller holds the mutex. Null: by the parent.
  for (Layer *o = other; o; o = o->relative ? o->relative : o->parent) if (o == l) return;
  retain(other);
  if (Layer *old = l->relative) {
    auto &v = old->relatives;
    v.erase(std::remove(v.begin(), v.end(), l), v.end());
    release(old);
  }
  l->relative = other;
  if (other) other->relatives.push_back(l);
}
void orphan(Queue *q);
void release(Layer *l) {  // Caller holds the mutex.
  if (!l || --l->refs) return;
  if (l->own) orphan(l->own);
  for (Layer *c : l->children) c->parent = nullptr;
  attach(l, nullptr);
  order_by(l, nullptr);
  if (l->buffer) AHardwareBuffer_release(l->buffer);
  delete l;
}

// Painting. Pixels are premultiplied RGBA.
struct Target { uint32_t *pixels; int width, height; };
struct Matrix { float a = 1, b = 0, c = 0, d = 1, x = 0, y = 0; };

inline uint32_t scale(uint32_t p, uint32_t f) {  // f in 0..256
  return ((p & 0xff00ff) * f >> 8 & 0xff00ff) | ((p >> 8 & 0xff00ff) * f & 0xff00ff00);
}
inline uint32_t over(uint32_t s, uint32_t d) {
  uint32_t a = s >> 24;
  return a == 255 ? s : s + scale(d, 256 - a - (a >> 7));
}
Rect intersect(Rect a, Rect b) { return {std::max(a.l, b.l), std::max(a.t, b.t), std::min(a.r, b.r), std::min(a.b, b.b)}; }
Rect bounds(const Matrix &m, float l, float t, float r, float b) {
  float xs[] = {m.a * l + m.c * t, m.a * r + m.c * t, m.a * l + m.c * b, m.a * r + m.c * b};
  float ys[] = {m.b * l + m.d * t, m.b * r + m.d * t, m.b * l + m.d * b, m.b * r + m.d * b};
  auto x = std::minmax_element(xs, xs + 4), y = std::minmax_element(ys, ys + 4);
  return {(int)floorf(*x.first + m.x + .5f), (int)floorf(*y.first + m.y + .5f),
          (int)floorf(*x.second + m.x + .5f), (int)floorf(*y.second + m.y + .5f)};
}

void draw(const Target &t, Layer *l, const Matrix &m, Rect clip, float alpha) {
  uint32_t f = (uint32_t)(alpha * 256 + .5f);
  if (l->solid && l->color[0] >= 0 && l->crop.valid()) {
    Rect r = intersect(clip, bounds(m, l->crop.l, l->crop.t, l->crop.r, l->crop.b));
    uint32_t p = 0xff000000u;
    for (int i = 0; i < 3; i++) p |= (uint32_t)(std::clamp(l->color[i], 0.f, 1.f) * 255 + .5f) << (8 * i);
    p = scale(p, f);
    for (int y = r.t; y < r.b; y++) for (int x = r.l; x < r.r; x++) {
      uint32_t &d = t.pixels[y * t.width + x];
      d = over(p, d);
    }
  }
  if (!l->buffer) return;
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(l->buffer, &desc);
  void *base;
  if (AHardwareBuffer_lock(l->buffer, AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN, -1, nullptr, &base)) return;
  Rect src = l->source.valid() ? l->source : Rect{0, 0, (int)desc.width, (int)desc.height};
  Rect dst = l->dest.valid() ? l->dest : Rect{0, 0, src.r - src.l, src.b - src.t};
  Rect r = intersect(clip, bounds(m, dst.l, dst.t, dst.r, dst.b));
  bool rgb565 = desc.format == AHARDWAREBUFFER_FORMAT_R5G6B5_UNORM;
  bool solid = l->opaque || rgb565 || desc.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM;
  float sx = (float)(src.r - src.l) / (dst.r - dst.l), sy = (float)(src.b - src.t) / (dst.b - dst.t);
  float det = m.a * m.d - m.b * m.c;
  bool plain = !rgb565 && m.a == 1 && m.d == 1 && !m.b && !m.c && sx == 1 && sy == 1;
  int px = (int)floorf(m.x + .5f), py = (int)floorf(m.y + .5f);
  for (int y = r.t; det && y < r.b; y++) {
    uint32_t *d = t.pixels + (size_t)y * t.width;
    if (plain) {
      auto *s = (const uint32_t *)base + (size_t)(y - py - dst.t + src.t) * desc.stride - px - dst.l + src.l;
      if (solid && f == 256) for (int x = r.l; x < r.r; x++) d[x] = s[x] | 0xff000000u;
      else if (f == 256) for (int x = r.l; x < r.r; x++) d[x] = over(s[x], d[x]);
      else for (int x = r.l; x < r.r; x++) d[x] = over(scale(solid ? s[x] | 0xff000000u : s[x], f), d[x]);
      continue;
    }
    for (int x = r.l; x < r.r; x++) {
      float dx = x + .5f - m.x, dy = y + .5f - m.y;
      float u = ((m.d * dx - m.c * dy) / det - dst.l) * sx, v = ((m.a * dy - m.b * dx) / det - dst.t) * sy;
      int ix = std::clamp((int)u + src.l, src.l, src.r - 1), iy = std::clamp((int)v + src.t, src.t, src.b - 1);
      uint32_t s;
      if (rgb565) {
        uint16_t q = ((const uint16_t *)base)[(size_t)iy * desc.stride + ix];
        s = 0xff000000u | (q >> 11) * 255 / 31 | (q >> 5 & 63) * 255 / 63 << 8 | (q & 31) * 255 / 31 << 16;
      } else s = ((const uint32_t *)base)[(size_t)iy * desc.stride + ix];
      if (solid) s |= 0xff000000u;
      d[x] = over(f == 256 ? s : scale(s, f), d[x]);
    }
  }
  AHardwareBuffer_unlock(l->buffer, nullptr);
}

struct Place { Matrix m; Rect clip; float alpha; };
bool enter(Layer *l, Place &p) {  // From the place of the parent to that of l.
  if (l->hidden) return false;
  const Matrix m = p.m;
  Matrix &n = p.m;
  n.a = m.a * l->a + m.c * l->c; n.c = m.a * l->b + m.c * l->d;
  n.b = m.b * l->a + m.d * l->c; n.d = m.b * l->b + m.d * l->d;
  n.x = m.x + m.a * l->x + m.c * l->y;
  n.y = m.y + m.b * l->x + m.d * l->y;
  if (l->crop.valid()) p.clip = intersect(p.clip, bounds(n, l->crop.l, l->crop.t, l->crop.r, l->crop.b));
  p.alpha *= l->alpha;
  return p.clip.valid();
}
bool locate(const Target &t, Layer *l, Place &p) {  // The place of the parent of l.
  if (l == root) { p = {{}, {0, 0, t.width, t.height}, 1}; return true; }
  return l->parent && locate(t, l->parent, p) && enter(l->parent, p);
}
void paint(const Target &t, Layer *l, Place p) {
  if (!enter(l, p)) return;
  std::vector<Layer *> order;
  for (Layer *c : l->children) if (!c->relative) order.push_back(c);
  order.insert(order.end(), l->relatives.begin(), l->relatives.end());
  std::stable_sort(order.begin(), order.end(), [](Layer *a, Layer *b) { return a->z < b->z; });
  auto one = [&](Layer *c) {
    Place from = p;
    if (!c->relative || locate(t, c, from)) paint(t, c, from);
  };
  size_t i = 0;
  for (; i < order.size() && order[i]->z < 0; i++) one(order[i]);
  if (p.alpha > 0) draw(t, l, p.m, p.clip, p.alpha);
  if (l->buffer) drawn = true;
  for (; i < order.size(); i++) one(order[i]);
}

bool transfer(int fd, void *p, size_t n, bool in) {
  auto *c = (char *)p;
  while (n) {
    ssize_t r = in ? read(fd, c, n) : write(fd, c, std::min(n, (size_t)65536));
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return false;
    c += r;
    n -= r;
  }
  return true;
}
// Read a record and the descriptor that may come with it.
bool receive(int from, void *v, size_t size, int *file) {
  *file = -1;
  for (size_t n = 0; n < size;) {
    iovec io = {(char *)v + n, size - n};
    alignas(cmsghdr) char control[CMSG_SPACE(sizeof(int))] = {};
    msghdr m = {};
    m.msg_iov = &io;
    m.msg_iovlen = 1;
    m.msg_control = control;
    m.msg_controllen = sizeof control;
    ssize_t r = recvmsg(from, &m, MSG_CMSG_CLOEXEC);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return false;
    for (cmsghdr *c = CMSG_FIRSTHDR(&m); c; c = CMSG_NXTHDR(&m, c)) {
      if (c->cmsg_level != SOL_SOCKET || c->cmsg_type != SCM_RIGHTS || c->cmsg_len < CMSG_LEN(sizeof(int))) continue;
      if (*file >= 0) close(*file);
      memcpy(file, CMSG_DATA(c), sizeof *file);
    }
    n += r;
  }
  return true;
}
bool send_with(int to, const void *data, size_t size, int file) {
  iovec io = {(void *)data, size};
  alignas(cmsghdr) char control[CMSG_SPACE(sizeof file)] = {};
  msghdr m = {};
  m.msg_iov = &io;
  m.msg_iovlen = 1;
  if (file >= 0) {
    m.msg_control = control;
    m.msg_controllen = sizeof control;
    cmsghdr *c = CMSG_FIRSTHDR(&m);
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    c->cmsg_len = CMSG_LEN(sizeof file);
    memcpy(CMSG_DATA(c), &file, sizeof file);
  }
  return sendmsg(to, &m, MSG_NOSIGNAL) == (ssize_t)size;
}
std::mutex out_mutex;
// No message may be cut off in the middle when the program is replaced.
bool hold_output() {
  for (int i = 0; i < 100; i++, usleep(5000)) if (out_mutex.try_lock()) return true;
  return false;
}
// Asked with out_mutex held: no picture of this process may follow one of another.
bool in_front() { std::lock_guard<std::mutex> g(mutex); return !front; }
// Both sides see the same pixels. The app only writes after AXE_FRAME_DONE.
uint32_t *share(int w, int h) {
  size_t bytes = (size_t)w * h * 4;
  int fd = syscall(SYS_memfd_create, "axe-window", 1u /* MFD_CLOEXEC */);
  if (fd < 0 || ftruncate(fd, bytes)) return nullptr;
  void *p = mmap(nullptr, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  if (p == MAP_FAILED) { close(fd); return nullptr; }
  uint32_t body[] = {AXE_BUFFER, 8, (uint32_t)w, (uint32_t)h};
  std::lock_guard<std::mutex> g(out_mutex);
  bool sent = in_front() && send_with(out_fd, body, sizeof body, fd);
  close(fd);
  if (sent) return (uint32_t *)p;
  munmap(p, bytes);
  return nullptr;
}
int width = 420, height = 800;

void again() { std::lock_guard<std::mutex> g(mutex); whole = dirty = true; }
void present() {
  std::vector<uint32_t> frame, last;
  uint32_t *shared = nullptr;
  int lw = 0, lh = 0;
  timespec previous = {};
  for (;;) {
    int w, h;
    bool all;
    {
      std::unique_lock<std::mutex> g(mutex);
      changed.wait(g, [] { return dirty && acknowledged && !front; });
      w = width;
      h = height;
      timespec now;
      clock_gettime(CLOCK_MONOTONIC, &now);
      int64_t gap = (now.tv_sec - previous.tv_sec) * 1000000000LL + now.tv_nsec - previous.tv_nsec;
      if (gap < 15000000) {
        g.unlock();
        timespec rest = {0, 15000000 - gap};
        nanosleep(&rest, nullptr);
        g.lock();
      }
      clock_gettime(CLOCK_MONOTONIC, &previous);
      dirty = drawn = false;
      frame.assign((size_t)w * h, 0xff000000u);
      if (root) paint({frame.data(), w, h}, root, {{}, {0, 0, w, h}, 1});
      // The picture before stays until this process has one.
      if (whole && !drawn) continue;
      all = std::exchange(whole, false);
    }
    int top = 0, bottom = h, left = 0, right = w;
    if (w == lw && h == lh && !all) {
      size_t row = (size_t)w * 4;
      while (top < bottom && !memcmp(&frame[(size_t)top * w], &last[(size_t)top * w], row)) top++;
      while (bottom > top && !memcmp(&frame[(size_t)(bottom - 1) * w], &last[(size_t)(bottom - 1) * w], row)) bottom--;
      if (top == bottom) continue;
      left = w; right = 0;
      for (int y = top; y < bottom; y++) {
        const uint32_t *a = &frame[(size_t)y * w], *b = &last[(size_t)y * w];
        int x = 0;
        while (x < left && a[x] == b[x]) x++;
        left = std::min(left, x);
        x = w;
        while (x > right && a[x - 1] == b[x - 1]) x--;
        right = std::max(right, x);
      }
    }
    axe_frame f = {(uint32_t)w, (uint32_t)h, (uint32_t)left, (uint32_t)top, (uint32_t)(right - left), (uint32_t)(bottom - top)};
    axe_message m = {AXE_FRAME, sizeof f};
    if (w != lw || h != lh || all) {
      if (shared) munmap(shared, (size_t)lw * lh * 4);
      shared = share(w, h);
      lw = w;
      lh = h;
      if (!shared) {
        if (!in_front()) { lw = lh = 0; again(); continue; }
        LOG("AXE_BUFFER_FAILED %d", errno);
        return;
      }
    }
    for (int y = top; y < bottom; y++) {
      const uint32_t *s = &frame[(size_t)y * w];
      uint32_t *d = shared + (size_t)y * w;
      for (int x = left; x < right; x++) d[x] = (s[x] & 0xff00ff00u) | (s[x] >> 16 & 0xff) | (s[x] & 0xff) << 16;
    }
    struct { axe_message m; axe_frame f; } message = {m, f};
    { std::lock_guard<std::mutex> g(mutex); acknowledged = false; }
    std::lock_guard<std::mutex> g(out_mutex);
    if (!in_front()) { again(); continue; }  // Another process took over.
    if (!transfer(out_fd, &message, sizeof message, false)) return;
    last.swap(frame);
  }
}
}  // namespace
void axe_restart(bool wanted, int width, int height);  // binder.cpp
void axe_picture(std::vector<uint8_t> &&data, int format, int w, int h);  // camera.cpp
void axe_heard(const char *sound, size_t size);  // system.cpp
void axe_may_record(bool yes);
namespace {
void invalidate() { dirty = true; changed.notify_all(); }

// Further processes of the app with activities. Each has a stream like the one
// to the desktop, and this process passes on what belongs to the one in front.
std::map<int, int> screens;  // Process to descriptor.
// Rather lose an event than wait for a process that hangs. With mutex held.
bool tell_front(const axe_event &v) {
  auto s = screens.find(front);
  if (!front || s == screens.end()) return false;
  send(s->second, &v, sizeof v, MSG_NOSIGNAL | MSG_DONTWAIT);
  return true;
}
void relay(int process, int fd) {
  for (;;) {
    axe_message m;
    int file;
    if (!receive(fd, &m, sizeof m, &file)) break;
    std::vector<char> all(sizeof m + (m.length <= 1 << 20 ? m.length : 0));
    memcpy(all.data(), &m, sizeof m);
    if (m.length > 1 << 20 || !transfer(fd, all.data() + sizeof m, m.length, true)) {
      if (file >= 0) close(file);
      break;
    }
    if (m.type == AXE_RESTART) {
      int w, h;
      { std::lock_guard<std::mutex> g(mutex); w = width; h = height; }
      axe_restart(true, w, h);  // Also if another activity started meanwhile.
      kill(getpid(), SIGKILL);
    }
    // Only the first process hears something or knows networks yet.
    if (m.type == AXE_RECORD || m.type == AXE_NEARBY) continue;
    bool picture = m.type == AXE_FRAME || m.type == AXE_BUFFER;
    {
      std::lock_guard<std::mutex> out(out_mutex);
      bool shown;
      { std::lock_guard<std::mutex> g(mutex); shown = front == process; }
      if (!picture || shown) {
        if (file >= 0) send_with(out_fd, all.data(), all.size(), file);
        else transfer(out_fd, all.data(), all.size(), false);
      }
    }
    if (file >= 0) close(file);
  }
  std::lock_guard<std::mutex> g(mutex);
  screens.erase(process);
  close(fd);
}
// True if the event is only for the process in front.
bool pass_on(const axe_event &v) {
  std::lock_guard<std::mutex> g(mutex);
  switch (v.type) {
    case AXE_FRAME_DONE: case AXE_POINTER: case AXE_KEY: case AXE_SCROLL: case AXE_BACK: case AXE_TEXT: return tell_front(v);
    case AXE_RESIZE: tell_front(v);
  }
  return false;
}

struct Transaction {
  std::vector<std::function<void()>> steps;
  std::vector<jobject> committed;
};
inline Transaction *T(jlong t) { return (Transaction *)t; }
template <class F> void step(jlong t, jlong layer, F f) {
  auto *l = (Layer *)layer;
  if (!l) return;
  retain(l);
  T(t)->steps.push_back([l, f] { f(l); release(l); });
}

jlong zero() { return 0; }

// SurfaceControl
jlong sc_create(JNIEnv *, jclass, jobject, jstring, jint w, jint h, jint, jint flags, jlong parent, jobject) {
  std::lock_guard<std::mutex> g(mutex);
  auto *l = new Layer;
  l->hidden = flags & 4;
  l->width = w;
  l->height = h;
  l->opaque = flags & 0x400;
  l->solid = (flags & 0xf0000) == 0x20000;
  attach(l, (Layer *)parent);
  return (jlong)l;
}
void destroy_orphans();
void sc_free(void *p) {
  { std::lock_guard<std::mutex> g(mutex); release((Layer *)p); invalidate(); }
  destroy_orphans();
}
jlong sc_finalizer(JNIEnv *, jclass) { return (jlong)sc_free; }
jlong sc_copy(JNIEnv *, jclass, jlong l) { retain((Layer *)l); return l; }
jlong sc_handle(JNIEnv *, jclass, jlong l) { return l; }
void sc_disconnect(JNIEnv *, jclass, jlong) {}
void t_free(void *p) {
  auto *t = (Transaction *)p;
  JNIEnv *e;
  if (!t->committed.empty() && vm->GetEnv((void **)&e, JNI_VERSION_1_6) == JNI_OK)
    for (jobject o : t->committed) e->DeleteGlobalRef(o);
  delete t;
}
jlong t_create(JNIEnv *, jclass) { return (jlong) new Transaction; }
jlong t_finalizer(JNIEnv *, jclass) { return (jlong)t_free; }
void t_apply(JNIEnv *e, jclass, jlong t, jboolean) {
  {
    std::lock_guard<std::mutex> g(mutex);
    for (auto &f : T(t)->steps) f();
    T(t)->steps.clear();
    invalidate();
  }
  std::vector<jobject> done;
  done.swap(T(t)->committed);
  for (jobject o : done) {
    jclass c = e->GetObjectClass(o);
    e->CallVoidMethod(o, e->GetMethodID(c, "onTransactionCommitted", "()V"));
    e->DeleteGlobalRef(o);
  }
}
void t_merge(JNIEnv *, jclass, jlong t, jlong o) {
  for (auto &f : T(o)->steps) T(t)->steps.push_back(std::move(f));
  for (jobject c : T(o)->committed) T(t)->committed.push_back(c);
  T(o)->steps.clear();
  T(o)->committed.clear();
}
void t_clear(JNIEnv *, jclass, jlong t) { T(t)->steps.clear(); }
void t_committed(JNIEnv *e, jclass, jlong t, jobject l) { T(t)->committed.push_back(e->NewGlobalRef(l)); }
void t_layer(JNIEnv *, jclass, jlong t, jlong l, jint z) { step(t, l, [=](Layer *o) { o->z = z; order_by(o, nullptr); }); }
void t_relative(JNIEnv *, jclass, jlong t, jlong l, jlong other, jint z) {
  retain((Layer *)other);
  step(t, l, [=](Layer *o) { o->z = z; order_by(o, (Layer *)other); release((Layer *)other); });
}
void t_position(JNIEnv *, jclass, jlong t, jlong l, jfloat x, jfloat y) { step(t, l, [=](Layer *o) { o->x = x; o->y = y; }); }
void t_scale(JNIEnv *, jclass, jlong t, jlong l, jfloat x, jfloat y) { step(t, l, [=](Layer *o) { o->a = x; o->d = y; o->b = o->c = 0; }); }
void t_matrix(JNIEnv *, jclass, jlong t, jlong l, jfloat a, jfloat b, jfloat c, jfloat d) {
  step(t, l, [=](Layer *o) { o->a = a; o->c = b; o->b = c; o->d = d; });
}
void t_alpha(JNIEnv *, jclass, jlong t, jlong l, jfloat a) { step(t, l, [=](Layer *o) { o->alpha = a; }); }
void t_color(JNIEnv *e, jclass, jlong t, jlong l, jfloatArray a) {
  float c[3];
  e->GetFloatArrayRegion(a, 0, 3, c);
  float r = c[0], g = c[1], b = c[2];
  step(t, l, [=](Layer *o) { o->color[0] = r; o->color[1] = g; o->color[2] = b; });
}
void t_flags(JNIEnv *, jclass, jlong t, jlong l, jint f, jint mask) {
  step(t, l, [=](Layer *o) { if (mask & 1) o->hidden = f & 1; if (mask & 2) o->opaque = f & 2; });
}
void t_crop(JNIEnv *, jclass, jlong t, jlong l, jint a, jint b, jint c, jint d) { step(t, l, [=](Layer *o) { o->crop = {a, b, c, d}; }); }
void t_dest(JNIEnv *, jclass, jlong t, jlong l, jint a, jint b, jint c, jint d) { step(t, l, [=](Layer *o) { o->dest = {a, b, c, d}; }); }
void t_reparent(JNIEnv *, jclass, jlong t, jlong l, jlong p) {
  retain((Layer *)p);
  step(t, l, [=](Layer *o) { attach(o, (Layer *)p); release((Layer *)p); });
}
void set_buffer(Layer *l, AHardwareBuffer *b) {  // Takes ownership of b.
  if (l->buffer) AHardwareBuffer_release(l->buffer);
  l->buffer = b;
}
extern "C" AHardwareBuffer *AHardwareBuffer_fromHardwareBuffer(JNIEnv *, jobject);
void t_buffer(JNIEnv *e, jclass, jlong t, jlong l, jobject hb, jlong, jobject) {
  AHardwareBuffer *b = hb ? AHardwareBuffer_fromHardwareBuffer(e, hb) : nullptr;
  if (b) AHardwareBuffer_acquire(b);
  step(t, l, [=](Layer *o) { set_buffer(o, b); });
}

// BLASTBufferQueue: the consumer end of a window surface.
struct Queue {
  AImageReader *reader = nullptr;
  ANativeWindow *window = nullptr;
  AImage *current = nullptr;
  Layer *layer = nullptr;
  int width = 0, height = 0;
  bool fit, closed = false;
  int64_t frames = 0;
  std::function<void()> wake;
  AHardwareBuffer *converted[2] = {};
};

// Video decoders and some games send other formats than RGBA. The reader
// refuses those, so they are converted while it picks them up.
struct Item {  // Start of android::BufferItem.
  AHardwareBuffer *buffer;
  void *fence, *fence_time[2];
  Rect crop;
  uint32_t transform, scaling;
  int64_t time;
  bool automatic;
  int32_t dataspace;
};
template <int step> void yuv_row(const uint8_t *y, const uint8_t *cb, const uint8_t *cr, uint32_t *out, int width, const int *k) {
  auto part = [](int v) { return (uint32_t)std::clamp(v >> 16, 0, 255); };
  for (int x = 0; x < width; x++) {
    int l = (y[x] - k[0]) * k[1] + 32768, b = cb[x / 2 * step] - 128, r = cr[x / 2 * step] - 128;
    out[x] = 0xff000000u | part(l + b * k[5]) << 16 | part(l - b * k[3] - r * k[4]) << 8 | part(l + r * k[2]);
  }
}
bool convert(const Item &item, uint32_t *out, size_t stride, int width, int height, const AHardwareBuffer_Desc &from, bool opaque) {
  AHardwareBuffer_Planes p = {};
  if (AHardwareBuffer_lockPlanes(item.buffer, AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN, -1, nullptr, &p)) return false;
  // Without a statement by the decoder: BT.709 for HD, BT.601 below, limited range.
  // The low numbers are names from before Android 7.
  int space = item.dataspace, standard = space == 0x104 ? 1 : space >= 0x101 && space <= 0x103 ? 2 : space >> 16 & 63;
  bool full = space == 0x101 || (space >> 27 & 7) == 1, hd = standard ? standard == 1 : height >= 720;
  float s = 65536 * (full ? 1 : 255 / 224.f);
  static const float weights[3][4] = {{1.402f, .3441f, .7141f, 1.772f}, {1.5748f, .1873f, .4681f, 1.8556f}, {1.4746f, .1646f, .5714f, 1.8814f}};
  const float *c = weights[standard == 6 || standard == 7 ? 2 : hd];
  const int k[] = {full ? 0 : 16, full ? 65536 : (int)(65536 * 255 / 219.f), (int)(c[0] * s), (int)(c[1] * s), (int)(c[2] * s), (int)(c[3] * s)};
  for (int y = 0; y < height; y++) {
    int sy = y + item.crop.t, sx = item.crop.l;
    uint32_t *d = out + (size_t)y * stride;
    auto line = [&](int n, int row) { return (const uint8_t *)p.planes[n].data + (size_t)row * p.planes[n].rowStride; };
    if (p.planeCount >= 3) {
      int step = p.planes[1].pixelStride;
      const uint8_t *cb = line(1, sy / 2) + sx / 2 * step, *cr = line(2, sy / 2) + sx / 2 * step;
      if (step == 1) yuv_row<1>(line(0, sy) + sx, cb, cr, d, width, k);
      else yuv_row<2>(line(0, sy) + sx, cb, cr, d, width, k);
    } else if (from.format == AHARDWAREBUFFER_FORMAT_R5G6B5_UNORM) {
      auto *q = (const uint16_t *)line(0, sy) + sx;
      for (int x = 0; x < width; x++) d[x] = 0xff000000u | (q[x] >> 11) * 255 / 31 | (q[x] >> 5 & 63) * 255 / 63 << 8 | (q[x] & 31) * 255 / 31 << 16;
    } else {
      auto *q = (const uint32_t *)line(0, sy) + sx;
      for (int x = 0; x < width; x++) d[x] = q[x] | (opaque ? 0xff000000u : 0);
    }
  }
  AHardwareBuffer_unlock(item.buffer, nullptr);
  return true;
}
bool convert(const Item &item, AHardwareBuffer *to, int width, int height, const AHardwareBuffer_Desc &from) {
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(to, &desc);
  uint32_t *out;
  if (AHardwareBuffer_lock(to, AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, -1, nullptr, (void **)&out)) return false;
  bool ok = convert(item, out, desc.stride, width, height, from, true);
  AHardwareBuffer_unlock(to, nullptr);
  return ok;
}
void show(Queue *q, Item item, const AHardwareBuffer_Desc &from) {
  Rect whole = {0, 0, (int)from.width, (int)from.height};
  item.crop = intersect(item.crop, whole);
  if (!item.crop.valid()) item.crop = whole;
  int width = item.crop.r - item.crop.l, height = item.crop.b - item.crop.t;
  AHardwareBuffer *shown;
  {
    std::lock_guard<std::mutex> g(mutex);
    shown = q->layer ? q->layer->buffer : nullptr;
  }
  AHardwareBuffer *&to = q->converted[q->converted[0] && q->converted[0] == shown];
  AHardwareBuffer_Desc desc = {};
  if (to) AHardwareBuffer_describe(to, &desc);
  if ((int)desc.width != width || (int)desc.height != height) {
    if (to) AHardwareBuffer_release(to);
    to = nullptr;
    desc = {(uint32_t)width, (uint32_t)height, 1, AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM,
            AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, 0, 0, 0};
    if (AHardwareBuffer_allocate(&desc, &to)) { to = nullptr; return; }
  }
  if (!convert(item, to, width, height, from)) return;
  std::lock_guard<std::mutex> g(mutex);
  q->frames++;
  if (!q->layer || q->closed) return;
  AHardwareBuffer_acquire(to);
  set_buffer(q->layer, to);
  invalidate();
}
thread_local Queue *receiving;
void available(void *context, AImageReader *reader) {
  auto *q = (Queue *)context;
  AImage *image = nullptr;
  receiving = q;
  media_status_t status = AImageReader_acquireLatestImage(reader, &image);
  receiving = nullptr;
  if (status != AMEDIA_OK || !image) return;
  AHardwareBuffer *b = nullptr;
  AImage_getHardwareBuffer(image, &b);
  AImage *old;
  {
    std::lock_guard<std::mutex> g(mutex);
    old = q->current;
    q->current = image;
    q->frames++;
    if (q->layer && b && !q->closed) {
      AHardwareBuffer_acquire(b);
      set_buffer(q->layer, b);
      invalidate();
    }
  }
  if (old) AImage_delete(old);
}
jlong q_create(JNIEnv *, jclass, jstring, jboolean fit) { auto *q = new Queue; q->fit = fit; return (jlong)q; }
void q_update(JNIEnv *, jclass, jlong p, jlong layer, jlong w, jlong h, jint) {
  auto *q = (Queue *)p;
  w = std::max<jlong>(w, 1);
  h = std::max<jlong>(h, 1);
  if (!q->reader) {
    AImageReader_newWithUsage(w, h, AIMAGE_FORMAT_RGBA_8888,
        AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, 3, &q->reader);
    if (!q->reader) return;
    AImageReader_getWindow(q->reader, &q->window);
    AImageReader_ImageListener listener = {q, available};
    AImageReader_setImageListener(q->reader, &listener);
  } else if (q->width != w || q->height != h) {
    ANativeWindow_setBuffersGeometry(q->window, w, h, 0);
  }
  q->width = w;
  q->height = h;
  std::lock_guard<std::mutex> g(mutex);
  if (q->layer != (Layer *)layer) {
    release(q->layer);
    q->layer = (Layer *)layer;
    retain(q->layer);
  }
  if (q->fit && q->layer) q->layer->dest = {0, 0, (int)w, (int)h};
}
jobject q_surface(JNIEnv *e, jclass, jlong p, jboolean) {
  auto *q = (Queue *)p;
  return q->window ? ANativeWindow_toSurface(e, q->window) : nullptr;
}
void q_destroy(JNIEnv *, jclass, jlong p) {
  auto *q = (Queue *)p;
  AImage *old;
  {
    std::lock_guard<std::mutex> g(mutex);
    q->closed = true;
    old = q->current;
    q->current = nullptr;
    release(q->layer);
    q->layer = nullptr;
  }
  if (q->reader) {
    AImageReader_setImageListener(q->reader, nullptr);
    if (old) AImage_delete(old);
    AImageReader_delete(q->reader);
  }
  for (AHardwareBuffer *b : q->converted) if (b) AHardwareBuffer_release(b);
  delete q;
}
void orphan(Queue *q) { q->layer = nullptr; orphans.push_back(q); }
void destroy_orphans() {
  std::vector<Queue *> all;
  { std::lock_guard<std::mutex> g(mutex); all.swap(orphans); }
  for (Queue *q : all) q_destroy(nullptr, nullptr, (jlong)q);
}
jlong q_frame(JNIEnv *, jclass, jlong p) { return ((Queue *)p)->frames; }
jboolean q_same(JNIEnv *, jclass, jlong p, jlong l) { return ((Queue *)p)->layer == (Layer *)l; }
void q_merge(JNIEnv *e, jclass c, jlong, jlong t, jlong) { t_apply(e, c, t, false); }
jboolean q_sync(JNIEnv *e, jclass, jlong, jobject consumer, jboolean) {
  // Frames need no cross-process synchronization. Complete it at once.
  jclass tc = e->FindClass("android/view/SurfaceControl$Transaction");
  jobject t = e->NewObject(tc, e->GetMethodID(tc, "<init>", "()V"));
  jclass cc = e->FindClass("java/util/function/Consumer");
  e->CallVoidMethod(consumer, e->GetMethodID(cc, "accept", "(Ljava/lang/Object;)V"), t);
  return true;
}
jobject q_gather(JNIEnv *e, jclass, jlong, jlong) {
  jclass tc = e->FindClass("android/view/SurfaceControl$Transaction");
  return e->NewObject(tc, e->GetMethodID(tc, "<init>", "()V"));
}

// Moves the native reference of a new Surface object to the caller.
jlong surface_from_queue(JNIEnv *e, jclass c, jlong current, jlong p) {
  jobject s = q_surface(e, c, p, false);
  if (!s) return 0;
  jfieldID field = e->GetFieldID(c, "mNativeObject", "J");
  jlong native = e->GetLongField(s, field);
  if (native != current) e->SetLongField(s, field, 0);
  e->CallVoidMethod(s, e->GetMethodID(c, "release", "()V"));
  e->DeleteLocalRef(s);
  return native;
}

jlong surface_from_layer(JNIEnv *e, jclass c, jlong current, jlong layer) {
  auto *l = (Layer *)layer;
  if (!l) return 0;
  Queue *q;
  { std::lock_guard<std::mutex> g(mutex); q = l->own; }
  if (!q) {
    q = (Queue *)q_create(e, c, nullptr, false);
    q_update(e, c, (jlong)q, 0, l->width, l->height, 0);
    std::lock_guard<std::mutex> g(mutex);
    q->layer = l;  // Not counted: the layer owns the queue.
    l->own = q;
  }
  return surface_from_queue(e, c, current, (jlong)q);
}
jlong surface_of_layer(JNIEnv *e, jclass c, jlong layer) { return surface_from_layer(e, c, 0, layer); }

jlong session_create(JNIEnv *, jclass) { return 1; }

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
  bind(e, "android/view/Surface", {
      {"nativeGetFromBlastBufferQueue", "(JJ)J", (void *)surface_from_queue},
      {"nativeGetFromSurfaceControl", "(JJ)J", (void *)surface_from_layer},
      {"nativeCreateFromSurfaceControl", "(J)J", (void *)surface_of_layer}});
  bind(e, "android/view/SurfaceSession", {{"nativeCreate", "()J", (void *)session_create}});
  bind(e, "android/graphics/BLASTBufferQueue", {
      {"nativeCreate", "(Ljava/lang/String;Z)J", (void *)q_create},
      {"nativeGetSurface", "(JZ)Landroid/view/Surface;", (void *)q_surface},
      {"nativeDestroy", "(J)V", (void *)q_destroy},
      {"nativeSyncNextTransaction", "(JLjava/util/function/Consumer;Z)Z", (void *)q_sync},
      {"nativeUpdate", "(JJJJI)V", (void *)q_update},
      {"nativeMergeWithNextTransaction", "(JJJ)V", (void *)q_merge},
      {"nativeGetLastAcquiredFrameNum", "(J)J", (void *)q_frame},
      {"nativeIsSameSurfaceControl", "(JJ)Z", (void *)q_same},
      {"nativeGatherPendingTransactions", "(JJ)Landroid/view/SurfaceControl$Transaction;", (void *)q_gather}});
  bind(e, "android/view/SurfaceControl", {
      {"nativeCreate", "(Landroid/view/SurfaceSession;Ljava/lang/String;IIIIJLandroid/os/Parcel;)J", (void *)sc_create},
      {"nativeCopyFromSurfaceControl", "(J)J", (void *)sc_copy},
      {"nativeGetNativeSurfaceControlFinalizer", "()J", (void *)sc_finalizer},
      {"nativeDisconnect", "(J)V", (void *)sc_disconnect},
      {"nativeGetHandle", "(J)J", (void *)sc_handle},
      {"nativeCreateTransaction", "()J", (void *)t_create},
      {"nativeGetNativeTransactionFinalizer", "()J", (void *)t_finalizer},
      {"nativeApplyTransaction", "(JZ)V", (void *)t_apply},
      {"nativeMergeTransaction", "(JJ)V", (void *)t_merge},
      {"nativeClearTransaction", "(J)V", (void *)t_clear},
      {"nativeAddTransactionCommittedListener", "(JLandroid/view/SurfaceControl$TransactionCommittedListener;)V", (void *)t_committed},
      {"nativeSetLayer", "(JJI)V", (void *)t_layer},
      {"nativeSetRelativeLayer", "(JJJI)V", (void *)t_relative},
      {"nativeSetPosition", "(JJFF)V", (void *)t_position},
      {"nativeSetScale", "(JJFF)V", (void *)t_scale},
      {"nativeSetMatrix", "(JJFFFF)V", (void *)t_matrix},
      {"nativeSetAlpha", "(JJF)V", (void *)t_alpha},
      {"nativeSetColor", "(JJ[F)V", (void *)t_color},
      {"nativeSetFlags", "(JJII)V", (void *)t_flags},
      {"nativeSetWindowCrop", "(JJIIII)V", (void *)t_crop},
      {"nativeSetDestinationFrame", "(JJIIII)V", (void *)t_dest},
      {"nativeReparent", "(JJJ)V", (void *)t_reparent},
      {"nativeSetBuffer", "(JJLandroid/hardware/HardwareBuffer;JLjava/util/function/Consumer;)V", (void *)t_buffer}});
  redirect(e, "android/view/SurfaceControl", sc_free);
  redirect(e, "android/view/SurfaceControl$Transaction", t_free);
}
void host_root(JNIEnv *, jclass, jlong l) { std::lock_guard<std::mutex> g(mutex); root = (Layer *)l; retain(root); }
jboolean host_connect(JNIEnv *, jclass) {
  const char *in = getenv("AXE_IN_FD"), *out = getenv("AXE_OUT_FD");
  if (!in || !out) return false;
  in_fd = atoi(in);
  out_fd = atoi(out);
  if (getenv("AXE_PROCESS")) {
    fcntl(in_fd, F_SETFD, FD_CLOEXEC);
    whole = true;
  }
  std::thread(present).detach();
  return true;
}
void host_size(JNIEnv *, jclass, jint w, jint h) {
  std::lock_guard<std::mutex> g(mutex);
  width = w;
  height = h;
  invalidate();
}
jlongArray host_next(JNIEnv *e, jclass) {
  axe_event v;
  int file;
  for (;;) {
    if (!receive(in_fd, &v, sizeof v, &file)) return nullptr;
    if (v.type != AXE_FILE && v.type != AXE_ANSWER && file >= 0) close(file);
    if (v.type == AXE_SOUND) {
      std::vector<char> sound(std::clamp(v.a, 0, 65536));
      if (!transfer(in_fd, sound.data(), sound.size(), true)) return nullptr;
      axe_heard(sound.data(), sound.size());
      continue;
    }
    if (v.type == AXE_PICTURE) {
      std::vector<uint8_t> picture(std::clamp(v.a, 0, 8 << 20));
      if (!transfer(in_fd, picture.data(), picture.size(), true)) return nullptr;
      axe_picture(std::move(picture), v.b, v.c, v.d);
      continue;
    }
    if (pass_on(v)) continue;
    if (v.type != AXE_FRAME_DONE && v.type != AXE_SHOW) break;
    std::lock_guard<std::mutex> g(mutex);
    if (v.type == AXE_SHOW) whole = dirty = true;
    acknowledged = true;
    changed.notify_all();
  }
  if (v.type == AXE_RESIZE) host_size(e, nullptr, v.a, v.b);
  if (v.type == AXE_FILE || v.type == AXE_ANSWER) v.d = file;
  std::vector<jlong> values = {v.type, v.a, v.b, v.c, v.d};
  if (v.type == AXE_CLIP || v.type == AXE_FILE || v.type == AXE_ANSWER || v.type == AXE_NEARBY_NEWS) {
    std::vector<uint8_t> text(std::clamp(v.a, 0, 1 << 20));
    if (!transfer(in_fd, text.data(), text.size(), true)) return nullptr;
    values.insert(values.end(), text.begin(), text.end());
  }
  jlongArray a = e->NewLongArray(values.size());
  e->SetLongArrayRegion(a, 0, values.size(), values.data());
  return a;
}
void host_send(JNIEnv *e, jclass, jint type, jbyteArray data) {
  if (out_fd < 0) return;
  axe_message m = {(uint32_t)type, (uint32_t)e->GetArrayLength(data)};
  std::vector<jbyte> b(sizeof m + m.length);
  memcpy(b.data(), &m, sizeof m);
  e->GetByteArrayRegion(data, 0, m.length, b.data() + sizeof m);
  std::lock_guard<std::mutex> g(out_mutex);
  transfer(out_fd, b.data(), b.size(), false);
}
}  // namespace

// A further process asks the first to start the app again.
bool axe_ask_restart() {
  if (out_fd < 0) return false;
  const axe_message m = {AXE_RESTART, 0};
  std::lock_guard<std::mutex> g(out_mutex);
  return transfer(out_fd, (void *)&m, sizeof m, false);
}
JavaVM *axe_vm() { return vm; }
bool axe_pixels(AHardwareBuffer *b, ARect crop, int dataspace, bool opaque, std::vector<uint32_t> &out, int &width, int &height) {
  AHardwareBuffer_Desc from;
  AHardwareBuffer_describe(b, &from);
  Item item = {};
  item.buffer = b;
  item.dataspace = dataspace;
  Rect whole = {0, 0, (int)from.width, (int)from.height};
  item.crop = intersect({crop.left, crop.top, crop.right, crop.bottom}, whole);
  if (!item.crop.valid()) item.crop = whole;
  width = item.crop.r - item.crop.l;
  height = item.crop.b - item.crop.t;
  out.resize((size_t)width * height);
  // RGBX has no transparency, its last byte means nothing.
  return convert(item, out.data(), width, width, height, from, opaque || from.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM);
}
void axe_send(uint32_t type, const char *text) {
  if (out_fd < 0) return;
  std::vector<char> message(sizeof(axe_message) + strlen(text));
  axe_message m = {type, (uint32_t)strlen(text)};
  memcpy(message.data(), &m, sizeof m);
  memcpy(message.data() + sizeof m, text, m.length);
  std::lock_guard<std::mutex> g(out_mutex);
  transfer(out_fd, message.data(), message.size(), false);
}
void axe_record(bool on) { axe_send(AXE_RECORD, on ? "1" : "0"); }
bool axe_hold_output() { return hold_output(); }
void axe_images(JNIEnv *e);  // images.cpp
void axe_camera(JNIEnv *e);  // camera.cpp
void axe_textures(JNIEnv *e);  // textures.cpp
// binder.cpp
void axe_binder_root(uint64_t object, uint64_t cookie);
int axe_binder_parent();
int axe_binder_spawn(const char *name, bool isolated, int screen, int width, int height);
namespace {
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
// Offer an object of this process to the others.
void host_offer(JNIEnv *e, jclass, jobject object) {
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
  axe_binder_root((uint64_t)weak(base(binder)), (uint64_t)binder);
}
// What the first process offers. Null in that process.
jobject host_parent(JNIEnv *e, jclass) {
  const int handle = axe_binder_parent();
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
// Show the windows of another process, or of this one with 0.
void host_front(JNIEnv *, jclass, jint process) {
  std::lock_guard<std::mutex> g(mutex);
  if (front == process) return;
  front = process;
  tell_front({AXE_RESIZE, width, height, 0, 0, {}});
  tell_front({AXE_SHOW, 0, 0, 0, 0, {}});
  if (!process) { whole = acknowledged = true; invalidate(); }
}
void host_restart(JNIEnv *, jclass, jboolean wanted, jint w, jint h) { axe_restart(wanted, w, h); }
jint host_spawn(JNIEnv *e, jclass, jstring name, jboolean isolated, jboolean window) {
  int pair[2] = {-1, -1}, w, h;
  if (window && socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair)) return -1;
  { std::lock_guard<std::mutex> g(mutex); w = width; h = height; }
  const char *n = e->GetStringUTFChars(name, nullptr);
  const int number = axe_binder_spawn(n, isolated, pair[1], w, h);
  e->ReleaseStringUTFChars(name, n);
  if (window) {
    close(pair[1]);
    if (number < 0) { close(pair[0]); return number; }
    { std::lock_guard<std::mutex> g(mutex); screens[number] = pair[0]; }
    std::thread(relay, number, pair[0]).detach();
  }
  return number;
}
}  // namespace
// The reader calls this for each frame of a window surface.
#define EXPORTED extern "C" __attribute__((visibility("default")))
EXPORTED int axe_acquire(void *consumer, void *frame, int64_t when, bool wait) __asm__("_ZN7android18BufferItemConsumer13acquireBufferEPNS_10BufferItemElb");
int axe_acquire(void *consumer, void *frame, int64_t when, bool wait) {
  static const auto acquire = (int (*)(void *, void *, int64_t, bool))dlsym(RTLD_NEXT, "_ZN7android18BufferItemConsumer13acquireBufferEPNS_10BufferItemElb");
  static const auto release = (int (*)(void *, const void *, const void *))dlsym(RTLD_NEXT, "_ZN7android18BufferItemConsumer13releaseBufferERKNS_10BufferItemERKNS_2spINS_5FenceEEE");
  static const void *no_fence = dlsym(RTLD_DEFAULT, "_ZN7android5Fence8NO_FENCE" "E");
  Queue *q = receiving;
  int error = acquire(consumer, frame, when, wait);
  if (error || !q || !release || !no_fence) return error;
  const Item &item = *(const Item *)frame;
  if (!item.buffer) return error;
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(item.buffer, &desc);
  if (desc.format == AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM) return error;
  show(q, item, desc);
  release(consumer, frame, no_fence);
  return 2;  // No buffer available: nothing is left for the reader.
}
void keep_log();
void axe_attach(JavaVM *);
extern "C" __attribute__((visibility("default"))) jint JNI_OnLoad(JavaVM *v, void *) {
  keep_log();
  vm = v;
  axe_attach(v);
  JNIEnv *e;
  if (v->GetEnv((void **)&e, JNI_VERSION_1_6)) return -1;
  axe_images(e);
  axe_camera(e);
  axe_textures(e);
  axe_library(e);
  bind(e, "org/anyos/axe/Host", {
      {"bind", "()V", (void *)host_bind},
      {"stub", "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;)V", (void *)stub},
      {"connect", "()Z", (void *)host_connect},
      {"next", "()[J", (void *)host_next},
      {"send", "(I[B)V", (void *)host_send},
      {"size", "(II)V", (void *)host_size},
      {"setRoot", "(J)V", (void *)host_root},
      {"token", "()Landroid/os/IBinder;", (void *)host_token},
      {"offer", "(Landroid/os/IBinder;)V", (void *)host_offer},
      {"parent", "()Landroid/os/IBinder;", (void *)host_parent},
      {"spawn", "(Ljava/lang/String;ZZ)I", (void *)host_spawn},
      {"front", "(I)V", (void *)host_front},
      {"network", "(I)V", (void *)host_network},
      {"mayRecord", "(Z)V", (void *)+[](JNIEnv *, jclass, jboolean yes) { axe_may_record(yes); }},
      {"restart", "(ZII)V", (void *)host_restart}});
  return e->ExceptionCheck() ? -1 : JNI_VERSION_1_6;
}
