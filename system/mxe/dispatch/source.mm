// Timers, event sources, data and input/output of libdispatch.
#include "queue.h"
#include <cerrno>
#include <csignal>
#include <cstring>
#include <fcntl.h>
#include <objc/NSObject.h>
#include <poll.h>
#include <set>
#include <sys/event.h>
#include <sys/mman.h>
#include <unistd.h>
using namespace dispatch;

struct dispatch_source_type_s { enum What { ADD, OR, REPLACE, READ, WRITE, PROC, SIGNAL, TIMER, PORT, NEVER } what; };
extern "C" {
#define TYPE(name, what) extern const dispatch_source_type_s _dispatch_source_type_##name = {dispatch_source_type_s::what};
TYPE(data_add, ADD) TYPE(data_or, OR) TYPE(data_replace, REPLACE) TYPE(read, READ) TYPE(write, WRITE) TYPE(proc, PROC) TYPE(signal, SIGNAL) TYPE(timer, TIMER) TYPE(mach_recv, PORT)
// These exist, but nothing on anyOS triggers them.
TYPE(vnode, NEVER) TYPE(memorypressure, NEVER) TYPE(mach_send, NEVER)
}
using What = dispatch_source_type_s::What;

namespace { struct Handler { dispatch_function_t function = nullptr; void *block = nullptr; }; }
struct dispatch_source_s : Base {
  Lock lock; What what; uintptr_t handle; unsigned long mask, pending = 0, current = 0;
  bool fired = false, busy = false, cancelled = false, cancel_done = false, registered = false, announced = false, inactive = true; int suspended = 1;
  Handler event, cancel, registration; dispatch_time_t start = DISPATCH_TIME_FOREVER; uint64_t interval = 0; TimerKey timer{};
  ~dispatch_source_s();
};

// ---- the thread that waits

namespace {
struct Manager {
  Lock lock; int queue; std::map<TimerKey, std::function<void()>> timers; uint64_t number = 0;
  std::set<dispatch_source_s *> sources;  // that wait for an event
  Manager() {
    queue = kqueue(); struct kevent e; EV_SET(&e, 1, EVFILT_USER, EV_ADD | EV_CLEAR, 0, 0, nullptr); kevent(queue, &e, 1, nullptr, 0, nullptr);
    pthread_t t; if (pthread_create(&t, nullptr, [](void *m) -> void * { ((Manager *)m)->run(); }, this)) misuse("cannot create a thread");
    pthread_detach(t);
  }
  void wake() { struct kevent e; EV_SET(&e, 1, EVFILT_USER, 0, NOTE_TRIGGER, 0, nullptr); kevent(queue, &e, 1, nullptr, 0, nullptr); }
  [[noreturn]] void run();
};
}
static Manager &manager() { static Manager *m = new Manager; return *m; }
static void fire(dispatch_source_s *, unsigned long);
void Manager::run() {
  for (;;) {
    std::vector<std::function<void()>> due; timespec left{}, *limit = nullptr;
    {
      Guard g(lock); uint64_t now = mach_absolute_time();
      while (!timers.empty() && timers.begin()->first.time <= now) { due.push_back(std::move(timers.begin()->second)); timers.erase(timers.begin()); }
      if (!timers.empty()) { uint64_t n = timers.begin()->first.time - now; left = {(long)(n / 1000000000), (long)(n % 1000000000)}; limit = &left; }
    }
    for (auto &f : due) f();
    if (!due.empty()) continue;
    struct kevent events[16]; int n = kevent(queue, nullptr, 0, events, 16, limit);
    for (int i = 0; i < n; i++) {
      auto s = (dispatch_source_s *)events[i].udata;
      if (!s) continue;
      {
        Guard g(lock);
        // It may be on its way out.
        if (!sources.count(s) || ![(id)s retainWeakReference]) continue;
      }
      fire(s, s->what == What::PROC ? DISPATCH_PROC_EXIT : (unsigned long)events[i].data);
      release(s);
    }
  }
}
TimerKey dispatch::add_timer(uint64_t time, std::function<void()> f) {
  auto &m = manager(); TimerKey key; bool first;
  { Guard g(m.lock); key = {time, ++m.number}; m.timers[key] = std::move(f); first = m.timers.begin()->first == key; }
  if (first) m.wake();
  return key;
}
void dispatch::remove_timer(TimerKey k) { std::function<void()> old; auto &m = manager(); Guard g(m.lock); auto f = m.timers.find(k); if (f != m.timers.end()) { old = std::move(f->second); m.timers.erase(f); } g.unlock(); }
void dispatch::check_pool_later() { add_timer(mach_absolute_time() + 10000000, [] { if (help_pool()) check_pool_later(); }); }

