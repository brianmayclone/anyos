#define _GNU_SOURCE
#include "partner.h"

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#define NAME "com.google.android.gms"
#define PACKAGE "/product/app/gms/gms.apk"

// The folder of the user is closed to others, and no app sees it.
static struct sockaddr_un address(const char* user) {
  struct sockaddr_un a = {.sun_family = AF_UNIX};
  if (snprintf(a.sun_path, sizeof a.sun_path, "%s/.services", user) >= (int)sizeof a.sun_path) _exit(70);
  return a;
}

int partner_exists(const char* tree) {
  char path[512];
  return snprintf(path, sizeof path, "%s" PACKAGE, tree) < (int)sizeof path && !access(path, R_OK);
}

int partner_listen(const char* user) {
  struct sockaddr_un a = address(user);
  char path[sizeof a.sun_path + 8];
  snprintf(path, sizeof path, "%s.lock", a.sun_path);
  // The launcher waits for the services, and holds the lock until then.
  int lock = open(path, O_CREAT | O_RDWR | O_CLOEXEC | O_NOFOLLOW, 0600);
  if (lock < 0 || flock(lock, LOCK_EX | LOCK_NB)) _exit(0);
  unlink(a.sun_path);
  // Whoever reads the output may go before them. For developers: create this file.
  snprintf(path, sizeof path, "%s.log", a.sun_path);
  int out = open(path, O_WRONLY | O_APPEND | O_CLOEXEC | O_NOFOLLOW);
  if (out < 0) out = open("/dev/null", O_WRONLY | O_CLOEXEC);
  if (out >= 0) {
    dup2(out, 1);
    dup2(out, 2);
    close(out);
  }
  int fd = socket(AF_UNIX, SOCK_STREAM, 0);
  if (fd < 0 || bind(fd, (void*)&a, sizeof a) || chmod(a.sun_path, 0600) || listen(fd, 16)) {
    fprintf(stderr, "axe: services: %s\n", strerror(errno));
    _exit(70);
  }
  return fd;
}

static int pass(int to, const char* text, size_t size, const int* files, int count) {
  _Alignas(struct cmsghdr) char control[CMSG_SPACE(sizeof(int) * 2)] = {0};
  struct iovec part = {(void*)text, size};
  struct msghdr h = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = control, .msg_controllen = CMSG_SPACE(sizeof(int) * count)};
  struct cmsghdr* c = CMSG_FIRSTHDR(&h);
  c->cmsg_level = SOL_SOCKET;
  c->cmsg_type = SCM_RIGHTS;
  c->cmsg_len = CMSG_LEN(sizeof(int) * count);
  memcpy(CMSG_DATA(c), files, sizeof(int) * count);
  return sendmsg(to, &h, MSG_NOSIGNAL) == (ssize_t)size;
}

// The window of the app listens for requests of its launcher.
static int tell(const char* window, char what) {
  struct sockaddr_un a = {.sun_family = AF_UNIX};
  int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
  if (fd < 0 || strlen(window) >= sizeof a.sun_path) return 0;
  strcpy(a.sun_path, window);
  int done = !connect(fd, (void*)&a, sizeof a) && send(fd, &what, 1, MSG_NOSIGNAL) == 1;
  if (!done) fprintf(stderr, "axe: %s: %s\n", window, strerror(errno));
  close(fd);
  return done;
}

// The services outlive the app that needed them first. What an app's launcher
// starts would end with it, so the window does it. It listens for this.
static void start(const char* user, char** argv) {
  if (strcmp(argv[4], "-")) {
    tell(argv[4], 'S');
    return;
  }
  pid_t child = fork();
  if (child < 0) return;
  if (child) {
    while (waitpid(child, NULL, 0) < 0 && errno == EINTR) {}
    return;
  }
  setsid();
  if (fork()) _exit(0);
  for (int fd = 3; fd < 256; fd++) close(fd);
  char program[512], data[512], apk[512];
  snprintf(program, sizeof program, "%s/../enter", argv[1]);
  snprintf(data, sizeof data, "%s/" NAME, user);
  snprintf(apk, sizeof apk, "%s" PACKAGE, argv[1]);
  char* args[32] = {program, argv[1], data, apk, "-", "420", "800", "160", "+SERVICES=1"};
  int n = 9;
  // What holds for the system, but nothing about the app or its documents.
  static const char* const shared[] = {"+NETWORK=", "+WIFI=", "+LOCALE=", "+TIMEZONE="};
  for (char** a = argv + 8; *a && n < 31; a++)
    for (unsigned i = 0; i < sizeof shared / sizeof *shared; i++)
      if (!strncmp(*a, shared[i], strlen(shared[i])) && n < 31) args[n++] = *a;
  args[n] = NULL;
  execv(program, args);
  fprintf(stderr, "axe: %s: %s\n", program, strerror(errno));
  _exit(70);
}

static int reach(const char* user, char** argv) {
  struct sockaddr_un a = address(user);
  for (int i = 0; i < 100; i++) {
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return -1;
    if (!connect(fd, (void*)&a, sizeof a)) return fd;
    close(fd);
    if (i % 50 == 0) start(user, argv);  // Again if the last ones were just ending.
    usleep(20000);
  }
  return -1;
}

void partner_serve(int app, const char* user, const char* apk, char** argv) {
  const char* name = strrchr(argv[2], '/') + 1;
  int left = 16;  // An app needs one. More follow only if the services ended.
  char ask;
  for (ssize_t n; (n = recv(app, &ask, 1, 0)) != 0;) {
    if (n < 0) {
      if (errno == EINTR) continue;
      return;
    }
    if (ask == 'W') {  // The services have something to show. Only the desktop opens windows.
      send(app, strcmp(argv[4], "-") && tell(argv[4], 'W') ? "+" : "-", 1, MSG_NOSIGNAL);
      continue;
    }
    int ends[2] = {-1, -1}, to = left-- > 0 ? reach(user, argv) : -1, package = open(apk, O_RDONLY | O_CLOEXEC);
    int done = to >= 0 && package >= 0 && !socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, ends) &&
               pass(to, name, strlen(name), (int[]){ends[0], package}, 2) && pass(app, "+", 1, &ends[1], 1);
    if (!done) send(app, "-", 1, MSG_NOSIGNAL);
    if (to >= 0) close(to);
    if (package >= 0) close(package);
    if (ends[0] >= 0) { close(ends[0]); close(ends[1]); }
  }
}

int partner_show(int window, const char* user, char** argv) {
  char text[64], end;
  int ends[2], to = reach(user, argv);
  // No package has a name like this.
  int size = snprintf(text, sizeof text, "!%sx%sx%s", argv[5], argv[6], argv[7]);
  if (to < 0 || size >= (int)sizeof text || socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, ends)) return 70;
  int done = pass(to, text, size, (int[]){window, ends[0]}, 2);
  close(to);
  close(window);
  close(ends[0]);
  while (done && recv(ends[1], &end, 1, 0) < 0 && errno == EINTR) {}
  return done ? 0 : 70;
}
