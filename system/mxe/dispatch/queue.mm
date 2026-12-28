// Queues, groups and semaphores of libdispatch, and the threads that work.
#include <mach/mach.h>
#include "queue.h"
#include <objc/NSObject.h>
#include <unistd.h>
using namespace dispatch;

@interface OS_object : NSObject
@end
@implementation OS_object
- (void)dealloc {
  auto o = (Base *)(void *)self;
  auto target = o->target;
  if (o->finalizer && o->context) dispatch_async_f(target ? target : dispatch_get_global_queue(0, 0), o->context, o->finalizer);
  if (o->destroy) o->destroy(o);
  if (target) release(target);
  [super dealloc];
}
@end
#define CLASS(name, super) @interface name : super \
@end \
@implementation name \
@end
CLASS(OS_dispatch_object, OS_object)
CLASS(OS_dispatch_queue, OS_dispatch_object)
CLASS(OS_dispatch_queue_attr, OS_dispatch_object)
CLASS(OS_dispatch_group, OS_dispatch_object)
CLASS(OS_dispatch_semaphore, OS_dispatch_object)
CLASS(OS_dispatch_source, OS_dispatch_object)
CLASS(OS_dispatch_data, OS_dispatch_object)
CLASS(OS_dispatch_io, OS_dispatch_object)
// Those that are part of the library are never freed.
@interface OS_dispatch_queue_static : OS_dispatch_queue
@end
@implementation OS_dispatch_queue_static
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
@end
@interface OS_dispatch_queue_attr_static : OS_dispatch_queue_attr
@end
@implementation OS_dispatch_queue_attr_static
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
@end

extern "C" { extern char queue_class[] __asm("_OBJC_CLASS_$_OS_dispatch_queue_static"), attr_class[] __asm("_OBJC_CLASS_$_OS_dispatch_queue_attr_static"); }
namespace {
struct StaticQueue : dispatch_queue_s {
  constexpr StaticQueue(const char *name, int q, bool is_main) { label = name; qos = q; main = is_main; root = !is_main; serial = is_main; kind = QUEUE; }
};
}
PERMANENT static StaticQueue roots[] = {{"com.apple.root.background-qos", QOS_CLASS_BACKGROUND, false}, {"com.apple.root.utility-qos", QOS_CLASS_UTILITY, false},
                              {"com.apple.root.default-qos", QOS_CLASS_DEFAULT, false}, {"com.apple.root.user-initiated-qos", QOS_CLASS_USER_INITIATED, false},
                              {"com.apple.root.user-interactive-qos", QOS_CLASS_USER_INTERACTIVE, false}};
extern "C" {
PERMANENT dispatch_queue_s _dispatch_main_q; PERMANENT dispatch_queue_attr_s _dispatch_queue_attr_concurrent;
}
__attribute__((constructor(101))) static void start() {
  for (auto &r : roots) r.isa = (uintptr_t)queue_class;
  auto &m = _dispatch_main_q;
  m.isa = (uintptr_t)queue_class; m.kind = QUEUE; m.main = true; m.label = "com.apple.main-thread"; m.qos = QOS_CLASS_USER_INTERACTIVE;
  m.items = new std::deque<Item>;
  _dispatch_queue_attr_concurrent.isa = (uintptr_t)attr_class; _dispatch_queue_attr_concurrent.kind = ATTRIBUTE; _dispatch_queue_attr_concurrent.concurrent = true;
}

void dispatch::misuse(const char *what) { std::fprintf(stderr, "dispatch: %s\n", what); std::abort(); }
int64_t dispatch::left_until(dispatch_time_t t) {
  if (t == DISPATCH_TIME_FOREVER) return INT64_MAX;
  if (t == DISPATCH_TIME_NOW) return 0;
  // Swift counts on the clock that goes on while the computer sleeps.
  if (t >> 62 == 2) return (int64_t)((t & INT64_MAX) - mach_continuous_time());
  if (t >> 63) { timespec now; clock_gettime(CLOCK_REALTIME, &now); return -(int64_t)t - (now.tv_sec * 1000000000ll + now.tv_nsec); }
  return (int64_t)(t - mach_absolute_time());
}
bool Signal::wait(Lock &l, dispatch_time_t until) {
  if (until == DISPATCH_TIME_FOREVER) { wait(l); return true; }
  int64_t left = left_until(until);
  if (left <= 0) return false;
  timespec t{(long)(left / 1000000000), (long)(left % 1000000000)};
  pthread_cond_timedwait_relative_np(&condition, &l.mutex, &t);
  return true;
}