// ---- signals: the handler only writes the number into a pipe

static int signal_pipe[2]; static std::atomic<bool> signal_ready;
static std::map<int, std::vector<dispatch_source_s *>> &signal_sources() { static auto *m = new std::map<int, std::vector<dispatch_source_s *>>; return *m; }
static void on_signal(int n) { int e = errno; unsigned char c = (unsigned char)n; (void)write(signal_pipe[1], &c, 1); errno = e; }
static void watch_signal(dispatch_source_s *s) {
  auto &m = manager(); Guard g(m.lock);
  signal_sources()[(int)s->handle].push_back(s);
  if (!signal_ready.exchange(true)) {
    pipe(signal_pipe); for (int f : signal_pipe) { fcntl(f, F_SETFD, FD_CLOEXEC); } fcntl(signal_pipe[1], F_SETFL, O_NONBLOCK);
    pthread_t t;
    pthread_create(&t, nullptr, [](void *) -> void * {
      sigset_t all; sigfillset(&all); pthread_sigmask(SIG_BLOCK, &all, nullptr);
      for (unsigned char c;;) {
        ssize_t n = read(signal_pipe[0], &c, 1);
        if (n < 0 && errno != EINTR) return nullptr;
        if (n != 1) continue;
        std::vector<Kept<dispatch_source_s>> now;
        { Guard g(manager().lock); for (auto s : signal_sources()[c]) if ([(id)s retainWeakReference]) now.emplace_back(s); }
        for (auto &s : now) fire(s.get(), 1);
      }
    }, nullptr);
    pthread_detach(t);
  }
  struct sigaction a{}; a.sa_handler = on_signal; a.sa_flags = SA_RESTART; sigaction((int)s->handle, &a, nullptr);
}

// ---- sources

