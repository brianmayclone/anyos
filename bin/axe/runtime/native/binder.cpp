// Binder between the processes of one app, without a driver in the kernel.
// The first process starts the others and is connected to each by a socket.
// It passes on what one of them sends to another. libbinder sees the usual
// protocol: its commands are carried out here instead of in an ioctl.
//
// An object belongs to the process that made it and is named by process and
// address everywhere. Its owner counts how often others were given it, they
// say how many of these they no longer need.
#include "library.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/android/binder.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#include <atomic>
#include <condition_variable>
#include <deque>
#include <map>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include <android/log.h>

#define EXPORT extern "C" __attribute__((visibility("default")))
#define WARN(...) __android_log_print(ANDROID_LOG_WARN, "AXE", "binder: " __VA_ARGS__)

extern char **environ;

namespace {
using u32 = uint32_t;
using u64 = uint64_t;
using Lock = std::unique_lock<std::mutex>;

enum Kind : u32 { CALL, REPLY, LOST, KEEP, RELEASE, GONE };
enum { FIRST = 1, CHAIN = 8, INLINE = 32 << 10, DESCRIPTORS = 250, LIMIT = 16 << 20 };

// Calls that wait for this one. One that comes back must reach the thread that waits.
struct Step { u32 process, pad; u64 call; };
struct Head {
  Kind kind;
  u32 from, to, flags;
  u64 call, object, cookie;
  u32 code, size, objects, descriptors;  // descriptors: without the one of a large payload
  int32_t pid, uid;
  u32 depth, outside;  // outside: the payload is in a file of its own
  Step chain[CHAIN];
};
struct Message {
  Head head{};
  std::string payload;  // data, offsets (u64), owner of each object (u32)
  std::vector<int> files;
  void close_files() { for (int f : files) close(f); files.clear(); }
};

struct Frame { u32 process; u64 call; u32 depth; Step chain[CHAIN]; };
struct Work {
  std::string bytes;
  bool served = false;  // starts to serve a call that wants a reply
  Frame frame{};
};
struct Thread {
  std::condition_variable wake;
  std::deque<Work> todo;
  std::vector<Frame> frames;
  int waiting = 0;
  bool pool = false;
};
struct Node {
  u64 cookie = 0;
  std::map<u32, long> held;  // by process
  bool busy = false;         // one-way calls to one object keep their order
  std::deque<Work> later;
};
struct Handle {
  u32 owner;
  u64 object, cookie;
  long strong = 0, buffers = 0, given = 0;
  std::vector<u64> deaths;
};
struct Buffer { std::vector<u32> handles; std::vector<u64> nodes; u64 ordered = 0; };
struct Call { Thread *thread; u32 process; };
struct Link { int fd = -1; pid_t pid = 0; bool isolated = false; bool dead = false; std::mutex sending; };

std::mutex lock;
std::condition_variable idle;
std::deque<Work> todo;
std::map<u64, Node> nodes;
std::vector<Handle> handles(1);
std::map<std::pair<u32, u64>, u32> known;
std::map<u64, Buffer> buffers;
std::map<u64, Call> calls;
std::map<u32, Link *> links;
u32 self = FIRST, next_process = FIRST + 1;
u64 next_call = 1, root_object, root_cookie;
int ready, requested, started, most = 15;
std::vector<std::string> command;
pid_t main_process;
int output[3] = {-1, -1, -1};  // The app may put its own in the place of 1 and 2.

Thread &thread() {
  // Not destroyed, as other destructors of the thread may still use Binder.
  static thread_local Thread *t = new Thread;
  return *t;
}
template <class T> void put(std::string &s, const T &v) { s.append((const char *)&v, sizeof v); }
Work word(u32 command) { Work w; put(w.bytes, command); return w; }
template <class T> Work word(u32 command, const T &v) { Work w = word(command); put(w.bytes, v); return w; }
Work about(u32 command, u64 object, u64 cookie) { return word(command, binder_ptr_cookie{object, cookie}); }

void queue(Work w) { todo.push_back(std::move(w)); idle.notify_one(); }

Link *link_to(u32 process) {
  if (process == self) return nullptr;
  auto l = links.find(self == FIRST ? process : (u32)FIRST);
  return l == links.end() || l->second->dead ? nullptr : l->second;
}

// Never called with the lock: the other side may be slow to read.
bool post(Link *l, Message &m) {
  if (!l) return false;
  int outside = -1;
  std::vector<int> files = m.files;
  m.head.descriptors = files.size();
  m.head.outside = m.payload.size() > INLINE;
  iovec parts[2] = {{&m.head, sizeof m.head}, {m.payload.data(), m.payload.size()}};
  if (m.head.outside) {
    outside = syscall(__NR_memfd_create, "parcel", 1);
    size_t done = 0;
    while (outside >= 0 && done < m.payload.size()) {
      ssize_t n = pwrite(outside, m.payload.data() + done, m.payload.size() - done, done);
      if (n <= 0) break;
      done += n;
    }
    if (done < m.payload.size()) { if (outside >= 0) close(outside); return false; }
    files.push_back(outside);
  }
  alignas(cmsghdr) char control[CMSG_SPACE(sizeof(int) * (DESCRIPTORS + 1))];
  msghdr h{};
  h.msg_iov = parts;
  h.msg_iovlen = m.head.outside || m.payload.empty() ? 1 : 2;
  if (!files.empty()) {
    h.msg_control = control;
    h.msg_controllen = CMSG_SPACE(sizeof(int) * files.size());
    cmsghdr *c = CMSG_FIRSTHDR(&h);
    c->cmsg_level = SOL_SOCKET;
    c->cmsg_type = SCM_RIGHTS;
    c->cmsg_len = CMSG_LEN(sizeof(int) * files.size());
    memcpy(CMSG_DATA(c), files.data(), sizeof(int) * files.size());
  }
  ssize_t n;
  {
    std::lock_guard g(l->sending);
    while ((n = sendmsg(l->fd, &h, MSG_NOSIGNAL)) < 0 && errno == EINTR) {}
  }
  if (outside >= 0) close(outside);
  return n >= 0;
}

bool fetch(int fd, Message &m) {
  char data[INLINE];
  alignas(cmsghdr) char control[CMSG_SPACE(sizeof(int) * (DESCRIPTORS + 1))];
  iovec parts[2] = {{&m.head, sizeof m.head}, {data, sizeof data}};
  msghdr h{};
  h.msg_iov = parts;
  h.msg_iovlen = 2;
  h.msg_control = control;
  h.msg_controllen = sizeof control;
  ssize_t n;
  while ((n = recvmsg(fd, &h, MSG_CMSG_CLOEXEC)) < 0 && errno == EINTR) {}
  for (cmsghdr *c = n > 0 ? CMSG_FIRSTHDR(&h) : nullptr; c; c = CMSG_NXTHDR(&h, c))
    if (c->cmsg_level == SOL_SOCKET && c->cmsg_type == SCM_RIGHTS) {
      size_t count = (c->cmsg_len - CMSG_LEN(0)) / sizeof(int), had = m.files.size();
      m.files.resize(had + count);
      memcpy(m.files.data() + had, CMSG_DATA(c), count * sizeof(int));
    }
  if (n < (ssize_t)sizeof m.head) return false;
  const u64 size = u64(m.head.size) + u64(m.head.objects) * 12;
  if (size > LIMIT || m.files.size() != m.head.descriptors + (m.head.outside ? 1 : 0)) return false;
  if (m.head.outside) {
    int f = m.files.back();
    m.files.pop_back();
    m.payload.resize(size);
    size_t done = 0;
    while (done < size) {
      ssize_t r = pread(f, m.payload.data() + done, size - done, done);
      if (r <= 0) break;
      done += r;
    }
    close(f);
    return done == size;
  }
  if (u64(n) != sizeof m.head + size) return false;
  m.payload.assign(data, size);
  return true;
}

void unhold(u64 object, u32 process, long count) {
  auto n = nodes.find(object);
  if (n == nodes.end()) return;
  auto h = n->second.held.find(process);
  if (h == n->second.held.end()) return;
  if ((h->second -= count) <= 0) n->second.held.erase(h);
  if (!n->second.held.empty()) return;
  const u64 cookie = n->second.cookie;
  nodes.erase(n);
  Work w = about(BR_RELEASE, object, cookie);
  w.bytes += about(BR_DECREFS, object, cookie).bytes;
  queue(std::move(w));
}

// What to tell the owner once nobody here uses a handle.
void let_go(u32 handle, std::vector<Message> &out) {
  Handle &h = handles[handle];
  if (h.strong > 0 || h.buffers > 0 || !h.given || !h.object) return;
  Message m;
  m.head.kind = RELEASE;
  m.head.to = h.owner;
  m.head.object = h.object;
  m.head.call = h.given;
  h.given = 0;
  out.push_back(std::move(m));
}

u32 handle_for(u32 owner, u64 object, u64 cookie) {
  auto [k, fresh] = known.try_emplace({owner, object}, handles.size());
  if (fresh) handles.push_back({owner, object, cookie});
  else handles[k->second].cookie = cookie;
  return k->second;
}

void send_all(std::vector<Message> &out) {
  for (Message &m : out) {
    m.head.from = self;
    Link *l;
    { Lock g(lock); l = link_to(m.head.to); }
    post(l, m);
  }
}

// Another process may only name what it was given: objects are addresses here.
Node *given(u64 object, u32 process) {
  auto n = nodes.find(object);
  return n != nodes.end() && n->second.held.count(process) ? &n->second : nullptr;
}

// Nothing in a message is trusted, its sender may be isolated.
bool sound(const Message &m) {
  const char *data = m.payload.data();
  u64 end = 0, files = 0;
  for (u32 i = 0; i < m.head.objects; i++) {
    u64 at;
    u32 owner;
    memcpy(&at, data + m.head.size + i * 8, 8);
    memcpy(&owner, data + m.head.size + m.head.objects * 8 + i * 4, 4);
    if (at < end || at % 4 || at > m.head.size || m.head.size - at < sizeof(flat_binder_object)) return false;
    end = at + sizeof(flat_binder_object);
    flat_binder_object o;
    memcpy(&o, data + at, sizeof o);
    switch (o.hdr.type) {
      case BINDER_TYPE_FD: files++; break;
      case BINDER_TYPE_BINDER: if (o.binder && owner == self && !given(o.binder, m.head.from)) return false; break;
      case BINDER_TYPE_WEAK_BINDER: case BINDER_TYPE_WEAK_HANDLE: break;
      default: return false;
    }
  }
  return files == m.files.size();
}

// A parcel arrives: give its objects the names they have here.
bool unpack(Message &m, Work &w, Buffer &b, u32 command) {
  if (!sound(m)) { WARN("process %u sent a broken parcel", m.head.from); return false; }
  const u32 size = m.head.size, objects = m.head.objects;
  const size_t aligned = (size + 7) & ~7u;
  char *memory = (char *)malloc(aligned + objects * 8 + 8);
  memcpy(memory, m.payload.data(), size);
  auto *offsets = (u64 *)(memory + aligned);
  memcpy(offsets, m.payload.data() + size, objects * 8);
  std::vector<u32> owners(objects);
  memcpy(owners.data(), m.payload.data() + size + objects * 8, objects * 4);
  size_t used = 0;
  for (u32 i = 0; i < objects; i++) {
    flat_binder_object o;
    memcpy(&o, memory + offsets[i], sizeof o);
    if (o.hdr.type == BINDER_TYPE_FD) {
      o.binder = 0;
      o.handle = m.files[used++];
    } else if (o.hdr.type != BINDER_TYPE_BINDER || !o.binder) {
      o.binder = o.cookie = 0;
    } else {
      if (owners[i] == self) {
        o.cookie = nodes[o.binder].cookie;
        nodes[o.binder].held[self]++;
        b.nodes.push_back(o.binder);
      } else {
        const u32 h = handle_for(owners[i], o.binder, o.cookie);
        handles[h].given++;
        handles[h].buffers++;
        b.handles.push_back(h);
        o.hdr.type = BINDER_TYPE_HANDLE;
        o.binder = 0;
        o.handle = h;
        o.cookie = 0;
      }
    }
    memcpy(memory + offsets[i], &o, sizeof o);
  }
  m.files.clear();
  binder_transaction_data t{};
  t.target.ptr = m.head.object;
  t.cookie = m.head.cookie;
  t.code = m.head.code;
  t.flags = m.head.flags;
  t.sender_pid = m.head.pid;
  t.sender_euid = m.head.uid;
  t.data_size = size;
  t.offsets_size = objects * 8;
  t.data.ptr.buffer = (binder_uintptr_t)memory;
  t.data.ptr.offsets = (binder_uintptr_t)offsets;
  put(w.bytes, command);
  put(w.bytes, t);
  return true;
}

void finish(u64 call, Work w) {
  auto c = calls.find(call);
  if (c == calls.end()) return;
  Thread *t = c->second.thread;
  calls.erase(c);
  t->waiting--;
  t->todo.push_back(std::move(w));
  t->wake.notify_one();
}

void lost(u32 process) {  // with the lock
  for (auto c = calls.begin(); c != calls.end();) {
    auto next = std::next(c);
    if (c->second.process == process) finish(c->first, word(BR_DEAD_REPLY));
    c = next;
  }
  for (Handle &h : handles) if (h.owner == process) {
    h.given = 0;
    for (u64 cookie : h.deaths) queue(word(BR_DEAD_BINDER, cookie));
    h.deaths.clear();
  }
  std::vector<u64> held;
  for (auto &[object, n] : nodes) if (n.held.count(process)) held.push_back(object);
  for (u64 object : held) unhold(object, process, 1L << 40);
}

// Only the process that was called can answer.
bool expected(const Message &m) {
  auto c = calls.find(m.head.call);
  return c != calls.end() && c->second.process == m.head.from;
}

void arrive(Message &m) {
  Message answer;
  answer.head.kind = LOST;
  answer.head.to = m.head.from;
  answer.head.call = m.head.call;
  bool refused = false;
  {
    Lock g(lock);
    switch (m.head.kind) {
      case CALL: {
        const bool wants = !(m.head.flags & TF_ONE_WAY);
        const bool root = !m.head.object;
        if (root) m.head.object = root_object;
        auto n = nodes.find(m.head.object);
        if (n != nodes.end() && !root && !given(m.head.object, m.head.from)) n = nodes.end();
        if (n != nodes.end()) m.head.cookie = n->second.cookie;
        Work w;
        Buffer b;
        if (n == nodes.end() || !unpack(m, w, b, BR_TRANSACTION)) { refused = wants; break; }
        // Stays alive until the call is over, even if the caller lets go.
        n->second.held[self]++;
        b.nodes.push_back(m.head.object);
        binder_transaction_data t;
        memcpy(&t, w.bytes.data() + 4, sizeof t);
        if (!wants) b.ordered = m.head.object;
        buffers[t.data.ptr.buffer] = std::move(b);
        if (!wants) {
          if (n->second.busy) n->second.later.push_back(std::move(w));
          else { n->second.busy = true; queue(std::move(w)); }
          break;
        }
        w.served = true;
        w.frame.process = m.head.from;
        w.frame.call = m.head.call;
        w.frame.depth = m.head.depth < CHAIN ? m.head.depth : (u32)CHAIN;
        memcpy(w.frame.chain, m.head.chain, sizeof w.frame.chain);
        for (u32 i = 0; i < w.frame.depth; i++) {
          if (w.frame.chain[i].process != self) continue;
          auto c = calls.find(w.frame.chain[i].call);
          if (c == calls.end()) continue;
          c->second.thread->todo.push_back(std::move(w));
          c->second.thread->wake.notify_one();
          return;
        }
        queue(std::move(w));
        break;
      }
      case REPLY: {
        Work w;
        Buffer b;
        if (!expected(m)) break;
        if (!unpack(m, w, b, BR_REPLY)) { finish(m.head.call, word(BR_FAILED_REPLY)); break; }
        binder_transaction_data t;
        memcpy(&t, w.bytes.data() + 4, sizeof t);
        buffers[t.data.ptr.buffer] = std::move(b);
        finish(m.head.call, std::move(w));
        break;
      }
      case LOST: if (expected(m)) finish(m.head.call, word(BR_DEAD_REPLY)); break;
      case KEEP: if (Node *n = given(m.head.object, m.head.from)) n->held[m.head.code]++; break;
      case RELEASE: if (long(m.head.call) > 0) unhold(m.head.object, m.head.from, m.head.call); break;
      case GONE: if (m.head.from == FIRST) lost(m.head.code); break;
    }
  }
  m.close_files();
  if (refused) { std::vector<Message> out; out.push_back(std::move(answer)); send_all(out); }
}

// As in Android: isolated processes have the numbers from 99000.
int isolated_user(u32 process) { return 99000 + process % 1000; }

void serve(u32 process, Link *l) {
  pthread_setname_np(pthread_self(), "axe-binder");
  for (;;) {
    Message m;
    if (!fetch(l->fd, m)) { m.close_files(); break; }
    if (self == FIRST) {
      // Who sent it is not up to the sender.
      m.head.from = process;
      m.head.pid = l->pid;
      if (l->isolated) m.head.uid = isolated_user(process);
      if (m.head.kind == GONE) { m.close_files(); continue; }
    }
    if (m.head.to == self) { arrive(m); continue; }
    Link *next = nullptr;
    if (self == FIRST) { Lock g(lock); next = link_to(m.head.to); }
    if (!post(next, m) && m.head.kind == CALL && !(m.head.flags & TF_ONE_WAY)) {
      Message answer;
      answer.head.kind = LOST;
      answer.head.from = m.head.to;
      answer.head.to = process;
      answer.head.call = m.head.call;
      post(l, answer);
    }
    m.close_files();
  }
  if (self != FIRST) _exit(0);  // The app has ended.
  std::vector<Message> out;
  {
    Lock g(lock);
    l->dead = true;
    lost(process);
    for (auto &[other, o] : links) if (!o->dead) {
      Message m;
      m.head.kind = GONE;
      m.head.to = other;
      m.head.code = process;
      out.push_back(std::move(m));
    }
  }
  shutdown(l->fd, SHUT_RDWR);
  int status = 0;
  while (waitpid(l->pid, &status, 0) < 0 && errno == EINTR) {}
  __android_log_print(ANDROID_LOG_INFO, "AXE", "AXE_PROCESS_ENDED %d status %x", l->pid, status);
  send_all(out);
}

// Send a parcel of this process: name its objects for others.
bool pack(const binder_transaction_data &t, u32 to, Message &m, std::vector<Message> &before, std::string &refs) {
  if (t.data_size > LIMIT / 2 || t.offsets_size > LIMIT / 4) return false;
  const u32 objects = t.offsets_size / 8;
  m.head.size = t.data_size;
  m.head.objects = objects;
  m.payload.assign((const char *)t.data.ptr.buffer, t.data_size);
  m.payload.append((const char *)t.data.ptr.offsets, objects * 8);
  std::vector<u32> owners(objects);
  auto *offsets = (const u64 *)t.data.ptr.offsets;
  for (u32 i = 0; i < objects; i++) {
    if (offsets[i] > t.data_size || t.data_size - offsets[i] < sizeof(flat_binder_object)) return false;
    flat_binder_object o;
    memcpy(&o, m.payload.data() + offsets[i], sizeof o);
    switch (o.hdr.type) {
      case BINDER_TYPE_FD:
        if (m.files.size() >= DESCRIPTORS) return false;
        m.files.push_back(o.handle);
        break;
      case BINDER_TYPE_BINDER: {
        if (!o.binder) break;
        owners[i] = self;
        Node &n = nodes[o.binder];
        if (n.held.empty()) {
          n.cookie = o.cookie;
          refs += about(BR_INCREFS, o.binder, o.cookie).bytes;
          refs += about(BR_ACQUIRE, o.binder, o.cookie).bytes;
        }
        n.held[to]++;
        break;
      }
      case BINDER_TYPE_HANDLE: {
        if (o.handle == 0 || o.handle >= handles.size()) return false;
        const Handle &h = handles[o.handle];
        o.hdr.type = BINDER_TYPE_BINDER;
        o.binder = h.object;
        o.cookie = h.cookie;
        owners[i] = h.owner;
        if (h.owner != to && h.object) {
          Message k;
          k.head.kind = KEEP;
          k.head.to = h.owner;
          k.head.object = h.object;
          k.head.code = to;
          before.push_back(std::move(k));
        }
        break;
      }
      case BINDER_TYPE_WEAK_BINDER: case BINDER_TYPE_WEAK_HANDLE: break;
      default: return false;
    }
    memcpy(m.payload.data() + offsets[i], &o, sizeof o);
  }
  m.payload.append((const char *)owners.data(), objects * 4);
  return true;
}

void transaction(Thread &me, const binder_transaction_data &t, bool reply) {
  Message m;
  std::vector<Message> before;
  m.head.kind = reply ? REPLY : CALL;
  m.head.flags = t.flags;
  m.head.code = t.code;
  m.head.pid = getpid();
  m.head.uid = getuid();
  const bool wants = !reply && !(t.flags & TF_ONE_WAY);
  Link *l;
  bool sent = false;
  {
    Lock g(lock);
    if (reply) {
      if (me.frames.empty()) { me.todo.push_back(word(BR_FAILED_REPLY)); return; }
      m.head.to = me.frames.back().process;
      m.head.call = me.frames.back().call;
      me.frames.pop_back();
    } else {
      if (t.target.handle >= handles.size()) { me.todo.push_back(word(BR_FAILED_REPLY)); return; }
      const Handle &h = handles[t.target.handle];
      m.head.to = h.owner;
      m.head.object = h.object;
      m.head.cookie = h.cookie;
      if (!me.frames.empty()) {
        const Frame &f = me.frames.back();
        m.head.chain[0] = {f.process, 0, f.call};
        m.head.depth = f.depth + 1 < CHAIN ? f.depth + 1 : (u32)CHAIN;
        memcpy(m.head.chain + 1, f.chain, sizeof(Step) * (m.head.depth - 1));
      }
      // The caller may be in a call of its own process, too.
      if (wants) m.head.call = u64(self) << 48 | next_call++;
    }
    l = link_to(m.head.to);
    Work refs;
    if (l && pack(t, m.head.to, m, before, refs.bytes)) {
      sent = true;
      if (!refs.bytes.empty()) me.todo.push_back(std::move(refs));
      me.todo.push_back(word(BR_TRANSACTION_COMPLETE));
      if (wants) { calls[m.head.call] = {&me, m.head.to}; me.waiting++; }
    } else if (reply) {
      me.todo.push_back(word(BR_TRANSACTION_COMPLETE));
    } else {
      me.todo.push_back(word(l ? BR_FAILED_REPLY : BR_DEAD_REPLY));
    }
  }
  if (!sent) {
    if (!reply || !l) return;
    m = Message{{.kind = LOST, .to = m.head.to, .call = m.head.call}};
  }
  send_all(before);
  m.head.from = self;
  if (!post(l, m) && wants) {
    Lock g(lock);
    finish(m.head.call, word(BR_DEAD_REPLY));
  }
}

// The service manager answers pings and reports every service as absent.
void manager(Thread &me, const binder_transaction_data &t) {
  static const struct __attribute__((packed)) { int32_t status; flat_binder_object object; int32_t stability; } none = {
      0, {{BINDER_TYPE_BINDER}, 0, {0}, 0}, 0};
  me.todo.push_back(word(BR_TRANSACTION_COMPLETE));
  if (t.flags & TF_ONE_WAY) return;
  binder_transaction_data r{};
  if (t.code != 0x5f504e47) {  // PING
    r.data_size = sizeof none;
    r.data.ptr.buffer = (binder_uintptr_t)&none;
  }
  me.todo.push_back(word(BR_REPLY, r));
}

void execute(Thread &me, u32 cmd, const uint8_t *in, bool alone) {
  std::vector<Message> out;
  auto number = [&] { u32 v; memcpy(&v, in, 4); return v; };
  switch (cmd) {
    case BC_TRANSACTION: case BC_TRANSACTION_SG: case BC_REPLY: case BC_REPLY_SG: {
      binder_transaction_data t;
      memcpy(&t, in, sizeof t);
      const bool reply = cmd == BC_REPLY || cmd == BC_REPLY_SG;
      if (!reply && t.target.handle == 0) manager(me, t);
      else if (alone) me.todo.push_back(word(BR_DEAD_REPLY));
      else transaction(me, t, reply);
      return;
    }
    case BC_FREE_BUFFER: {
      u64 at;
      memcpy(&at, in, 8);
      Lock g(lock);
      auto b = buffers.find(at);
      if (b == buffers.end()) return;
      Buffer had = std::move(b->second);
      buffers.erase(b);
      free((void *)at);
      if (had.ordered) if (auto n = nodes.find(had.ordered); n != nodes.end()) {
        if (n->second.later.empty()) n->second.busy = false;
        else {
          queue(std::move(n->second.later.front()));
          n->second.later.pop_front();
        }
      }
      for (u64 object : had.nodes) unhold(object, self, 1);
      for (u32 h : had.handles) { handles[h].buffers--; let_go(h, out); }
      break;
    }
    case BC_ACQUIRE: case BC_RELEASE: {
      Lock g(lock);
      const u32 h = number();
      if (alone || h == 0 || h >= handles.size()) return;
      handles[h].strong += cmd == BC_ACQUIRE ? 1 : -1;
      if (cmd == BC_RELEASE) let_go(h, out);
      break;
    }
    case BC_REQUEST_DEATH_NOTIFICATION: case BC_CLEAR_DEATH_NOTIFICATION: {
      u64 cookie;
      memcpy(&cookie, in + 4, 8);
      Lock g(lock);
      const u32 h = number();
      const bool valid = !alone && h && h < handles.size();
      if (cmd == BC_CLEAR_DEATH_NOTIFICATION) {
        if (valid) std::erase(handles[h].deaths, cookie);
        me.todo.push_back(word(BR_CLEAR_DEATH_NOTIFICATION_DONE, cookie));
      } else if (valid) {
        const u32 owner = handles[h].owner;
        if (link_to(owner)) handles[h].deaths.push_back(cookie);
        else queue(word(BR_DEAD_BINDER, cookie));
      }
      return;
    }
    case BC_REGISTER_LOOPER: { Lock g(lock); requested--; started++; me.pool = true; return; }
    case BC_ENTER_LOOPER: me.pool = true; return;
    default: return;
  }
  send_all(out);
}

int exchange(binder_write_read *b, bool alone) {
  Thread &me = thread();
  auto *in = (const uint8_t *)b->write_buffer + b->write_consumed;
  auto *end = (const uint8_t *)b->write_buffer + b->write_size;
  while (in + 4 <= end) {
    u32 cmd;
    memcpy(&cmd, in, 4);
    in += 4;
    execute(me, cmd, in, alone);
    in += _IOC_SIZE(cmd);
  }
  b->write_consumed = b->write_size;
  if (!b->read_size) return 0;
  Lock g(lock);
  auto *out = (char *)b->read_buffer;
  size_t used = 0;
  if (me.todo.empty()) {
    if (me.waiting) {
      me.wake.wait(g, [&] { return !me.todo.empty(); });
    } else {
      // Pool threads of the other devices wait for work that never comes.
      if (alone) { g.unlock(); for (;;) pause(); }
      ready++;
      idle.wait(g, [&] { return !todo.empty(); });
      ready--;
      me.todo.push_back(std::move(todo.front()));
      todo.pop_front();
      if (me.pool && !ready && !requested && started < most) {
        requested++;
        const u32 more = BR_SPAWN_LOOPER;
        memcpy(out, &more, 4);
        used = 4;
      }
    }
  }
  while (!me.todo.empty()) {
    Work &w = me.todo.front();
    if (used + w.bytes.size() > b->read_size) break;
    memcpy(out + used, w.bytes.data(), w.bytes.size());
    used += w.bytes.size();
    u32 first;
    memcpy(&first, w.bytes.data(), 4);
    if (w.served) me.frames.push_back(w.frame);
    me.todo.pop_front();
    if (first == BR_TRANSACTION || first == BR_REPLY) break;
  }
  b->read_consumed = used;
  return 0;
}

int devices[8];  // descriptor + 1
int main_device = -1;
bool is_binder(const char *path) {
  return path && (!strcmp(path, "/dev/binder") || !strcmp(path, "/dev/hwbinder") || !strcmp(path, "/dev/vndbinder"));
}
int open_binder(const char *path) {
  int fd = syscall(__NR_memfd_create, "binder", 1);
  if (fd < 0) return fd;
  ftruncate(fd, 2 << 20);
  if (!strcmp(path, "/dev/binder")) main_device = fd;
  for (int &d : devices) if (!d) { d = fd + 1; break; }
  return fd;
}

void attach(u32 process, int fd, pid_t pid, bool isolated = false) {
  auto *l = new Link;
  l->isolated = isolated;
  l->fd = fd;
  l->pid = pid;
  { Lock g(lock); links[process] = l; }
  std::thread(serve, process, l).detach();
}

// The command line as it was, before the app gives itself a name.
__attribute__((constructor)) void remember() {
  main_process = getpid();
  for (int f : {1, 2}) output[f] = fcntl(f, F_DUPFD_CLOEXEC, 210);
  setenv("ANDROID_DNS_MODE", "local", 1);
  FILE *f = fopen("/proc/self/cmdline", "re");
  if (!f) return;
  std::string all;
  char part[4096];
  for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0;) all.append(part, n);
  fclose(f);
  for (size_t at = 0; at < all.size();) {
    command.emplace_back(all.c_str() + at);
    at += command.back().size() + 1;
  }
}
}  // namespace

