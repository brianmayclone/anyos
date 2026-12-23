// Start, operate and close Android apps in the guest, several at a time.
//   drive JOBS TREE LAUNCHER DATA APK...
// Prints one line for each app: what it showed, how it reacted, how it ended.
#define _GNU_SOURCE
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { W = 420, H = 800, WIDE = 900, LOW = 600 };
static int sock = -1, logs = -1, width, height, frames;
static uint32_t* pixels;
static char text[1 << 20];
static size_t used;

static long now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static void event(int type, int a, int b, int c) {
  int32_t e[8] = {type, a, b, c};
  send(sock, e, sizeof e, MSG_NOSIGNAL);
}
static int all(void* p, size_t n) {
  for (ssize_t got; n; p = (char*)p + got, n -= got)
    if ((got = recv(sock, p, n, 0)) <= 0) return 0;
  return 1;
}

static int message(void) {
  uint32_t head[2];
  char control[CMSG_SPACE(sizeof(int))];
  struct iovec io = {head, sizeof head};
  struct msghdr m = {.msg_iov = &io, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control};
  ssize_t n = recvmsg(sock, &m, 0);
  if (n <= 0 || !all((char*)head + n, sizeof head - n)) return 0;
  struct cmsghdr* c = CMSG_FIRSTHDR(&m);
  if (head[0] == 11) {
    uint32_t size[2];
    int fd;
    if (!c || c->cmsg_type != SCM_RIGHTS || !all(size, sizeof size)) return 0;
    memcpy(&fd, CMSG_DATA(c), sizeof fd);
    if (pixels) munmap(pixels, (size_t)width * height * 4);
    width = size[0], height = size[1];
    pixels = mmap(NULL, (size_t)width * height * 4, PROT_READ, MAP_SHARED, fd, 0);
    close(fd);
    return pixels != MAP_FAILED;
  }
  static char data[65536];
  for (uint32_t left = head[1]; left;) {
    uint32_t part = left < sizeof data ? left : sizeof data;
    if (!all(data, part)) return 0;
    left -= part;
  }
  if (head[0] == 1) {
    frames++;
    event(100, 0, 0, 0);
  }
  return 1;
}

// Handle messages and collect the log for some time, or up to a frame count.
static int pump(int ms, int until) {
  for (long end = now() + ms, left; (left = end - now()) > 0;) {
    if (until && frames >= until) return 1;
    struct pollfd p[] = {{sock, POLLIN}, {logs, POLLIN}};
    if (poll(p, 2, left) < 0) return 0;
    if (p[1].revents) {
      char spare[4096];
      int full = used + 4096 > sizeof text;
      ssize_t n = read(logs, full ? spare : text + used, 4096);
      if (n <= 0) return 0;
      if (!full) used += n;
    }
    if (p[0].revents && !message()) {
      sock = -1;
      return 0;
    }
  }
  return 1;
}

static int colors(uint32_t* sum) {
  uint32_t seen[64], n = 0;
  *sum = 0;
  if (!pixels) return 0;
  for (long i = 0; i < (long)width * height; i++) {
    *sum = *sum * 31 + pixels[i];
    uint32_t k = 0;
    while (k < n && seen[k] != pixels[i]) k++;
    if (k == n && n < 64) seen[n++] = pixels[i];
  }
  return n;
}

// The first error in the log, on one line.
static void reason(char* out, size_t size) {
  static const char* const marks[] = {"AXE_START_FAILED", "AXE_CRASH", "Abort message", "AXE_BUSY", "axe: ", " F "};
  *out = 0;
  text[used] = 0;
  for (unsigned i = 0; i < sizeof marks / sizeof *marks && !*out; i++) {
    char* at = strstr(text, marks[i]);
    if (!at) continue;
    char* cause = i == 0 ? strstr(at, "Caused by") : NULL;
    for (char* next; cause && (next = strstr(cause + 1, "Caused by"));) cause = next;
    snprintf(out, size, "%s", cause ? cause : at);
  }
  int lines = 0;
  for (char* c = out; *c; c++)
    if (*c == '\n' || *c == '\t') {
      if (*c == '\n' && ++lines == 3) *c = 0;
      else *c = ' ';
      if (!*c) break;
    }
}

