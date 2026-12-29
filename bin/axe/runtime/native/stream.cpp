#include "stream.h"
#include "shared.h"
#include "camera.h"
#include "display.h"
#include "layers.h"
#include "process.h"
#include "protocol.h"
#include "sound.h"

#include <android/log.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#include <algorithm>
#include <map>
#include <mutex>
#include <thread>
#include <utility>
#include <vector>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "AXE", __VA_ARGS__)

namespace axe {
namespace {
bool whole;     // Send everything, the desktop has the picture of another process.
int front;      // The process whose activity is on top, 0 for this one.
int out_fd = -1, in_fd = -1;
bool passing;    // The window may go while the process stays.
bool attached = true;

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
bool in_front() { std::lock_guard<std::mutex> g(mutex); return !front && attached; }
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
// The window is gone, the reader of its events notices too.
void lost() { std::lock_guard<std::mutex> g(mutex); attached = false; whole = dirty = true; }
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
      changed.wait(g, [] { return dirty && acknowledged && !front && attached; });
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
      // The picture before stays: this process has none yet, one page follows
      // another, or the last page is gone and the window about to close.
      if (!drawn) continue;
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
        if (!passing) return;
        lost();
        lw = lh = 0;
        continue;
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
    if (!transfer(out_fd, &message, sizeof message, false)) {
      if (!passing) return;
      lost();
      continue;
    }
    last.swap(frame);
  }
}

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
  bool ends = false;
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
      axe_end_soon(w, h);
      ends = true;
      continue;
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
  if (ends) axe_end_now();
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

}  // namespace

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
  axe_shared_start();
  return true;
}
void host_attach(JNIEnv *, jclass, jint fd) {
  std::lock_guard<std::mutex> out(out_mutex);
  std::lock_guard<std::mutex> g(mutex);
  in_fd = out_fd = fd;
  if (!std::exchange(passing, true)) std::thread(present).detach();
  attached = acknowledged = whole = true;
  tell_front({AXE_SHOW, 0, 0, 0, 0, {}});
  invalidate();
}
// Called by the reader of the events, so nobody reads any more.
void host_detach(JNIEnv *, jclass) {
  std::lock_guard<std::mutex> out(out_mutex);
  std::lock_guard<std::mutex> g(mutex);
  attached = false;
  if (out_fd >= 0) close(out_fd);
  in_fd = out_fd = -1;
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
    bool open = receive(in_fd, &v, sizeof v, &file);
    // The services that all apps share live longer than their window.
    if ((!open || v.type == AXE_CLOSE) && !passing) axe_stay_closed();
    if (!open) return nullptr;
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

// Show the windows of another process, or of this one with 0.
void host_front(JNIEnv *, jclass, jint process) {
  std::lock_guard<std::mutex> g(mutex);
  if (front == process) return;
  front = process;
  tell_front({AXE_RESIZE, width, height, 0, 0, {}});
  tell_front({AXE_SHOW, 0, 0, 0, 0, {}});
  if (!process) { whole = acknowledged = true; invalidate(); }
}

jint host_spawn(JNIEnv *e, jclass, jstring name, jboolean isolated, jboolean window) {
  int pair[2] = {-1, -1}, w, h;
  if (window && socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair)) return -1;
  { std::lock_guard<std::mutex> g(mutex); w = width; h = height; }
  const char *n = e->GetStringUTFChars(name, nullptr);
  const int number = axe_spawn(n, isolated, pair[1], w, h);
  e->ReleaseStringUTFChars(name, n);
  if (window) {
    close(pair[1]);
    if (number < 0) { close(pair[0]); return number; }
    { std::lock_guard<std::mutex> g(mutex); screens[number] = pair[0]; }
    std::thread(relay, number, pair[0]).detach();
  }
  return number;
}
}  // namespace axe

using namespace axe;

// A further process asks the first to start the app again.
bool axe_ask_restart() {
  if (out_fd < 0) return false;
  const axe_message m = {AXE_RESTART, 0};
  std::lock_guard<std::mutex> g(out_mutex);
  return transfer(out_fd, (void *)&m, sizeof m, false);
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
bool axe_pass(uint32_t type, int fd) {
  if (out_fd < 0) return false;
  const axe_message m = {type, 0};
  std::lock_guard<std::mutex> g(out_mutex);
  return send_with(out_fd, &m, sizeof m, fd);
}
void axe_record(bool on) { axe_send(AXE_RECORD, on ? "1" : "0"); }
bool axe_hold_output() { return hold_output(); }