// ---- threads

namespace {
struct Work { dispatch_function_t function; void *context; };
struct Pool {
  Lock lock; Signal work; std::deque<Work> waiting[5]; size_t count = 0; int idle = 0, threads = 0, limit; uint64_t taken = 0, checked = 0; bool checking = false;
  Pool() { limit = std::max(4l, sysconf(_SC_NPROCESSORS_ONLN)); }
};
// The queue of the work that a thread runs, and those around it.
struct Frame { dispatch_queue_s *queue; Frame *outer; };
}
static Pool &pool() { static Pool *p = new Pool; return *p; }
static thread_local Frame *frame;

static void *worker(void *) {
  auto &p = pool(); Guard g(p.lock);
  for (;;) {
    if (!p.count) {
      p.idle++;
      timespec t{5, 0}; int r = pthread_cond_timedwait_relative_np(&p.work.condition, &p.lock.mutex, &t);
      p.idle--;
      if (r && !p.count) { p.threads--; return nullptr; }
      continue;
    }
    Work w{};
    for (int i = 4; i >= 0; i--) if (!p.waiting[i].empty()) { w = p.waiting[i].front(); p.waiting[i].pop_front(); break; }
    p.count--; p.taken++;
    g.unlock(); w.function(w.context); g.lock();
  }
}
static bool add_thread(Pool &p) {
  pthread_attr_t a; pthread_t t;
  pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED); pthread_attr_setstacksize(&a, 1 << 20);
  bool ok = !pthread_create(&t, &a, worker, nullptr);
  pthread_attr_destroy(&a);
  if (ok) p.threads++;
  return ok;
}
static void work(int level, dispatch_function_t f, void *context) {
  auto &p = pool(); bool check = false;
  {
    Guard g(p.lock);
    p.waiting[level].push_back({f, context}); p.count++;
    if (p.idle > 0) p.work.one();
    if ((size_t)p.idle < p.count) { if (p.threads < p.limit) add_thread(p); else check = !std::exchange(p.checking, true); }
    if (!p.threads) misuse("cannot create a thread");
  }
  if (check) check_pool_later();
}
// Work may wait for other work. More threads come if none was taken lately.
bool dispatch::help_pool() {
  auto &p = pool(); Guard g(p.lock);
  if (p.count && p.taken == p.checked && p.threads < 512) add_thread(p);
  p.checked = p.taken;
  return p.checking = p.count != 0;
}

// ---- queues

