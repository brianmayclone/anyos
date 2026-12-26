// Waiting for data of a TCP connection: every way to wait must notice it, soon
// and without keeping the processor busy. cc -O2 -static linux_wake.c
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define CHECK(x) do { if (!(x)) { printf("WAKE failed at line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static double used(void) {
  struct rusage u; getrusage(RUSAGE_SELF, &u);
  return (u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1e3 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1e3;
}
enum { READ, POLL, SELECT, EPOLL, EDGE, WAYS };
static const char* const names[] = {"read", "poll", "select", "epoll", "epoll, edges"};
static int queue[WAYS];

// 1 if there is something to read or the end, 0 after the time.
static int ready(int way, int fd, int ms) {
  if (way == POLL) { struct pollfd p = {fd, POLLIN}; return poll(&p, 1, ms); }
  if (way == SELECT) {
    fd_set set; FD_ZERO(&set); FD_SET(fd, &set);
    struct timeval t = {ms / 1000, ms % 1000 * 1000}; return select(fd + 1, &set, 0, 0, &t);
  }
  struct epoll_event e; return epoll_wait(queue[way], &e, 1, ms);
}

int main(void) {
  const int door = socket(AF_INET, SOCK_STREAM, 0);
  struct sockaddr_in a = {AF_INET, 0, {htonl(INADDR_LOOPBACK)}}; socklen_t n = sizeof a;
  CHECK(!bind(door, (void*)&a, n) && !listen(door, 1) && !getsockname(door, (void*)&a, &n));
  if (!fork()) {  // answers with the same byte, 'q' ends it, 's' answers late
    const int fd = accept(door, 0, 0); char c;
    while (read(fd, &c, 1) == 1 && c != 'q') { if (c == 's') usleep(300000); if (write(fd, &c, 1) != 1) break; }
    _exit(0);
  }
  const int fd = socket(AF_INET, SOCK_STREAM, 0); CHECK(!connect(fd, (void*)&a, sizeof a));
  for (int w = EPOLL; w < WAYS; w++) {
    queue[w] = epoll_create1(0); struct epoll_event e = {EPOLLIN | (w == EDGE ? EPOLLET : 0)};
    CHECK(!epoll_ctl(queue[w], EPOLL_CTL_ADD, fd, &e));
  }
  char c;
  for (int w = 0; w < WAYS; w++) {
    const double start = now();
    for (int i = 0; i < 1000; i++) {
      c = i % 50 + 1; CHECK(write(fd, &c, 1) == 1);
      if (w != READ) CHECK(ready(w, fd, 5000) == 1);
      CHECK(read(fd, &c, 1) == 1 && c == i % 50 + 1);
    }
    printf("WAKE %-12s: %.3f ms for a question and its answer\n", names[w], (now() - start) / 1000);
    if (w == READ) continue;
    if (w == EDGE) ready(w, fd, 0);
    double t = now(); CHECK(ready(w, fd, 50) == 0); CHECK(now() - t >= 49);
    c = 's'; t = now(); CHECK(write(fd, &c, 1) == 1); CHECK(ready(w, fd, 5000) == 1);
    CHECK(now() - t >= 290); CHECK(read(fd, &c, 1) == 1);
  }
  // Data that nobody fetches is no new edge, and must not keep us busy.
  ready(EDGE, fd, 0); c = 1; CHECK(write(fd, &c, 1) == 1); CHECK(ready(EDGE, fd, 5000) == 1);
  double t = now(), busy = used(); CHECK(ready(EDGE, fd, 500) == 0); busy = used() - busy;
  CHECK(now() - t >= 499); printf("WAKE unread data: %.0f of 500 ms busy\n", busy); CHECK(busy < 250);
  CHECK(read(fd, &c, 1) == 1);
  // The end of the connection
  c = 'q'; CHECK(write(fd, &c, 1) == 1); t = now();
  for (int w = POLL; w < WAYS; w++) CHECK(ready(w, fd, 5000) == 1);
  CHECK(read(fd, &c, 1) == 0 && now() - t < 4000); CHECK(wait(0) > 0);
  puts("WAKE_OK");
}