static void run_handler(const Handler &h, void *context) { if (h.block) call_block(h.block); else if (h.function) h.function(context); }
static void invoke(void *);
// Sends the source to its queue if there is something to do. The lock is held.
static void deliver(dispatch_source_s *s) {
  if (s->busy || s->suspended || !(s->cancelled ? !s->cancel_done : (s->fired || !s->announced))) return;
  s->busy = true; retain(s);
  dispatch_async_f(s->target, s, invoke);
}
static bool is_watched(What w) { return w == What::READ || w == What::WRITE || w == What::PORT; }
static short filter(What w) { return w == What::READ ? EVFILT_READ : w == What::WRITE ? EVFILT_WRITE : w == What::PORT ? EVFILT_MACHPORT : EVFILT_PROC; }
static void arm(dispatch_source_s *s) {  // for descriptors, after each event
  struct kevent e; EV_SET(&e, s->handle, filter(s->what), EV_ADD | EV_ENABLE | EV_DISPATCH, 0, 0, s);
  kevent(manager().queue, &e, 1, nullptr, 0, nullptr);
}
static void invoke(void *p) {
  auto s = (dispatch_source_s *)p; Handler h; bool cancelled, fired, announce = false;
  {
    Guard g(s->lock); cancelled = s->cancelled; fired = s->fired && !cancelled;
    if (!cancelled && !s->announced) { s->announced = announce = true; }
    h = cancelled ? s->cancel : s->event;
    if (h.block) h.block = _Block_copy(h.block);
    if (fired) { s->current = s->pending; s->pending = 0; s->fired = false; }
    if (cancelled) s->cancel_done = true;
  }
  if (announce) run_handler(s->registration, s->context);
  if (fired || cancelled) run_handler(h, s->context);
  if (h.block) _Block_release(h.block);
  Guard g(s->lock); s->busy = false;
  if (cancelled) {
    // Handlers often own the source, so they go now.
    for (auto x : {&s->event, &s->cancel, &s->registration}) { if (x->block) { void *b = x->block; x->block = nullptr; g.unlock(); _Block_release(b); g.lock(); } x->function = nullptr; }
  } else if (fired && s->registered && (is_watched(s->what))) arm(s);
  deliver(s); g.unlock();
  release(s);
}
static void fire(dispatch_source_s *s, unsigned long value) {
  Guard g(s->lock);
  if (s->cancelled) return;
  switch (s->what) {
    case What::ADD: case What::TIMER: case What::SIGNAL: s->pending += value; break;
    case What::OR: case What::PROC: s->pending |= value; break;
    default: s->pending = value;
  }
  s->fired = true; deliver(s);
}
static void next_tick(dispatch_source_s *, uint64_t);
static void set_tick(dispatch_source_s *s, uint64_t time) {
  s->timer = add_timer(time, [s, time] {
    { Guard g(manager().lock); if (!manager().sources.count(s) || ![(id)s retainWeakReference]) return; }
    next_tick(s, time); release(s);
  });
}
static void next_tick(dispatch_source_s *s, uint64_t time) {
  unsigned long count = 1;
  {
    Guard g(s->lock);
    if (s->cancelled || !s->registered || s->timer.time != time) return;
    s->timer = {};
    if (s->interval && s->interval != DISPATCH_TIME_FOREVER) {
      // Ticks that were missed count for one event.
      count += (mach_absolute_time() - time) / s->interval; set_tick(s, time + count * s->interval);
    }
  }
  fire(s, count);
}
static void start_timer(dispatch_source_s *s) {
  if (s->timer.number) { remove_timer(s->timer); s->timer = {}; }
  if (s->start == DISPATCH_TIME_FOREVER || !s->registered) return;
  set_tick(s, mach_absolute_time() + std::max<int64_t>(left_until(s->start), 0));
}
static void begin_source(dispatch_source_s *s) {
  if (s->registered || s->cancelled) return;
  s->registered = true;
  auto &m = manager(); { Guard g(m.lock); m.sources.insert(s); }
  if (is_watched(s->what)) arm(s);
  else if (s->what == What::TIMER) start_timer(s);
  else if (s->what == What::SIGNAL) watch_signal(s);
  else if (s->what == What::PROC) { struct kevent e; EV_SET(&e, s->handle, EVFILT_PROC, EV_ADD | EV_ONESHOT, NOTE_EXIT, 0, s); if (kevent(m.queue, &e, 1, nullptr, 0, nullptr)) { s->pending = DISPATCH_PROC_EXIT; s->fired = true; } }
}
static void end_source(dispatch_source_s *s) {
  if (!s->registered) return;
  s->registered = false;
  auto &m = manager();
  { Guard g(m.lock); m.sources.erase(s); if (s->what == What::SIGNAL) std::erase(signal_sources()[(int)s->handle], s); }
  if (is_watched(s->what) || s->what == What::PROC) {
    struct kevent e; EV_SET(&e, s->handle, filter(s->what), EV_DELETE, 0, 0, nullptr);
    kevent(m.queue, &e, 1, nullptr, 0, nullptr);
  } else if (s->timer.number) { remove_timer(s->timer); s->timer = {}; }
}
dispatch_source_s::~dispatch_source_s() { end_source(this); for (auto h : {&event, &cancel, &registration}) if (h->block) _Block_release(h->block); }
void change_source(dispatch_object_t o, int by, bool activate) {
  auto s = (dispatch_source_t)o; Guard g(s->lock);
  if (activate) { if (!s->inactive) return; by = -1; }
  if ((s->suspended += by) < 0) misuse("dispatch_resume without dispatch_suspend");
  if (by < 0) s->inactive = false;
  if (!s->suspended) { begin_source(s); deliver(s); }
}
static void set_handler(dispatch_source_s *s, Handler dispatch_source_s::*which, Handler h) {
  void *old; { Guard g(s->lock); old = std::exchange(s->*which, h).block; } if (old) _Block_release(old);
}
extern "C" {
dispatch_source_t dispatch_source_create(dispatch_source_type_t t, uintptr_t handle, unsigned long mask, dispatch_queue_t q) {
  auto s = make<dispatch_source_s>("OS_dispatch_source", SOURCE);
  s->what = t->what; s->handle = handle; s->mask = mask; s->target = retain(q ? q : dispatch_get_global_queue(0, 0));
  return s;
}
void dispatch_source_set_event_handler(dispatch_source_t s, dispatch_block_t b) { set_handler(s, &dispatch_source_s::event, {nullptr, _Block_copy(b)}); }
void dispatch_source_set_event_handler_f(dispatch_source_t s, dispatch_function_t f) { set_handler(s, &dispatch_source_s::event, {f}); }
void dispatch_source_set_cancel_handler(dispatch_source_t s, dispatch_block_t b) { set_handler(s, &dispatch_source_s::cancel, {nullptr, _Block_copy(b)}); }
void dispatch_source_set_cancel_handler_f(dispatch_source_t s, dispatch_function_t f) { set_handler(s, &dispatch_source_s::cancel, {f}); }
void dispatch_source_set_registration_handler(dispatch_source_t s, dispatch_block_t b) { set_handler(s, &dispatch_source_s::registration, {nullptr, _Block_copy(b)}); }
void dispatch_source_set_registration_handler_f(dispatch_source_t s, dispatch_function_t f) { set_handler(s, &dispatch_source_s::registration, {f}); }
void dispatch_source_cancel(dispatch_source_t s) { Guard g(s->lock); if (s->cancelled) return; s->cancelled = true; end_source(s); deliver(s); }
long dispatch_source_testcancel(dispatch_source_t s) { Guard g(s->lock); return s->cancelled; }
uintptr_t dispatch_source_get_handle(dispatch_source_t s) { return s->handle; }
unsigned long dispatch_source_get_mask(dispatch_source_t s) { return s->mask; }
unsigned long dispatch_source_get_data(dispatch_source_t s) { return s->current; }
void dispatch_source_merge_data(dispatch_source_t s, unsigned long v) { if (v) fire(s, v); }
void dispatch_source_set_timer(dispatch_source_t s, dispatch_time_t start, uint64_t interval, uint64_t) {
  // A time of "now" must not move while the source is still suspended.
  Guard g(s->lock); s->start = start == DISPATCH_TIME_NOW ? dispatch_time(DISPATCH_TIME_NOW, 0) : start; s->interval = interval; s->pending = 0; s->fired = false; start_timer(s);
}
}