static void leave(dispatch_group_s *);
static void run(dispatch_queue_s *q, const Item &item) noexcept {
  Frame f{q, frame}; frame = &f;
  void *objects = objc_autoreleasePoolPush();
  item.function(item.context);
  objc_autoreleasePoolPop(objects);
  frame = f.outer;
  auto done = item.done;
  if (item.group) { leave(item.group); }
  if (done) done->set();
}
// Takes what may start now. The lock is held.
static void take(dispatch_queue_s *q, std::vector<Item> &ready) {
  while (!q->items->empty() && !q->suspended && !q->exclusive) {
    bool alone = q->serial || q->items->front().barrier;
    if (alone && q->running) break;
    q->running++; q->exclusive = alone;
    ready.push_back(q->items->front()); q->items->pop_front();
  }
}
namespace { struct Job { dispatch_queue_s *queue; Item item; }; }
static void run_job(void *);
static void begin(dispatch_queue_s *q, std::vector<Item> &ready) {
  for (auto &item : ready) {
    if (item.here) { item.here->set(); continue; }
    auto job = new Job{retain(q), item}; auto target = q->target;
    if (target->root) work((roots[0].qos == target->qos ? 0 : (int)((StaticQueue *)target - roots)), run_job, job);
    else enqueue(target, {run_job, job});
  }
}
static void finish(dispatch_queue_s *q, std::vector<Item> &ready) { Guard g(q->lock); q->running--; q->exclusive = false; take(q, ready); }
static void run_job(void *context) {
  auto job = (Job *)context; auto q = job->queue; Item item = job->item; delete job;
  for (;;) {
    run(q, item);
    std::vector<Item> ready; finish(q, ready);
    // The next one can use this thread.
    bool go = !ready.empty() && !ready.front().here;
    if (go) { item = ready.front(); ready.erase(ready.begin()); }
    begin(q, ready);
    if (!go) break;
  }
  release(q);
}
static std::atomic<void (*)()> main_waker; static Signal main_signal;
void dispatch::enqueue(dispatch_queue_s *q, Item item) {
  if (q->root) {
    auto job = new Job{q, item};
    work((int)((StaticQueue *)q - roots), [](void *c) { auto j = (Job *)c; Job copy = *j; delete j; run(copy.queue, copy.item); }, job);
    return;
  }
  if (q->main) { { Guard g(q->lock); q->items->push_back(item); main_signal.all(); } if (auto w = main_waker.load()) w(); return; }
  std::vector<Item> ready;
  { Guard g(q->lock); q->items->push_back(item); take(q, ready); }
  begin(q, ready);
}
dispatch_queue_s::~dispatch_queue_s() {
  if (specific) { for (auto &s : *specific) if (s.second.destructor) s.second.destructor(s.second.value); delete specific; }
  delete items; std::free((void *)label);
}
static bool is_current(dispatch_queue_s *q) {
  if (q->main && !frame) return pthread_main_np();
  for (auto f = frame; f; f = f->outer) for (auto c = f->queue; c; c = c->target) if (c == q) return true;
  return false;
}
static void run_and_wait(dispatch_queue_s *q, void *context, dispatch_function_t f, bool barrier) {
  if (q->root) { run(q, {f, context}); return; }
  if ((q->serial || barrier) && is_current(q)) misuse("dispatch_sync waits for the queue that it runs on");
  Turn turn; Item item{f, context, barrier};
  if (q->main || !q->target->root) { item.done = &turn; enqueue(q, item); turn.wait(); return; }
  auto kept = keep(q); bool now = false; item.here = &turn;
  std::vector<Item> ready;
  {
    Guard g(q->lock);
    bool alone = q->serial || barrier;
    if (q->items->empty() && !q->suspended && !q->exclusive && !(alone && q->running)) { q->running++; q->exclusive = alone; now = true; }
    else { q->items->push_back(item); take(q, ready); }
  }
  begin(q, ready);
  if (!now) turn.wait();
  run(q, item);
  ready.clear(); finish(q, ready); begin(q, ready);
}
static long main_done;
static void drain_main() {
  auto &q = _dispatch_main_q; std::deque<Item> now;
  // What arrives meanwhile has to wait for the next round.
  { Guard g(q.lock); if (q.suspended || q.exclusive) return; q.exclusive = true; now.swap(*q.items); }
  while (!now.empty()) {
    Item i = now.front(); now.pop_front(); run(&q, i); main_done++;
    Guard g(q.lock); if (q.suspended) { q.items->insert(q.items->begin(), now.begin(), now.end()); break; }
  }
  Guard g(q.lock); q.exclusive = false;
}
static dispatch_queue_s *root_for(int qos) { for (auto &r : roots) if (r.qos >= qos && qos) return &r; return &roots[2]; }
static dispatch_queue_s *make_queue(const char *label, dispatch_queue_attr_s *a, dispatch_queue_s *target) {
  auto q = make<dispatch_queue_s>("OS_dispatch_queue", QUEUE);
  q->items = new std::deque<Item>; q->label = strdup(label ? label : ""); q->serial = !(a && a->concurrent); q->qos = a ? a->qos : 0;
  q->inactive = a && a->inactive; q->suspended = q->inactive; q->target = retain(target ? target : root_for(q->qos));
  return q;
}
static void change_suspension(dispatch_queue_s *q, int by, bool activate) {
  std::vector<Item> ready;
  {
    Guard g(q->lock);
    if (activate) { if (!q->inactive) return; by = -1; }
    if (by < 0) q->inactive = false;
    if ((q->suspended += by) < 0) misuse("dispatch_resume without dispatch_suspend");
    if (!q->main) take(q, ready); else if (!q->suspended) main_signal.all();
  }
  begin(q, ready);
  if (q->main && by < 0) if (auto w = main_waker.load()) w();
}
void change_source(dispatch_object_t, int by, bool activate);