#define __openat(d, p, f, m) syscall(__NR_openat, d, p, f, m)
EXPORT int open(const char *path, int flags, ...) {
  mode_t mode = 0;
  if (flags & (O_CREAT | O_TMPFILE)) { va_list a; va_start(a, flags); mode = va_arg(a, int); va_end(a); }
  if (is_binder(path)) return open_binder(path);
  if (axe_of_user(path)) if (int fd = axe_open_of_user(path, flags); fd != -2) return fd;
  return __openat(AT_FDCWD, path, flags, mode);
}
EXPORT int __open_2(const char *path, int flags) {
  if (is_binder(path)) return open_binder(path);
  if (axe_of_user(path)) if (int fd = axe_open_of_user(path, flags); fd != -2) return fd;
  return __openat(AT_FDCWD, path, flags, 0);
}
EXPORT int ioctl(int fd, int op, ...) {
  va_list a;
  va_start(a, op);
  void *arg = va_arg(a, void *);
  va_end(a);
  if (((op >> 8) & 255) == 'b' && fd >= 0)
    for (int d : devices) if (d == fd + 1) {
      if ((unsigned)op == BINDER_VERSION) { ((binder_version *)arg)->protocol_version = 8; return 0; }
      if ((unsigned)op == BINDER_WRITE_READ) return exchange((binder_write_read *)arg, fd != main_device);
      if ((unsigned)op == BINDER_SET_MAX_THREADS && fd == main_device) { Lock g(lock); most = *(u32 *)arg; }
      return 0;
    }
  return syscall(__NR_ioctl, fd, op, arg);
}

