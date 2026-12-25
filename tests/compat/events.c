#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/file.h>
#include <sys/eventfd.h>
#include <sys/socket.h>
#include <sys/select.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test)                                                            \
  do {                                                                         \
    if (!(test)) {                                                             \
      fprintf(stderr, "event test failed at line %d, errno %d\n", __LINE__,    \
              errno);                                                          \
      return 1;                                                                \
    }                                                                          \
  } while (0)

static volatile sig_atomic_t child_signal;
static void on_child(int sig) { child_signal = sig; }

// rustc's jobserver helper sleeps on an empty pipe. Its owner sends SIGUSR1
// to cancel the read and then joins the thread during codegen shutdown.
static int jobs[2];
static volatile sig_atomic_t read_ended;
static void *jobserver_read(void *arg) {
  char token;
  ssize_t n = read(jobs[0], &token, 1);
  int interrupted = n < 0 && errno == EINTR;
  read_ended = 1;
  return (void *)(uintptr_t)interrupted;
}

// The creator exits before the worker. A process-wide thread pool can
// then join the worker from a different thread (as LLD does).
static pthread_t nested;
static int resume_pipe[2];
static void *nested_worker(void *arg) {
  char c;
  return (void *)(uintptr_t)(read(resume_pipe[0], &c, 1) == 1 && c == 'x');
}

static void *pool_init(void *arg) {
  return (void *)(uintptr_t)pthread_create(&nested, NULL, nested_worker, NULL);
}

static int thread_pool(void) {
  pthread_t creator;
  void *status;
  CHECK(pipe(resume_pipe) == 0);
  CHECK(pthread_create(&creator, NULL, pool_init, NULL) == 0);
  CHECK(pthread_join(creator, &status) == 0 && status == NULL);
  CHECK(write(resume_pipe[1], "x", 1) == 1);
  CHECK(pthread_join(nested, &status) == 0 && (uintptr_t)status == 1);
  CHECK(close(resume_pipe[0]) == 0 && close(resume_pipe[1]) == 0);
  return 0;
}

static int file_locks(void) {
  const char *path = "/tmp/lxe-build.lock";
  int a = open(path, O_CREAT | O_RDWR, 0600);
  int b = open(path, O_RDWR);
  CHECK(a >= 0 && b >= 0);
  CHECK(flock(a, LOCK_SH) == 0 && flock(b, LOCK_SH | LOCK_NB) == 0);
  CHECK(flock(b, LOCK_EX | LOCK_NB) < 0 && errno == EWOULDBLOCK);
  CHECK(flock(a, LOCK_EX | LOCK_NB) == 0);
  int alias = dup(a);
  CHECK(alias >= 0 && close(a) == 0);
  CHECK(flock(b, LOCK_SH | LOCK_NB) < 0 && errno == EWOULDBLOCK);
  int child = fork();
  CHECK(child >= 0);
  if (!child) {
    close(alias);
    if (flock(b, LOCK_EX | LOCK_NB) == 0 || errno != EWOULDBLOCK)
      _exit(1);
    _exit(flock(b, LOCK_EX) != 0);
  }
  usleep(100000);
  CHECK(close(alias) == 0);
  int status = 0;
  CHECK(waitpid(child, &status, 0) == child && status == 0);
  CHECK(flock(b, LOCK_UN) == 0 && close(b) == 0);
  unlink(path);
  return 0;
}