extern "C" {
void _dispatch_main_queue_callback_4CF(void *) { drain_main(); }
// A run loop waits for messages at this port. One message is enough to say
// that the queue has work.
unsigned _dispatch_get_main_queue_port_4CF(void) {
  static mach_port_t port; static dispatch_once_t once;
  dispatch_once_f(&once, nullptr, [](void *) {
    mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port);
    mach_port_limits_t limit = {1}; mach_port_set_attributes(mach_task_self(), port, MACH_PORT_LIMITS_INFO, (integer_t *)&limit, MACH_PORT_LIMITS_INFO_COUNT);
    main_waker = [] {
      mach_msg_header_t m = {}; m.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_MAKE_SEND, 0); m.msgh_size = sizeof m; m.msgh_remote_port = port;
      mach_msg(&m, MACH_SEND_MSG | MACH_SEND_TIMEOUT, sizeof m, 0, 0, 0, 0);
    };
    bool work; { Guard g(_dispatch_main_q.lock); work = !_dispatch_main_q.items->empty(); }
    if (work) main_waker.load()();
  });
  return port;
}
void _mxe_dispatch_set_main_waker(void (*f)(void)) { main_waker = f; }
void _mxe_dispatch_state(long out[4]) { auto &q = _dispatch_main_q; Guard g(q.lock); out[0] = (long)q.items->size(); out[1] = q.suspended; out[2] = q.exclusive; out[3] = main_done; }
void dispatch_main(void) {
  if (!pthread_main_np()) misuse("dispatch_main outside of the main thread");
  for (;;) { { Guard g(_dispatch_main_q.lock); while (_dispatch_main_q.items->empty() || _dispatch_main_q.suspended) main_signal.wait(_dispatch_main_q.lock); } drain_main(); }
}

void dispatch_retain(dispatch_object_t o) { retain(o); }
void dispatch_release(dispatch_object_t o) { release(o); }
id os_retain(id o) { return objc_retain(o); }
void os_release(id o) { objc_release(o); }
void dispatch_set_context(dispatch_object_t o, void *c) { ((Base *)o)->context = c; }
void *dispatch_get_context(dispatch_object_t o) { return ((Base *)o)->context; }
void dispatch_set_finalizer_f(dispatch_object_t o, dispatch_function_t f) { ((Base *)o)->finalizer = f; }
void dispatch_set_target_queue(dispatch_object_t o, dispatch_queue_t t) {
  auto b = (Base *)o;
  if (b->kind == QUEUE && (((dispatch_queue_t)o)->root || ((dispatch_queue_t)o)->main)) return;
  if (!t) t = b->kind == QUEUE ? root_for(((dispatch_queue_t)o)->qos) : &roots[2];
  retain(t);
  dispatch_queue_s *old;
  if (b->kind == QUEUE) { Guard g(((dispatch_queue_t)o)->lock); old = std::exchange(b->target, t); } else old = std::exchange(b->target, t);
  if (old) release(old);
}
void dispatch_suspend(dispatch_object_t o) { auto b = (Base *)o; if (b->kind == QUEUE) change_suspension((dispatch_queue_t)o, 1, false); else if (b->kind == SOURCE) change_source(o, 1, false); }
void dispatch_resume(dispatch_object_t o) { auto b = (Base *)o; if (b->kind == QUEUE) change_suspension((dispatch_queue_t)o, -1, false); else if (b->kind == SOURCE) change_source(o, -1, false); }
void dispatch_activate(dispatch_object_t o) { auto b = (Base *)o; if (b->kind == QUEUE) change_suspension((dispatch_queue_t)o, 0, true); else if (b->kind == SOURCE) change_source(o, 0, true); }