// The object that other processes reach first.
void axe_binder_root(u64 object, u64 cookie) {
  Lock g(lock);
  root_object = object;
  root_cookie = cookie;
  nodes[object].cookie = cookie;
  nodes[object].held[self]++;
}
// In a further process: the handle of the root of the first. -1 in the first.
int axe_binder_parent() {
  const char *fd = getenv("AXE_BINDER_FD"), *number = getenv("AXE_BINDER_SELF");
  if (!fd || !number) return -1;
  {
    Lock g(lock);
    if (self != FIRST) return handle_for(FIRST, 0, 0);
    self = atoi(number);
    if (handle_for(FIRST, 0, 0) != 1) WARN("unexpected handle");
  }
  const int f = atoi(fd);
  fcntl(f, F_SETFD, FD_CLOEXEC);
  attach(FIRST, f, 0);
  return 1;
}
namespace {
// The command line for a window of this size.
std::vector<std::string> sized(int width, int height) {
  const std::string size[] = {"width=" + std::to_string(width), "height=" + std::to_string(height)};
  std::vector<std::string> out = command;
  for (auto &a : out) for (auto &s : size) if (!a.compare(0, s.find('=') + 1, s, 0, s.find('=') + 1)) a = s;
  return out;
}
}  // namespace
// Start this program again as another process of the app. Returns its number.
const char *axe_isolate(int keep);
// It reaches the desktop over the stream `screen`, or not at all with -1.
int axe_binder_spawn(const char *name, bool isolated, int screen, int width, int height) {
  enum { THERE = 200, SCREEN = 201 };
  int pair[2];
  if (self != FIRST || command.empty() || socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) return -1;
  int size = 1 << 20;
  for (int f : pair) setsockopt(f, SOL_SOCKET, SO_SNDBUF, &size, sizeof size);
  u32 number;
  { Lock g(lock); number = next_process++; }
  std::vector<std::string> values = {std::string("AXE_PROCESS=") + name, "AXE_BINDER_FD=" + std::to_string(THERE),
                                     "AXE_BINDER_SELF=" + std::to_string(number)};
  std::vector<char *> env, args;
  std::vector<std::string> wired;
  for (char **e = environ; *e; e++)
    if (strncmp(*e, "AXE_IN_FD=", 10) && strncmp(*e, "AXE_OUT_FD=", 11)) env.push_back(*e);
  for (auto &v : values) env.push_back(v.data());
  if (screen >= 0) for (const char *n : {"AXE_IN_FD=", "AXE_OUT_FD="}) wired.push_back(n + std::to_string(SCREEN));
  for (auto &v : wired) env.push_back(v.data());
  std::vector<std::string> now = sized(width, height);
  for (auto &a : now) args.push_back(a.data());
  env.push_back(nullptr);
  args.push_back(nullptr);
  // Not posix_spawn: it asks for the action of SIGKILL, which LXE refuses.
  const pid_t pid = fork();
  if (!pid) {
    sigset_t none;
    sigemptyset(&none);
    sigprocmask(SIG_SETMASK, &none, nullptr);
    for (int f : {1, 2}) if (output[f] >= 0) dup2(output[f], f);
    if (dup2(pair[1], THERE) != THERE || (screen >= 0 && dup2(screen, SCREEN) != SCREEN)) syscall(__NR_exit_group, 127);
    if (const char *problem = isolated ? axe_isolate(THERE) : nullptr) {
      // Rather no process than one with the rights of the app.
      dprintf(2, "AXE_ISOLATION_FAILED %s: %s\n", problem, strerror(errno));
      if (!getenv("AXE_WEAK_ISOLATION")) syscall(__NR_exit_group, 126);
    }
    execve(args[0], args.data(), env.data());
    syscall(__NR_exit_group, 127);
  }
  const int e = pid < 0 ? errno : 0;
  close(pair[1]);
  if (e) { WARN("%s does not start: %s", name, strerror(e)); close(pair[0]); return -1; }
  attach(number, pair[0], pid, isolated);
  return number;
}