static void one(char** argv, const char* apk, int slot) {
  char name[128], path[108], data[256], error[400];
  const char* base = strrchr(apk, '/') + 1;
  snprintf(name, sizeof name, "%.*s", (int)strlen(base) - 4, base);
  snprintf(path, sizeof path, "/tmp/axe-drive-%d", slot);
  snprintf(data, sizeof data, "%s/%s", argv[4], name);
  struct sockaddr_un at = {.sun_family = AF_UNIX};
  strcpy(at.sun_path, path);
  unlink(path);
  int listener = socket(AF_UNIX, SOCK_STREAM, 0), pipes[2];
  if (bind(listener, (void*)&at, sizeof at) || listen(listener, 1) || pipe(pipes)) {
    printf("AXE_APP %s setup failed: %s\n", name, strerror(errno));
    return;
  }
  long start = now();
  pid_t child = fork();
  if (!child) {
    dup2(pipes[1], 1);
    dup2(pipes[1], 2);
    close(pipes[0]);
    close(pipes[1]);
    close(listener);
    execl(argv[3], argv[3], argv[2], data, apk, path, "420", "800", "160", "AXE_WATCH=1", NULL);
    _exit(127);
  }
  close(pipes[1]);
  logs = pipes[0];
  struct pollfd p = {listener, POLLIN};
  int shown = 0, reacted = 0, resized = 0, alive = 0, status = -1;
  long first = -1;
  if (poll(&p, 1, 8000) == 1 && (sock = accept(listener, NULL, NULL)) >= 0) {
    uint32_t before, after;
    if (pump(15000, 1)) first = now() - start;
    if (frames && pump(8000, 2)) pump(2500, 0);
    shown = colors(&before) > 8;
    static const int taps[][2] = {{210, 760}, {210, 400}, {380, 30}, {210, 250}, {60, 760}};
    for (int i = 0; i < 5 && sock >= 0 && shown; i++) {
      event(1, 0, taps[i][0], taps[i][1]);
      pump(60, 0);
      event(1, 1, taps[i][0], taps[i][1]);
      pump(500, 0);
    }
    for (int c = 'a'; c <= 'c' && sock >= 0; c++) event(8, c, 0, 0);
    if (sock >= 0) pump(500, 0);
    colors(&after);
    reacted = shown && before != after;
    if (sock >= 0) {
      event(3, WIDE, LOW, 0);
      pump(2000, 0);
      resized = width == WIDE && height == LOW;
    }
    alive = sock >= 0;
    if (alive) {
      event(4, 0, 0, 0);
      pump(6000, 0);
    }
  }
  if (sock >= 0) close(sock);
  for (int i = 0; i < 100 && waitpid(child, &status, WNOHANG) == 0; i++) {
    struct pollfd l = {logs, POLLIN};
    if (used + 4096 < sizeof text && poll(&l, 1, 20) > 0) {
      ssize_t n = read(logs, text + used, 4096);
      if (n > 0) used += n;
    } else usleep(20000);
    if (i == 99) {
      kill(child, SIGKILL);
      waitpid(child, &status, 0);
      status = -2;
    }
  }
  unlink(path);
  reason(error, sizeof error);
  printf("AXE_APP %s first=%ld frames=%d shown=%d reacted=%d resized=%d alive=%d status=%#x %s\n", name, first, frames,
         shown, reacted, resized, alive, status, shown && alive ? "" : error);
}

int main(int argc, char** argv) {
  if (argc < 6) return 64;
  int jobs = atoi(argv[1]), next = 5, running = 0;
  long start = now();
  setvbuf(stdout, NULL, _IOLBF, 0);
  while (next < argc || running) {
    if (next < argc && running < jobs) {
      pid_t p = fork();
      if (!p) {
        one(argv, argv[next], next);
        return 0;
      }
      if (p < 0) return 71;
      running++;
      next++;
    } else {
      wait(NULL);
      running--;
    }
  }
  printf("AXE_DRIVE_DONE %d apps %ld ms\n", argc - 5, now() - start);
}