dispatch_queue_t dispatch_get_global_queue(long id, unsigned long) {
  switch (id) {
    case QOS_CLASS_USER_INTERACTIVE: return &roots[4];
    case QOS_CLASS_USER_INITIATED: case DISPATCH_QUEUE_PRIORITY_HIGH: return &roots[3];
    case QOS_CLASS_UTILITY: case DISPATCH_QUEUE_PRIORITY_LOW: return &roots[1];
    case QOS_CLASS_BACKGROUND: case DISPATCH_QUEUE_PRIORITY_BACKGROUND: return &roots[0];
    default: return &roots[2];
  }
}
dispatch_queue_t dispatch_get_current_queue(void) { return frame ? frame->queue : pthread_main_np() ? &_dispatch_main_q : &roots[2]; }
dispatch_queue_t dispatch_queue_create(const char *l, dispatch_queue_attr_t a) { return make_queue(l, a, nullptr); }
dispatch_queue_t dispatch_queue_create_with_target(const char *l, dispatch_queue_attr_t a, dispatch_queue_t t) { return make_queue(l, a, t); }
dispatch_queue_t dispatch_workloop_create(const char *l) { return make_queue(l, nullptr, nullptr); }
dispatch_queue_t dispatch_workloop_create_inactive(const char *l) { auto q = make_queue(l, nullptr, nullptr); q->inactive = true; q->suspended = 1; return q; }
static dispatch_queue_attr_t change(dispatch_queue_attr_t a, void (^f)(dispatch_queue_attr_s *)) {
  // One object per combination, never freed.
  static std::map<std::tuple<bool, bool, int>, dispatch_queue_attr_t> *all = new std::map<std::tuple<bool, bool, int>, dispatch_queue_attr_t>; static Lock lock;
  dispatch_queue_attr_s wanted; if (a) { wanted.concurrent = a->concurrent; wanted.inactive = a->inactive; wanted.qos = a->qos; }
  f(&wanted); Guard g(lock);
  auto &o = (*all)[{wanted.concurrent, wanted.inactive, wanted.qos}];
  if (!o) { o = make<dispatch_queue_attr_s>("OS_dispatch_queue_attr_static", ATTRIBUTE); o->concurrent = wanted.concurrent; o->inactive = wanted.inactive; o->qos = wanted.qos; }
  return o;
}
dispatch_queue_attr_t dispatch_queue_attr_make_with_qos_class(dispatch_queue_attr_t a, dispatch_qos_class_t q, int) { return change(a, ^(dispatch_queue_attr_s *n) { n->qos = q; }); }
dispatch_queue_attr_t dispatch_queue_attr_make_initially_inactive(dispatch_queue_attr_t a) { return change(a, ^(dispatch_queue_attr_s *n) { n->inactive = true; }); }
dispatch_queue_attr_t dispatch_queue_attr_make_with_autorelease_frequency(dispatch_queue_attr_t a, dispatch_autorelease_frequency_t) { return a; }
const char *dispatch_queue_get_label(dispatch_queue_t q) { return (q ? q : dispatch_get_current_queue())->label; }
dispatch_qos_class_t dispatch_queue_get_qos_class(dispatch_queue_t q, int *p) { if (p) *p = 0; return q->qos; }
void dispatch_queue_set_specific(dispatch_queue_t q, const void *key, void *v, dispatch_function_t d) {
  dispatch_queue_s::Specific old{};
  {
    Guard g(q->lock);
    if (!q->specific) q->specific = new std::map<const void *, dispatch_queue_s::Specific>;
    if (v) old = std::exchange((*q->specific)[key], {v, d}); else if (auto f = q->specific->find(key); f != q->specific->end()) { old = f->second; q->specific->erase(f); }
  }
  if (old.destructor) dispatch_async_f(&roots[2], old.value, old.destructor);
}
void *dispatch_queue_get_specific(dispatch_queue_t q, const void *key) { Guard g(q->lock); if (!q->specific) return nullptr; auto f = q->specific->find(key); return f == q->specific->end() ? nullptr : f->second.value; }
void *dispatch_get_specific(const void *key) {
  for (auto f = frame; f; f = f->outer) for (auto q = f->queue; q; q = q->target) if (void *v = dispatch_queue_get_specific(q, key)) return v;
  return !frame && pthread_main_np() ? dispatch_queue_get_specific(&_dispatch_main_q, key) : nullptr;
}
void dispatch_assert_queue(dispatch_queue_t q) { if (!is_current(q)) misuse("work runs on a wrong queue"); }
void dispatch_assert_queue_not(dispatch_queue_t q) { if (is_current(q)) misuse("work runs on a wrong queue"); }
void dispatch_assert_queue_barrier(dispatch_queue_t q) { dispatch_assert_queue(q); }

