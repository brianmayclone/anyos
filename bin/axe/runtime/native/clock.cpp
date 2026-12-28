#include "services.h"

#include <errno.h>
#include <fcntl.h>
#include <stddef.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

#include <new>

// Frame clock. Android receives display events through a descriptor that
// SurfaceFlinger writes to. Here a timer descriptor takes that place. Android's
// libraries inline parts of the channel, so a genuine object holds the timer.
struct timeline { int64_t id, deadline, present; };
struct vsync_data { int64_t interval; uint32_t preferred, length; timeline lines[7]; };
struct tube { void *table; int send, receive; };
struct receiver { void *connection; tube *channel; uint64_t error; };
struct dispatcher { void *table, *looper; receiver input; bool waiting; };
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
extern "C" void string8_init(void *) __asm__("_ZN7android7String8C1Ev");
struct status {  // binder::Status, see returned.h.
  int exception = 0, code = 0;
  void *message;
  status() { string8_init(&message); }
  status(const status &) = delete;
  ~status() {}
};
static_assert(returned_by_address<status>);
static status connection_request(connection *c) {
  arm(c->channel);
  return {};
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
