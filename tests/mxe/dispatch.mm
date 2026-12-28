// Checks libdispatch as a macOS program uses it. Built with ARC.
#include <atomic>
#include <cerrno>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dispatch/dispatch.h>
#include <fcntl.h>
#include <memory>
#include <notify.h>
#include <pthread.h>
#include <string>
#include <sys/event.h>
#include <sys/wait.h>
#include <unistd.h>
#include <vector>

static int unbuffered = std::setvbuf(stdout, nullptr, _IONBF, 0);
static int checks, failures;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; std::printf("FAIL %d: %s\n", __LINE__, #__VA_ARGS__); } } while (0)
static dispatch_time_t in_ms(int64_t n) { return dispatch_time(DISPATCH_TIME_NOW, n * (int64_t)NSEC_PER_MSEC); }
static uint64_t now_ms() { timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000ull + t.tv_nsec / 1000000; }
static bool done(dispatch_semaphore_t s, int ms = 5000) { return dispatch_semaphore_wait(s, in_ms(ms)) == 0; }

static std::atomic<int> alive;
@interface Token : NSObject
@end
@implementation Token
- (instancetype)init { alive++; return [super init]; }
- (void)dealloc { alive--; }
@end

static void queues() {
  dispatch_queue_t serial = dispatch_queue_create("test.serial", DISPATCH_QUEUE_SERIAL);
  dispatch_queue_t parallel = dispatch_queue_create("test.parallel", DISPATCH_QUEUE_CONCURRENT);
  CHECK(!std::strcmp(dispatch_queue_get_label(serial), "test.serial"));
  CHECK([serial isKindOfClass:[NSObject class]]);
  auto order = std::make_shared<std::vector<int>>();
  for (int i = 0; i < 5000; i++) dispatch_async(serial, ^{ order->push_back(i); });
  __block bool sorted = true;
  dispatch_sync(serial, ^{ for (int i = 0; i < 5000; i++) if (order->at(i) != i) sorted = false; });
  CHECK(sorted && order->size() == 5000);

  // Readers together, a writer alone.
  auto inside = std::make_shared<std::atomic<int>>(0), most = std::make_shared<std::atomic<int>>(0), bad = std::make_shared<std::atomic<int>>(0);
  dispatch_group_t g = dispatch_group_create();
  for (int i = 0; i < 40; i++) {
    dispatch_group_async(g, parallel, ^{ int n = ++*inside; if (n > *most) *most = n; usleep(2000); --*inside; });
    if (i % 10 == 9) dispatch_barrier_async(parallel, ^{ if (++*inside != 1) ++*bad; usleep(1000); --*inside; });
  }
  CHECK(dispatch_group_wait(g, in_ms(10000)) == 0);
  dispatch_barrier_sync(parallel, ^{ if (++*inside != 1) ++*bad; --*inside; });
  CHECK(*most > 1); CHECK(*bad == 0);

  // Many threads that wait for each other through one queue.
  __block long sum = 0;
  dispatch_apply(20000, dispatch_get_global_queue(0, 0), ^(size_t i) { dispatch_sync(serial, ^{ sum += (long)i; }); });
  CHECK(sum == 20000l * 19999 / 2);
  __block int nested = 0;
  dispatch_apply(8, DISPATCH_APPLY_AUTO, ^(size_t) { dispatch_apply(8, DISPATCH_APPLY_AUTO, ^(size_t) { __sync_fetch_and_add(&nested, 1); }); });
  CHECK(nested == 64);

  extern void processes(); processes();

  // More waiting work than processors.
  dispatch_semaphore_t gate = dispatch_semaphore_create(0); dispatch_group_t all = dispatch_group_create();
  for (int i = 0; i < 100; i++) dispatch_group_async(all, dispatch_get_global_queue(0, 0), ^{ dispatch_semaphore_wait(gate, DISPATCH_TIME_FOREVER); });
  dispatch_group_async(all, dispatch_get_global_queue(0, 0), ^{ for (int i = 0; i < 100; i++) dispatch_semaphore_signal(gate); });
  CHECK(dispatch_group_wait(all, in_ms(20000)) == 0);

  // Target queues, suspension, inactive queues, values.
  static char key;
  dispatch_queue_t child = dispatch_queue_create_with_target("test.child", DISPATCH_QUEUE_CONCURRENT, serial);
  dispatch_queue_set_specific(serial, &key, (void *)7, nullptr);
  __block void *value = nullptr; dispatch_sync(child, ^{ value = dispatch_get_specific(&key); dispatch_assert_queue(serial); });
  CHECK(value == (void *)7 && dispatch_get_specific(&key) == nullptr);
  dispatch_semaphore_t ran = dispatch_semaphore_create(0);
  dispatch_suspend(serial); dispatch_async(child, ^{ dispatch_semaphore_signal(ran); });
  CHECK(!done(ran, 30)); dispatch_resume(serial); CHECK(done(ran));
  dispatch_queue_t later = dispatch_queue_create("test.later", dispatch_queue_attr_make_initially_inactive(dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0)));
  dispatch_async(later, ^{ dispatch_semaphore_signal(ran); });
  CHECK(!done(ran, 30)); dispatch_activate(later); CHECK(done(ran));
  CHECK(dispatch_queue_get_qos_class(later, nullptr) == QOS_CLASS_UTILITY);

  uint64_t start = now_ms();
  dispatch_after(in_ms(50), serial, ^{ dispatch_semaphore_signal(ran); });
  CHECK(done(ran)); uint64_t took = now_ms() - start; CHECK(took >= 49 && took < 1000);
  dispatch_after(dispatch_walltime(nullptr, 20 * (int64_t)NSEC_PER_MSEC), serial, ^{ dispatch_semaphore_signal(ran); });
  CHECK(done(ran));

  dispatch_group_notify(all, serial, ^{ dispatch_semaphore_signal(ran); }); CHECK(done(ran));
  dispatch_group_enter(all); dispatch_group_notify(all, serial, ^{ dispatch_semaphore_signal(ran); });
  CHECK(!done(ran, 20)); CHECK(dispatch_group_wait(all, in_ms(5)) != 0); dispatch_group_leave(all); CHECK(done(ran));

  __block int calls = 0;
  dispatch_block_t block = dispatch_block_create((dispatch_block_flags_t)0, ^{ calls++; });
  dispatch_async(serial, block); CHECK(dispatch_block_wait(block, in_ms(5000)) == 0 && calls == 1);
  dispatch_block_t never = dispatch_block_create((dispatch_block_flags_t)0, ^{ calls++; });
  dispatch_block_cancel(never); dispatch_sync(serial, never); CHECK(calls == 1 && dispatch_block_testcancel(never));
}