void dispatch_async_f(dispatch_queue_t q, void *c, dispatch_function_t f) { enqueue(q, {f, c}); }
// A job of Swift is an object. Behind the five words of its class are a kind and the function that runs it.
static void run_swift_job(void *job) { ((void (*)(void *, void *, uint32_t))(*(void ***)job)[6])(job, nullptr, 0); }
void dispatch_async_swift_job(dispatch_queue_t q, void *job, dispatch_qos_class_t) { enqueue(q, {run_swift_job, job}); }
void dispatch_async(dispatch_queue_t q, dispatch_block_t b) { enqueue(q, {call_and_release_block, _Block_copy(b)}); }
void dispatch_barrier_async_f(dispatch_queue_t q, void *c, dispatch_function_t f) { enqueue(q, {f, c, true}); }
void dispatch_barrier_async(dispatch_queue_t q, dispatch_block_t b) { enqueue(q, {call_and_release_block, _Block_copy(b), true}); }
void dispatch_sync_f(dispatch_queue_t q, void *c, dispatch_function_t f) { run_and_wait(q, c, f, false); }
void dispatch_sync(dispatch_queue_t q, dispatch_block_t b) { run_and_wait(q, (void *)b, call_block, false); }
void dispatch_barrier_sync_f(dispatch_queue_t q, void *c, dispatch_function_t f) { run_and_wait(q, c, f, true); }
void dispatch_barrier_sync(dispatch_queue_t q, dispatch_block_t b) { run_and_wait(q, (void *)b, call_block, true); }
void dispatch_async_and_wait_f(dispatch_queue_t q, void *c, dispatch_function_t f) { run_and_wait(q, c, f, false); }
void dispatch_async_and_wait(dispatch_queue_t q, dispatch_block_t b) { run_and_wait(q, (void *)b, call_block, false); }

void dispatch_apply_f(size_t n, dispatch_queue_t q, void *c, void (*f)(void *, size_t)) {
  if (!n) return;
  if (q && !q->root && (q->serial || q->target->serial)) {
    struct All { size_t n; void *c; void (*f)(void *, size_t); } all{n, c, f};
    dispatch_sync_f(q, &all, [](void *p) { auto a = (All *)p; for (size_t i = 0; i < a->n; i++) a->f(a->c, i); });
    return;
  }
  struct Shared { std::atomic<size_t> next{0}, done{0}, users; size_t n; void *c; void (*f)(void *, size_t); Turn turn; };
  auto s = new Shared; s->n = n; s->c = c; s->f = f;
  auto part = [](void *p) {
    auto s = (Shared *)p;
    for (size_t i; (i = s->next++) < s->n;) { s->f(s->c, i); if (++s->done == s->n) s->turn.set(); }
    if (--s->users == 0) delete s;
  };
  size_t helpers = std::min<size_t>(n - 1, pool().limit - 1);
  s->users = helpers + 2;
  for (size_t i = 0; i < helpers; i++) dispatch_async_f(q ? q : &roots[2], s, part);
  part(s); s->turn.wait();
  if (--s->users == 0) delete s;
}
void dispatch_apply(size_t n, dispatch_queue_t q, void (^b)(size_t)) { dispatch_apply_f(n, q, (void *)b, [](void *b, size_t i) { ((void (^)(size_t))b)(i); }); }
}