int main(void) {
  CHECK(file_locks() == 0);
  CHECK(thread_pool() == 0);
  char exe[128];
  ssize_t n = readlink("/proc/self/exe", exe, sizeof(exe));
  CHECK(n == 11 && memcmp(exe, "/opt/events", 11) == 0);
  int ep = epoll_create1(EPOLL_CLOEXEC);
  int fd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
  CHECK(ep >= 0 && fd >= 0);
  int other = dup(fd);
  CHECK(other >= 0);
  struct epoll_event config = {.events = EPOLLIN | EPOLLET,
                               .data.u64 = 0xabcdef0123456789ULL},
                     ev;
  CHECK(epoll_ctl(ep, EPOLL_CTL_ADD, fd, &config) == 0);
  eventfd_t value;
  CHECK(eventfd_read(fd, &value) == -1 && errno == EAGAIN);
  for (unsigned i = 1; i <= 3; i++) {
    CHECK(eventfd_write(other, i) == 0);
    sigset_t empty;
    sigemptyset(&empty);
    struct pollfd pollfd = {.fd = fd, .events = POLLIN};
    struct timespec timeout = {.tv_nsec = 1000000};
    CHECK(ppoll(&pollfd, 1, &timeout, &empty) == 1 && pollfd.revents == POLLIN);
    CHECK(epoll_wait(ep, &ev, 1, 100) == 1 && ev.data.u64 == config.data.u64 &&
          ev.events == EPOLLIN);
    CHECK(epoll_wait(ep, &ev, 1, 0) == 0);
    CHECK(eventfd_read(fd, &value) == 0 && value == i);
  }
  CHECK(close(other) == 0);
  config.events = EPOLLIN | EPOLLONESHOT;
  CHECK(epoll_ctl(ep, EPOLL_CTL_MOD, fd, &config) == 0);
  CHECK(eventfd_write(fd, 2) == 0);
  CHECK(epoll_wait(ep, &ev, 1, 100) == 1);
  CHECK(epoll_wait(ep, &ev, 1, 0) == 0);
  CHECK(epoll_ctl(ep, EPOLL_CTL_DEL, fd, NULL) == 0);
  CHECK(close(fd) == 0 && close(ep) == 0);

  // Build tools block SIGCHLD around fork, then unblock it only in ppoll.
  struct sigaction action = {.sa_handler = on_child};
  sigset_t mask, empty, pending;
  sigemptyset(&mask);
  sigaddset(&mask, SIGCHLD);
  sigemptyset(&empty);
  CHECK(sigaction(SIGCHLD, &action, NULL) == 0);
  CHECK(sigprocmask(SIG_BLOCK, &mask, NULL) == 0);
  pid_t child = fork();
  CHECK(child >= 0);
  if (!child)
    _exit(17);
  for (int i = 0; i < 200; ++i) {
    CHECK(sigpending(&pending) == 0);
    if (sigismember(&pending, SIGCHLD))
      break;
    usleep(10000);
  }
  CHECK(!child_signal && sigismember(&pending, SIGCHLD) == 1);
  struct timespec deadline = {.tv_sec = 2};
  CHECK(ppoll(NULL, 0, &deadline, &empty) == -1 && errno == EINTR);
  CHECK(child_signal == SIGCHLD);
  CHECK(sigprocmask(SIG_SETMASK, NULL, &pending) == 0);
  CHECK(sigismember(&pending, SIGCHLD) == 1);
  int status;
  CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) &&
        WEXITSTATUS(status) == 17);
  CHECK(sigprocmask(SIG_UNBLOCK, &mask, NULL) == 0);

  // pselect must leave the caller's fd_set unchanged on EINTR. CMake
  // reuses it to read the self-pipe notification after a SIGCHLD.
  int notify[2];
  CHECK(pipe(notify) == 0);
  fd_set readers;
  FD_ZERO(&readers);
  FD_SET(notify[0], &readers);
  CHECK(sigprocmask(SIG_BLOCK, &mask, NULL) == 0);
  CHECK(raise(SIGCHLD) == 0);
  CHECK(pselect(notify[0] + 1, &readers, NULL, NULL, &deadline, &empty) == -1 &&
        errno == EINTR && FD_ISSET(notify[0], &readers));
  CHECK(write(notify[1], "n", 1) == 1);
  CHECK(pselect(notify[0] + 1, &readers, NULL, NULL, &deadline, &empty) == 1 &&
        FD_ISSET(notify[0], &readers));
  CHECK(sigprocmask(SIG_UNBLOCK, &mask, NULL) == 0);
  CHECK(close(notify[0]) == 0 && close(notify[1]) == 0);

  // Rust's fork/exec error channel depends on AF_UNIX + SOCK_SEQPACKET.
  int pair[2];
  char buf[16];
  CHECK(socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC | SOCK_NONBLOCK, 0,
                   pair) == 0);
  CHECK(fcntl(pair[0], F_GETFD) & FD_CLOEXEC);
  CHECK(read(pair[1], buf, sizeof(buf)) == -1 && errno == EAGAIN);
  CHECK(write(pair[0], "abc", 3) == 3 && write(pair[0], "xyz", 3) == 3);
  CHECK(read(pair[1], buf, 1) == 1 && buf[0] == 'a');
  CHECK(read(pair[1], buf, sizeof(buf)) == 3 && !memcmp(buf, "xyz", 3));
  CHECK(close(pair[0]) == 0 && read(pair[1], buf, sizeof(buf)) == 0);
  CHECK(close(pair[1]) == 0);
  CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
  CHECK(write(pair[1], "abc", 3) == 3 && write(pair[1], "xyz", 3) == 3);
  CHECK(read(pair[0], buf, sizeof(buf)) == 6 && !memcmp(buf, "abcxyz", 6));
  CHECK(close(pair[0]) == 0 && close(pair[1]) == 0);
  CHECK(sigaction(SIGUSR1, &action, NULL) == 0);
  CHECK(pipe(jobs) == 0);
  pthread_t helper;
  void *cancelled;
  child_signal = 0;
  CHECK(pthread_create(&helper, NULL, jobserver_read, NULL) == 0);
  // A signal can come before the helper waits in read, so go on until then.
  for (int i = 0; i < 20 && !read_ended; ++i) {
    usleep(10000);
    CHECK(pthread_kill(helper, SIGUSR1) == 0);
  }
  // Release even a broken waiter so this test reports a useful failure.
  CHECK(write(jobs[1], "x", 1) == 1);
  CHECK(pthread_join(helper, &cancelled) == 0);
  CHECK((uintptr_t)cancelled == 1 && child_signal == SIGUSR1);
  CHECK(read(jobs[0], buf, 1) == 1 && buf[0] == 'x');
  CHECK(close(jobs[0]) == 0 && close(jobs[1]) == 0);
  puts("EVENTS_OK");
}