static void memory() {
  @autoreleasepool {
    dispatch_queue_t q = dispatch_queue_create("test.memory", nullptr);
    for (int i = 0; i < 1000; i++) { Token *t = [Token new]; dispatch_async(q, ^{ [t hash]; }); }
    dispatch_sync(q, ^{});
    Token *t = [Token new];
    dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, q);
    dispatch_source_set_timer(s, DISPATCH_TIME_NOW, NSEC_PER_MSEC, 0);
    dispatch_semaphore_t gone = dispatch_semaphore_create(0);
    // The handler owns its source until it is cancelled.
    dispatch_source_set_event_handler(s, ^{ [t hash]; dispatch_source_cancel(s); });
    dispatch_source_set_cancel_handler(s, ^{ dispatch_semaphore_signal(gone); });
    dispatch_resume(s); CHECK(done(gone)); dispatch_sync(q, ^{});
  }
  for (int i = 0; i < 200 && alive; i++) usleep(5000);
  CHECK(alive == 0);
}

static void sources() {
  dispatch_queue_t q = dispatch_queue_create("test.sources", nullptr); dispatch_semaphore_t ran = dispatch_semaphore_create(0);
  dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, q);
  __block unsigned long ticks = 0; __weak dispatch_source_t weak = timer;
  dispatch_source_set_timer(timer, in_ms(10), 10 * NSEC_PER_MSEC, 0);
  dispatch_source_set_event_handler(timer, ^{ ticks += dispatch_source_get_data(weak); if (ticks >= 5) dispatch_semaphore_signal(ran); });
  uint64_t start = now_ms(); dispatch_resume(timer); CHECK(done(ran)); CHECK(now_ms() - start >= 49);
  dispatch_source_cancel(timer); dispatch_sync(q, ^{}); unsigned long last = ticks; usleep(40000); CHECK(ticks == last && dispatch_source_testcancel(timer));

  int fds[2]; pipe(fds); dispatch_semaphore_t got = dispatch_semaphore_create(0);
  dispatch_source_t reader = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, (uintptr_t)fds[0], 0, q);
  __block std::string text; int fd = fds[0];
  dispatch_source_set_event_handler(reader, ^{ char b[64]; ssize_t n = read(fd, b, sizeof b); if (n > 0) text.append(b, (size_t)n); dispatch_semaphore_signal(got); });
  dispatch_source_set_cancel_handler(reader, ^{ close(fd); dispatch_semaphore_signal(got); });
  dispatch_resume(reader);
  write(fds[1], "one", 3); CHECK(done(got)); write(fds[1], "two", 3); CHECK(done(got));
  __block bool equal = false; dispatch_sync(q, ^{ equal = text == "onetwo"; }); CHECK(equal);
  dispatch_source_cancel(reader); CHECK(done(got)); close(fds[1]);

  dispatch_source_t add = dispatch_source_create(DISPATCH_SOURCE_TYPE_DATA_ADD, 0, 0, q); __block unsigned long total = 0; __weak dispatch_source_t weak_add = add;
  dispatch_source_set_event_handler(add, ^{ if ((total += dispatch_source_get_data(weak_add)) == 1000) dispatch_semaphore_signal(got); });
  dispatch_resume(add); dispatch_apply(1000, dispatch_get_global_queue(0, 0), ^(size_t) { dispatch_source_merge_data(add, 1); }); CHECK(done(got)); dispatch_source_cancel(add);

  std::signal(SIGUSR1, SIG_IGN);
  dispatch_source_t sig = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGUSR1, 0, q);
  dispatch_source_set_event_handler(sig, ^{ dispatch_semaphore_signal(got); }); dispatch_resume(sig);
  kill(getpid(), SIGUSR1); CHECK(done(got)); dispatch_source_cancel(sig);
}