// ---- data: pieces of shared buffers

namespace {
struct Buffer { const void *data; dispatch_queue_t queue = nullptr; dispatch_block_t destructor = nullptr;
  ~Buffer() { if (destructor) { if (queue) { dispatch_async(queue, destructor); release(queue); } else destructor(); _Block_release(destructor); } } };
struct Piece { std::shared_ptr<Buffer> buffer; size_t from, size; const char *bytes() const { return (const char *)buffer->data + from; } };
}
struct dispatch_data_s : Base { size_t size = 0; std::vector<Piece> pieces; };
@interface OS_dispatch_data_static : NSObject
@end
@implementation OS_dispatch_data_static
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
@end
extern "C" {
PERMANENT dispatch_data_s _dispatch_data_empty;
extern const dispatch_block_t _dispatch_data_destructor_free = ^{ misuse("a marker was called"); };
extern const dispatch_block_t _dispatch_data_destructor_munmap = ^{ misuse("a marker was called"); };
}
__attribute__((constructor(102))) static void start() { _dispatch_data_empty.isa = (uintptr_t)objc_getClass("OS_dispatch_data_static"); _dispatch_data_empty.kind = DATA; }
static dispatch_data_t make_data(std::vector<Piece> pieces) {
  size_t size = 0; for (auto &p : pieces) size += p.size;
  if (!size) return &_dispatch_data_empty;
  auto d = make<dispatch_data_s>("OS_dispatch_data", DATA); d->pieces = std::move(pieces); d->size = size; return d;
}
static dispatch_data_t own_data(void *memory, size_t size) {
  auto b = std::make_shared<Buffer>(); b->data = memory; b->destructor = (dispatch_block_t)_Block_copy(^{ std::free(memory); });
  return make_data({{b, 0, size}});
}
static dispatch_data_t copy_data(const void *p, size_t size) { void *m = std::malloc(size ? size : 1); std::memcpy(m, p, size); return own_data(m, size); }
extern "C" {
dispatch_data_t dispatch_data_create(const void *p, size_t size, dispatch_queue_t q, dispatch_block_t d) {
  if (!d) return size ? copy_data(p, size) : &_dispatch_data_empty;
  if (d == _dispatch_data_destructor_free) return own_data((void *)p, size);
  auto b = std::make_shared<Buffer>(); b->data = p;
  if (d == _dispatch_data_destructor_munmap) b->destructor = (dispatch_block_t)_Block_copy(^{ munmap((void *)p, size); });
  else { b->queue = retain(q ? q : dispatch_get_global_queue(0, 0)); b->destructor = (dispatch_block_t)_Block_copy(d); }
  return make_data({{b, 0, size}});
}
size_t dispatch_data_get_size(dispatch_data_t d) { return d->size; }
dispatch_data_t dispatch_data_create_concat(dispatch_data_t a, dispatch_data_t b) { auto p = a->pieces; p.insert(p.end(), b->pieces.begin(), b->pieces.end()); return make_data(std::move(p)); }
dispatch_data_t dispatch_data_create_subrange(dispatch_data_t d, size_t from, size_t size) {
  std::vector<Piece> out; size_t at = 0;
  size = from > d->size ? 0 : std::min(size, d->size - from);
  for (auto &p : d->pieces) { size_t a = std::max(from, at), b = std::min(from + size, at + p.size); if (a < b) out.push_back({p.buffer, p.from + a - at, b - a}); at += p.size; }
  return make_data(std::move(out));
}
dispatch_data_t dispatch_data_create_map(dispatch_data_t d, const void **data, size_t *size) {
  dispatch_data_t out;
  if (d->pieces.size() < 2) out = retain(d);
  else { char *m = (char *)std::malloc(d->size), *at = m; for (auto &p : d->pieces) { std::memcpy(at, p.bytes(), p.size); at += p.size; } out = own_data(m, d->size); }
  if (data) *data = out->pieces.empty() ? nullptr : out->pieces[0].bytes();
  if (size) *size = out->size;
  return out;
}
bool dispatch_data_apply(dispatch_data_t d, dispatch_data_applier_t f) {
  size_t at = 0;
  for (auto &p : d->pieces) { Kept<dispatch_data_s> part(make_data({p})); if (!f(part.get(), at, p.bytes(), p.size)) return false; at += p.size; }
  return true;
}
dispatch_data_t dispatch_data_copy_region(dispatch_data_t d, size_t where, size_t *offset) {
  size_t at = 0;
  for (auto &p : d->pieces) { if (where < at + p.size) { *offset = at; return make_data({p}); } at += p.size; }
  *offset = d->size; return &_dispatch_data_empty;
}
}