// An app restarts itself by asking for its first activity and ending. It
// becomes a new program then and keeps its window.
bool axe_hold_output();
bool axe_ask_restart();
namespace {
std::atomic<bool> again;
std::atomic<int> again_width, again_height;
char **successor;

void restart() {
  if (self != FIRST || !again.exchange(false) || command.empty() || !axe_hold_output()) return;
  __android_log_print(ANDROID_LOG_INFO, "AXE", "AXE_RESTART");
  const char *in = getenv("AXE_IN_FD"), *out = getenv("AXE_OUT_FD");
  const int keep[] = {in ? atoi(in) : -1, out ? atoi(out) : -1};
  for (int f = 3, n = sysconf(_SC_OPEN_MAX); f < n; f++) if (f != keep[0] && f != keep[1]) fcntl(f, F_SETFD, FD_CLOEXEC);
  std::vector<std::string> now = sized(again_width, again_height);
  std::vector<char *> args;
  for (auto &a : now) args.push_back(a.data());
  args.push_back(nullptr);
  sigset_t none;
  sigemptyset(&none);
  sigprocmask(SIG_SETMASK, &none, nullptr);
  unsetenv("AXE_OPEN");  // the document was for the first start
  for (int f : {1, 2}) if (output[f] >= 0) dup2(output[f], f);
  if (gettid() != getpid()) {
    // The new program must be the process that the launcher waits for. In LXE
    // it is that only if the first thread starts it.
    successor = args.data();
    struct sigaction run = {};
    run.sa_flags = SA_NODEFER;  // The new program starts with the mask of this thread.
    run.sa_handler = [](int) { execve(successor[0], successor, environ); };
    sigaction(SIGURG, &run, nullptr);
    syscall(__NR_tgkill, getpid(), getpid(), SIGURG);
    sleep(3);
  }
  execve(args[0], args.data(), environ);
  WARN("no restart: %s", strerror(errno));
}
template <class F> F next(const char *name) { return (F)dlsym(RTLD_NEXT, name); }
}  // namespace
void axe_restart(bool wanted, int width, int height) {
  again_width = width;
  again_height = height;
  again = wanted;
}
EXPORT void exit(int status) {
  if (getpid() == main_process) restart();
  next<void (*)(int)>("exit")(status);
  __builtin_unreachable();
}
EXPORT void _exit(int status) {
  // After fork this is another program in the making.
  if (getpid() == main_process) restart();
  syscall(__NR_exit_group, status);
  __builtin_unreachable();
}
EXPORT int kill(pid_t pid, int signal) {
  if (pid == getpid() && pid == main_process && (signal == SIGKILL || signal == SIGTERM || signal == SIGQUIT)) restart();
  // An activity of another process ends the app to start it again.
  if (self != FIRST && pid == getppid() && signal == SIGKILL && axe_ask_restart()) return 0;
  return syscall(__NR_kill, pid, signal);
}