static void data() {
  dispatch_data_t a = dispatch_data_create("Hello ", 6, nullptr, DISPATCH_DATA_DESTRUCTOR_DEFAULT), b = dispatch_data_create(strdup("world"), 5, nullptr, DISPATCH_DATA_DESTRUCTOR_FREE);
  dispatch_data_t both = dispatch_data_create_concat(a, b); CHECK(dispatch_data_get_size(both) == 11);
  const void *p; size_t n; dispatch_data_t map = dispatch_data_create_map(dispatch_data_create_subrange(both, 4, 4), &p, &n);
  CHECK(n == 4 && !std::memcmp(p, "o wo", 4) && map);
  __block std::string pieces; dispatch_data_apply(both, ^bool(dispatch_data_t, size_t at, const void *q, size_t s) { pieces += std::to_string(at) + std::string((const char *)q, s) + "|"; return true; });
  CHECK(pieces == "0Hello |6world|"); CHECK(dispatch_data_get_size(dispatch_data_empty) == 0);

  char path[] = "/tmp/mxe-dispatch-XXXXXX"; int fd = mkstemp(path); unlink(path);
  dispatch_queue_t q = dispatch_queue_create("test.io", nullptr); dispatch_semaphore_t end = dispatch_semaphore_create(0);
  dispatch_io_t io = dispatch_io_create(DISPATCH_IO_RANDOM, fd, q, ^(int e) { CHECK(e == 0); dispatch_semaphore_signal(end); });
  __block size_t read_back = 0; __block int error = -1;
  dispatch_io_write(io, 0, both, q, ^(bool d, dispatch_data_t, int e) { if (d) error = e; });
  dispatch_io_read(io, 6, SIZE_MAX, q, ^(bool, dispatch_data_t d, int) { if (d) read_back += dispatch_data_get_size(d); });
  dispatch_io_close(io, 0); CHECK(done(end)); CHECK(error == 0 && read_back == 5); close(fd);
}