// ---- input and output: one after the other on a queue of the channel

struct dispatch_io_s : Base {
  int fd = -1, error = 0; bool random = false; std::atomic<bool> stopped{false}, closed{false}; size_t high = 1 << 20; dispatch_queue_t work = nullptr;
  dispatch_group_t open = nullptr;  // holds the end back until all work is done
  ~dispatch_io_s() { if (!closed) dispatch_group_leave(open); release(open); release(work); }
};
static dispatch_io_t make_io(dispatch_io_type_t type, int fd, int error, dispatch_queue_t q, void (^cleanup)(int)) {
  auto io = make<dispatch_io_s>("OS_dispatch_io", IO); io->fd = fd; io->error = error; io->random = type == DISPATCH_IO_RANDOM;
  io->work = dispatch_queue_create("dispatch.io", nullptr); io->open = dispatch_group_create(); dispatch_group_enter(io->open);
  if (cleanup) dispatch_group_notify(io->open, q ? q : dispatch_get_global_queue(0, 0), ^{ cleanup(error); });
  return io;
}
static bool wait_for(dispatch_io_s *io, short what) {
  for (pollfd p{io->fd, what, 0};;) { if (io->stopped) return false; if (poll(&p, 1, 50) != 0) return true; }
}
static void answer(dispatch_queue_t q, dispatch_io_handler_t h, bool done, dispatch_data_t d, int error) { dispatch_async(q, ^{ h(done, d, error); if (d) release(d); }); }
static void submit(dispatch_io_t io, dispatch_block_t b) { dispatch_group_async(io->open, io->work, b); }
extern "C" {
dispatch_io_t dispatch_io_create(dispatch_io_type_t t, dispatch_fd_t fd, dispatch_queue_t q, void (^c)(int)) { return make_io(t, fd, fcntl(fd, F_GETFL) < 0 ? errno : 0, q, c); }
dispatch_io_t dispatch_io_create_with_path(dispatch_io_type_t t, const char *path, int flags, mode_t mode, dispatch_queue_t q, void (^c)(int)) {
  int fd = open(path, flags, mode), e = fd < 0 ? errno : 0;
  return make_io(t, fd, e, q, ^(int error) { if (fd >= 0) close(fd); if (c) c(error); });
}
dispatch_io_t dispatch_io_create_with_io(dispatch_io_type_t t, dispatch_io_t other, dispatch_queue_t q, void (^c)(int)) { return make_io(t, other->fd, other->error, q, c); }
void dispatch_io_read(dispatch_io_t io, off_t from, size_t length, dispatch_queue_t q, dispatch_io_handler_t handler) {
  submit(io, ^{
    int error = io->error; size_t left = length; off_t at = from;
    while (left && !error) {
      if (!wait_for(io, POLLIN)) { error = ECANCELED; break; }
      size_t want = std::min({left, io->high, (size_t)1 << 17}); void *m = std::malloc(want);
      ssize_t n = io->random ? pread(io->fd, m, want, at) : read(io->fd, m, want);
      if (n <= 0) { std::free(m); if (n < 0 && (errno == EINTR || errno == EAGAIN)) continue; if (n < 0) error = errno; break; }
      left -= length == SIZE_MAX ? 0 : n; at += n; answer(q, handler, false, own_data(m, n), 0);
    }
    answer(q, handler, true, error ? nullptr : &_dispatch_data_empty, error);
  });
}
void dispatch_io_write(dispatch_io_t io, off_t to, dispatch_data_t data, dispatch_queue_t q, dispatch_io_handler_t handler) {
  retain(data);
  submit(io, ^{
    int error = io->error; size_t done = 0;
    for (auto &p : data->pieces) for (size_t at = 0; at < p.size && !error;) {
      if (!wait_for(io, POLLOUT)) { error = ECANCELED; break; }
      ssize_t n = io->random ? pwrite(io->fd, p.bytes() + at, p.size - at, to + done) : write(io->fd, p.bytes() + at, p.size - at);
      if (n < 0) { if (errno != EINTR && errno != EAGAIN) error = errno; continue; }
      at += n; done += n;
    }
    // What is left comes back with an error.
    answer(q, handler, true, error ? dispatch_data_create_subrange(data, done, SIZE_MAX) : nullptr, error); release(data);
  });
}
void dispatch_io_close(dispatch_io_t io, dispatch_io_close_flags_t f) { if (f & DISPATCH_IO_STOP) io->stopped = true; if (!io->closed.exchange(true)) dispatch_group_leave(io->open); }
void dispatch_io_barrier(dispatch_io_t io, dispatch_block_t b) { submit(io, b); }
dispatch_fd_t dispatch_io_get_descriptor(dispatch_io_t io) { return io->fd; }
void dispatch_io_set_high_water(dispatch_io_t io, size_t n) { io->high = std::max<size_t>(n, 1); }
void dispatch_io_set_low_water(dispatch_io_t, size_t) {}
void dispatch_io_set_interval(dispatch_io_t, uint64_t, unsigned long) {}
void dispatch_read(dispatch_fd_t fd, size_t n, dispatch_queue_t q, void (^h)(dispatch_data_t, int)) {
  dispatch_async(dispatch_get_global_queue(0, 0), ^{
    void *m = std::malloc(std::min<size_t>(n, 1 << 20)); ssize_t r; pollfd p{fd, POLLIN, 0};
    do { poll(&p, 1, -1); r = read(fd, m, std::min<size_t>(n, 1 << 20)); } while (r < 0 && (errno == EINTR || errno == EAGAIN));
    int e = r < 0 ? errno : 0; auto d = own_data(m, std::max<ssize_t>(r, 0)); dispatch_async(q, ^{ h(d, e); release(d); });
  });
}
void dispatch_write(dispatch_fd_t fd, dispatch_data_t d, dispatch_queue_t q, void (^h)(dispatch_data_t, int)) {
  auto io = dispatch_io_create(DISPATCH_IO_STREAM, fd, nullptr, nullptr);
  dispatch_io_write(io, 0, d, q, ^(bool, dispatch_data_t rest, int e) { h(rest, e); }); dispatch_io_close(io, 0); release(io);
}
}