static void after(dispatch_time_t t, dispatch_queue_t q, Item item) {
  if (t == DISPATCH_TIME_FOREVER) return;
  int64_t left = left_until(t);
  if (left <= 0) { enqueue(q, item); return; }
  retain(q); add_timer(mach_absolute_time() + left, [=] { enqueue(q, item); release(q); });
}
extern "C" {
void dispatch_after_f(dispatch_time_t t, dispatch_queue_t q, void *c, dispatch_function_t f) { after(t, q, {f, c}); }
void dispatch_after(dispatch_time_t t, dispatch_queue_t q, dispatch_block_t b) { after(t, q, {call_and_release_block, _Block_copy(b)}); }

// ---- groups

dispatch_group_t dispatch_group_create(void) { return make<dispatch_group_s>("OS_dispatch_group", GROUP); }
void dispatch_group_enter(dispatch_group_t g) { Guard l(g->lock); if (g->count++ == 0) retain(g); }
void dispatch_group_leave(dispatch_group_t g) { leave(g); }
long dispatch_group_wait(dispatch_group_t g, dispatch_time_t t) {
  Guard l(g->lock); uint64_t now = g->generation;
  while (g->count && g->generation == now) if (!g->empty.wait(g->lock, t)) return 49;
  return 0;
}
static void group_item(dispatch_group_t g, dispatch_queue_t q, Item i) { dispatch_group_enter(g); i.group = g; enqueue(q, i); }
void dispatch_group_async_f(dispatch_group_t g, dispatch_queue_t q, void *c, dispatch_function_t f) { group_item(g, q, {f, c}); }
void dispatch_group_async(dispatch_group_t g, dispatch_queue_t q, dispatch_block_t b) { group_item(g, q, {call_and_release_block, _Block_copy(b)}); }
static void notify(dispatch_group_t g, dispatch_queue_t q, Item i) {
  { Guard l(g->lock); if (g->count) { g->notify.push_back({retain(q), i}); return; } }
  enqueue(q, i);
}
void dispatch_group_notify_f(dispatch_group_t g, dispatch_queue_t q, void *c, dispatch_function_t f) { notify(g, q, {f, c}); }
void dispatch_group_notify(dispatch_group_t g, dispatch_queue_t q, dispatch_block_t b) { notify(g, q, {call_and_release_block, _Block_copy(b)}); }

// ---- semaphores

int __ulock_wait(uint32_t, void *, uint64_t, uint32_t); int __ulock_wake(uint32_t, void *, uint64_t);
dispatch_semaphore_t dispatch_semaphore_create(long n) { if (n < 0) return nullptr; auto s = make<dispatch_semaphore_s>("OS_dispatch_semaphore", SEMAPHORE); s->value = (int32_t)n; return s; }
long dispatch_semaphore_signal(dispatch_semaphore_t s) { s->value++; if (!s->waiting) return 0; __ulock_wake(1, &s->value, 0); return 1; }
long dispatch_semaphore_wait(dispatch_semaphore_t s, dispatch_time_t t) {
  for (;;) {
    int32_t v = s->value;
    while (v > 0) if (s->value.compare_exchange_weak(v, v - 1)) return 0;
    int64_t left = left_until(t);
    if (left <= 0) return 49;
    s->waiting++; __ulock_wait(1, &s->value, 0, t == DISPATCH_TIME_FOREVER ? 0 : (uint32_t)std::min<int64_t>(left / 1000 + 1, 1000000000)); s->waiting--;
  }
}
}
static void leave(dispatch_group_s *g) {
  std::vector<std::pair<dispatch_queue_s *, Item>> all;
  {
    Guard l(g->lock);
    if (g->count == 0) misuse("dispatch_group_leave without dispatch_group_enter");
    if (--g->count) return;
    g->generation++; g->empty.all(); all.swap(g->notify);
  }
  for (auto &n : all) { enqueue(n.first, n.second); release(n.first); }
  release(g);
}

// ---- blocks that can be cancelled and awaited

namespace { struct Task { std::atomic<bool> cancelled{false}; dispatch_group_t done = dispatch_group_create(); std::atomic<bool> ran{false}; dispatch_block_t block; ~Task() { release(done); _Block_release(block); } }; }
static Lock task_lock; static std::map<const void *, std::weak_ptr<Task>> &tasks() { static auto *m = new std::map<const void *, std::weak_ptr<Task>>; return *m; }
static std::shared_ptr<Task> task(dispatch_block_t b) { Guard g(task_lock); auto f = tasks().find(b); auto t = f == tasks().end() ? nullptr : f->second.lock(); if (!t) misuse("not a block of dispatch_block_create"); return t; }
extern "C" {
dispatch_block_t dispatch_block_create(dispatch_block_flags_t, dispatch_block_t b) {
  auto t = std::make_shared<Task>(); t->block = (dispatch_block_t)_Block_copy(b); dispatch_group_enter(t->done);
  auto out = (dispatch_block_t)_Block_copy(^{ if (!t->cancelled) t->block(); if (!t->ran.exchange(true)) dispatch_group_leave(t->done); });
  Guard g(task_lock); std::erase_if(tasks(), [](auto &e) { return e.second.expired(); }); tasks()[out] = t;
  return out;
}
dispatch_block_t dispatch_block_create_with_qos_class(dispatch_block_flags_t f, dispatch_qos_class_t, int, dispatch_block_t b) { return dispatch_block_create(f, b); }
void dispatch_block_perform(dispatch_block_flags_t, dispatch_block_t b) { b(); }
void dispatch_block_cancel(dispatch_block_t b) { task(b)->cancelled = true; }
long dispatch_block_testcancel(dispatch_block_t b) { return task(b)->cancelled; }
long dispatch_block_wait(dispatch_block_t b, dispatch_time_t t) { return dispatch_group_wait(task(b)->done, t); }
void dispatch_block_notify(dispatch_block_t b, dispatch_queue_t q, dispatch_block_t n) { dispatch_group_notify(task(b)->done, q, n); }
}