// Messages under a name, see notify.h.
static void messages() {
  dispatch_queue_t q = dispatch_queue_create("test.notify", nullptr); __block int seen = 0, got = 0; int a = -1, b = -1, c = -1, check = 0; const char *name = "org.anyos.test";
  CHECK(!notify_post(name) && notify_post("") == NOTIFY_STATUS_INVALID_NAME && !notify_is_valid_token(1));
  CHECK(!notify_register_dispatch(name, &a, q, ^(int t) { seen++; got = t; }) && notify_is_valid_token(a));
  CHECK(!notify_register_check(name, &b) && b != a && !notify_check(b, &check) && check && !notify_check(b, &check) && !check);
  CHECK(!notify_post(name)); dispatch_sync(q, ^{}); CHECK(seen == 1 && got == a); CHECK(!notify_check(b, &check) && check);
  uint64_t state = 1; CHECK(!notify_get_state(a, &state) && !state && !notify_set_state(b, 77) && !notify_get_state(a, &state) && state == 77);
  // Several while nobody wants to hear arrive as one.
  CHECK(!notify_suspend(a)); notify_post(name); notify_post(name); dispatch_sync(q, ^{}); CHECK(seen == 1); CHECK(!notify_resume(a)); dispatch_sync(q, ^{}); CHECK(seen == 2);
  int fd = -1; CHECK(!notify_register_file_descriptor(name, &fd, 0, &c)); notify_post(name); unsigned char n[4] = {}; CHECK(read(fd, n, 4) == 4 && (n[2] << 8 | n[3]) == c);
  dispatch_sync(q, ^{}); int before = seen;
  CHECK(!notify_cancel(a) && !notify_is_valid_token(a) && notify_cancel(a) == NOTIFY_STATUS_INVALID_TOKEN); notify_post(name); dispatch_sync(q, ^{}); CHECK(seen == before);
  CHECK(!notify_cancel(b) && !notify_cancel(c) && read(fd, n, 4) < 0); CHECK(!notify_register_check(name, &a) && !notify_get_state(a, &state) && !state && !notify_cancel(a)); dispatch_release(q);
}
// What Swift's library for tasks takes from the system.
extern "C" int pthread_key_init_np(int, void (*)(void *)); extern "C" void os_unfair_recursive_lock_lock_with_options(void *, uint32_t); extern "C" void os_unfair_recursive_lock_unlock(void *);
static thread_local int own = 5;
static void swift() {
  CHECK(!pthread_key_init_np(103, nullptr) && !pthread_getspecific(103)); own = 6; pthread_setspecific(103, &own);
  CHECK(own == 6 && pthread_getspecific(103) == &own); own = 7; CHECK(pthread_getspecific(103) == &own && own == 7); pthread_setspecific(103, nullptr); CHECK(own == 7);
  struct { uint32_t owner, count; } lock = {}; os_unfair_recursive_lock_lock_with_options(&lock, 0); os_unfair_recursive_lock_lock_with_options(&lock, 0); os_unfair_recursive_lock_unlock(&lock); CHECK(lock.owner); os_unfair_recursive_lock_unlock(&lock); CHECK(!lock.owner);
  // A time of the clock that goes on during sleep, as bits 63 and 62 say.
  timespec from, to; clock_gettime(CLOCK_MONOTONIC_RAW, &from); dispatch_semaphore_t done = dispatch_semaphore_create(0);
  uint64_t now = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW); dispatch_time_t at = (now + 60000000) | 1ull << 63;
  dispatch_after(at, dispatch_get_global_queue(0, 0), ^{ dispatch_semaphore_signal(done); }); CHECK(!dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5000000000)));
  clock_gettime(CLOCK_MONOTONIC_RAW, &to); long ms = (to.tv_sec - from.tv_sec) * 1000 + (to.tv_nsec - from.tv_nsec) / 1000000; CHECK(ms >= 59 && ms < 3000); dispatch_release(done);
}

// The end of a process is told once it is there, and not before.
void processes() {
  int ends[2]; CHECK(pipe(ends) == 0); const int in = ends[0], out = ends[1]; __block pid_t child = 0; dispatch_semaphore_t gone = dispatch_semaphore_create(0);
  // As browsers do it: another thread starts the process.
  dispatch_sync(dispatch_queue_create("start", nullptr), ^{ child = fork(); if (!child) { close(out); char c; read(in, &c, 1); _exit(7); } }); CHECK(child > 0); close(in);
  dispatch_source_t s = dispatch_source_create(DISPATCH_SOURCE_TYPE_PROC, (uintptr_t)child, DISPATCH_PROC_EXIT, dispatch_get_global_queue(0, 0));
  __block unsigned long data = 0; dispatch_source_set_event_handler(s, ^{ data = dispatch_source_get_data(s); dispatch_semaphore_signal(gone); }); dispatch_resume(s);
  CHECK(dispatch_semaphore_wait(gone, dispatch_time(DISPATCH_TIME_NOW, 150000000)) != 0);
  close(out); CHECK(dispatch_semaphore_wait(gone, dispatch_time(DISPATCH_TIME_NOW, 5000000000)) == 0 && data & DISPATCH_PROC_EXIT);
  int status = 0; CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 7); dispatch_source_cancel(s);
  // Not a child: the parent, which stays. And one that is gone.
  int queue = kqueue(); struct kevent e, told; EV_SET(&e, getppid(), EVFILT_PROC, EV_ADD, NOTE_EXIT, 0, nullptr); struct timespec soon = {0, 50000000}; CHECK(kevent(queue, &e, 1, &told, 1, &soon) == 0);
  EV_SET(&e, child, EVFILT_PROC, EV_ADD, NOTE_EXIT, 0, nullptr); CHECK(kevent(queue, &e, 1, nullptr, 0, nullptr) == -1 && errno == ESRCH); close(queue);
}

int main(int argc, char **argv) {
  if (argc > 1) { dispatch_queue_t q = dispatch_queue_create("test.deadlock", nullptr); dispatch_sync(q, ^{ dispatch_sync(q, ^{}); }); return 0; }
  static dispatch_once_t once; __block int first = 0;
  for (int i = 0; i < 3; i++) dispatch_once(&once, ^{ first++; });
  CHECK(first == 1);
  queues(); memory(); sources(); data(); messages(); swift();
  dispatch_async(dispatch_get_global_queue(0, 0), ^{
    dispatch_sync(dispatch_get_main_queue(), ^{ CHECK(pthread_main_np()); });
    dispatch_async(dispatch_get_main_queue(), ^{ std::printf("dispatch: %d checks, %d failures\n", checks, failures); std::exit(failures != 0); });
  });
  dispatch_main();
}
