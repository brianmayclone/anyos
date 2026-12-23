// Objects of libdispatch. All of them are Objective-C objects as well.
#pragma once
#define DISPATCH_PLAIN
#include <dispatch/dispatch.h>
#include <Block_private.h>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <objc/runtime.h>
#include <pthread.h>
#include <string>
#include <vector>

extern "C" {
id objc_retain(id); void objc_release(id); void *objc_autoreleasePoolPush(void); void objc_autoreleasePoolPop(void *);
uint64_t mach_absolute_time(void);
}
// Part of the library: set up before any constructor and never destroyed.
#define PERMANENT [[clang::no_destroy]] constinit

namespace dispatch {
// Constant initialization: constructors of other libraries may use queues.
struct Lock {
  pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
  void lock() { pthread_mutex_lock(&mutex); }
  void unlock() { pthread_mutex_unlock(&mutex); }
};
using Guard = std::unique_lock<Lock>;
struct Signal {
  pthread_cond_t condition = PTHREAD_COND_INITIALIZER;
  void one() { pthread_cond_signal(&condition); }
  void all() { pthread_cond_broadcast(&condition); }
  void wait(Lock &l) { pthread_cond_wait(&condition, &l.mutex); }
  // Returns false when the time is over.
  bool wait(Lock &l, dispatch_time_t until);
};
int64_t left_until(dispatch_time_t);  // nanoseconds

enum Kind { QUEUE, SOURCE, GROUP, SEMAPHORE, DATA, IO, ATTRIBUTE };
struct Base {
  uintptr_t isa = 0; Kind kind = QUEUE; void (*destroy)(void *) = nullptr; void *context = nullptr; dispatch_function_t finalizer = nullptr; dispatch_queue_s *target = nullptr;
};
inline id object(void *o) { return (id)o; }
template <class T> T *retain(T *o) { return (T *)objc_retain(object(o)); }
inline void release(void *o) { objc_release(object(o)); }
struct Release { void operator()(void *o) const { release(o); } };
template <class T> using Kept = std::unique_ptr<T, Release>;
template <class T> Kept<T> keep(T *o) { return Kept<T>(retain(o)); }

template <class T> T *make(const char *cls, Kind kind) {
  auto o = (T *)class_createInstance(objc_getClass(cls), sizeof(T) - 8);
  uintptr_t isa = o->isa;
  new (o) T();
  o->isa = isa; o->kind = kind; o->destroy = [](void *o) { ((T *)o)->~T(); };
  return o;
}
[[noreturn]] void misuse(const char *);

// Waits in the thread of the caller for its turn in a queue, or for the end.
struct Turn {
  Lock lock; Signal signal; bool ready = false;
  void set() { Guard g(lock); ready = true; signal.one(); }
  void wait() { Guard g(lock); while (!ready) signal.wait(lock); }
};
struct Item {
  dispatch_function_t function; void *context; bool barrier = false; dispatch_group_s *group = nullptr;
  Turn *here = nullptr;  // runs in the thread that waits
  Turn *done = nullptr;  // somebody waits for the end
};
inline void call_block(void *b) { ((Block_layout *)b)->invoke(b); }
inline void call_and_release_block(void *b) { call_block(b); _Block_release(b); }
void enqueue(dispatch_queue_s *, Item);
// Runs a function in the thread that waits for timers and descriptors.
struct TimerKey { uint64_t time, number; auto operator<=>(const TimerKey &) const = default; };
TimerKey add_timer(uint64_t monotonic, std::function<void()>);
void remove_timer(TimerKey);
void check_pool_later();
bool help_pool();
}  // namespace dispatch

struct dispatch_queue_s : dispatch::Base {
  dispatch::Lock lock; std::deque<dispatch::Item> *items = nullptr;
  bool serial = true, root = false, main = false, exclusive = false, inactive = false;
  int qos = QOS_CLASS_DEFAULT, running = 0, suspended = 0;
  const char *label = "";
  struct Specific { void *value; dispatch_function_t destructor; };
  std::map<const void *, Specific> *specific = nullptr;
  ~dispatch_queue_s();
};
struct dispatch_queue_attr_s : dispatch::Base { bool concurrent = false, inactive = false; int qos = 0; };
struct dispatch_group_s : dispatch::Base {
  dispatch::Lock lock; dispatch::Signal empty; long count = 0; uint64_t generation = 0;
  std::vector<std::pair<dispatch_queue_s *, dispatch::Item>> notify;
};
struct dispatch_semaphore_s : dispatch::Base { std::atomic<int32_t> value{0}; std::atomic<int32_t> waiting{0}; };
