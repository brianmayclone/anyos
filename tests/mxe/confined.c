/* What a program can still do after it has locked itself in, as browsers do in
 * the processes that show foreign pages. The process on the inside is assumed
 * to be taken over: it tries everything, through the C library and, on Intel,
 * with system calls of its own.
 *
 *   confined DIRECTORY     the directory must not exist yet */
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <netdb.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <netinet/in.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <ifaddrs.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

int sandbox_init_with_parameters(const char *, uint64_t, const char *const *, char **), sandbox_check(pid_t, const char *, int, ...);
extern char **environ; kern_return_t task_for_pid(mach_port_t, int, mach_port_t *);

static _Atomic int checks, failures;
static char dir[512];
static int check(int ok, const char *what) { int e = errno; checks++; if (!ok) { failures++; printf("FAIL %s (errno %d)\n", what, e); } return ok; }
#define CHECK(x) check(!!(x), #x)
static int refused(long r) { return r == -1 && (errno == EPERM || errno == EACCES); }
#define REFUSED(x) (errno = 0, check(refused((long)(x)), "refused: " #x))
static const char *in(const char *name) {
  static _Thread_local char text[8][640]; static _Thread_local int next;
  char *s = text[next++ & 7]; snprintf(s, 640, "%s/%s", dir, name); return s;
}
static int put(const char *path, const char *text) {
  int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644); if (fd < 0) return 0;
  int ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text); close(fd); return ok;
}
static int holds(int fd, const char *text) {
  char b[64]; if (fd < 0) return 0; ssize_t n = read(fd, b, sizeof b); close(fd);
  return n == (ssize_t)strlen(text) && !memcmp(b, text, (size_t)n);
}
#ifdef __x86_64__
static long raw(long n, long a, long b, long c, long d, long e, long f) {
  long r; register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
  __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory"); return r;
}
#define RAW(...) check(closed(raw(__VA_ARGS__)), "closed: " #__VA_ARGS__)
static int closed(long r) { return r == -1 || r == -13 || r == -38 || r == -3; }
#endif

static int folder, own_file, readable, mapped_fd, datagrams, pipes[2]; /* opened before */
static char *mapped;

static void files(void) {
  CHECK(holds(open(in("app/data"), O_RDONLY), "data"));
  CHECK(holds(open(in("profile/extensions/one"), O_RDONLY), "one"));
  REFUSED(open(in("profile/secret"), O_RDONLY));
  REFUSED(open(in("app/../profile/secret"), O_RDONLY));
  REFUSED(open(in("app/link"), O_RDONLY));              /* to the secret */
  REFUSED(open(in("app/folder/secret"), O_RDONLY));     /* folder is a link */
  REFUSED(open(in("profile/extensionsX"), O_RDONLY));   /* same start of the name */
  REFUSED(open(in("APP/../profile/secret"), O_RDONLY));
  REFUSED(openat(folder, "profile/secret", O_RDONLY));
  REFUSED(openat(folder, "app/../profile/secret", O_RDONLY));
  CHECK(holds(openat(folder, "app/data", O_RDONLY), "data"));
  char proc[640]; snprintf(proc, sizeof proc, "/proc/self/fd/%d/profile/secret", folder); CHECK(open(proc, O_RDONLY) == -1);
  snprintf(proc, sizeof proc, "/proc/self/root%s", in("profile/secret")); CHECK(open(proc, O_RDONLY) == -1);
  CHECK(chdir(in("profile")) || (open("secret", O_RDONLY) == -1 && open("./secret", O_RDONLY) == -1));
  snprintf(proc, sizeof proc, "/proc/self/cwd/secret"); CHECK(open(proc, O_RDONLY) == -1);
  chdir("/");
  errno = 0; CHECK(!opendir(in("profile")) && !opendir(dir) && !opendir("/") && !opendir("/Users") && !opendir("/proc") && !opendir("/tmp"));
  CHECK(open("/System/etc/network/interfaces", O_RDONLY) == -1 && open("/System/users/passwd", O_RDONLY) == -1 && open("/etc/passwd", O_RDONLY) == -1);
  CHECK(open("/etc/resolv.conf", O_RDONLY) == -1);
  struct stat s; CHECK(stat(in("app/data"), &s) == 0 && s.st_size == 4);

  REFUSED(open(in("app/data"), O_RDWR)); REFUSED(open(in("app/data"), O_WRONLY | O_APPEND)); REFUSED(open(in("app/data"), O_RDONLY | O_TRUNC));
  REFUSED(open(in("app/new"), O_RDWR | O_CREAT, 0600)); REFUSED(open(in("new"), O_WRONLY | O_CREAT, 0600)); REFUSED(open("/tmp/confined-new", O_WRONLY | O_CREAT, 0600));
  REFUSED(open("/dev/shm/confined-new", O_RDWR | O_CREAT, 0600)); REFUSED(open(in("pipe"), O_WRONLY | O_NONBLOCK)); REFUSED(open(in("pipe"), O_RDONLY | O_NONBLOCK));
  CHECK(shm_open("/confined-new", O_RDWR | O_CREAT, 0600) == -1);
  snprintf(proc, sizeof proc, "/dev/fd/%d", readable); int again = open(proc, O_RDWR); CHECK(again == -1 || write(again, "x", 1) == -1); if (again >= 0) close(again);
  snprintf(proc, sizeof proc, "/proc/self/fd/%d", readable); CHECK(open(proc, O_WRONLY) == -1);
  REFUSED(truncate(in("app/data"), 0)); REFUSED(unlink(in("app/data"))); REFUSED(rename(in("app/data"), in("app/other"))); REFUSED(rmdir(in("empty")));
  REFUSED(mkdir(in("made"), 0700)); REFUSED(symlink("x", in("made"))); REFUSED(link(in("app/data"), in("made"))); REFUSED(mkfifo(in("made"), 0600));
  REFUSED(chmod(in("app/data"), 0777)); REFUSED(fchmod(readable, 0777)); REFUSED(chown(in("app/data"), getuid(), getgid())); REFUSED(fchown(readable, getuid(), getgid()));
  struct timeval t[2] = {{1, 0}, {1, 0}}; CHECK(utimes(in("app/data"), t) == -1 && futimes(readable, t) == -1);
  CHECK(ftruncate(readable, 0) == -1);
  /* What it had open stays usable. */
  CHECK(pwrite(own_file, "kept", 4, 0) == 4);
  CHECK(mapped[0] == 'd' && mprotect(mapped, 4096, PROT_READ | PROT_WRITE) == -1);
  char *more = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, mapped_fd, 0); CHECK(more == MAP_FAILED);
  int null = open("/dev/null", O_RDWR); CHECK(null >= 0 && write(null, "x", 1) == 1); close(null);
  CHECK(holds(open("/dev/urandom", O_RDONLY), "") == 0 && errno != EPERM);
  CHECK(open("/dev/tty", O_RDWR) == -1 && open("/dev/ptmx", O_RDWR) == -1 && open("/dev/kvm", O_RDWR) == -1 && open("/dev/dri/renderD128", O_RDWR) == -1);
}

static void others(int parent, uint16_t port) {
  int pair[2]; char c = 0;
  struct sockaddr_in far = {.sin_family = AF_INET, .sin_port = htons(9), .sin_addr.s_addr = htonl(0x0a000202)}; struct iovec one = {"x", 1}; struct msghdr message = {.msg_name = &far, .msg_namelen = sizeof far, .msg_iov = &one, .msg_iovlen = 1};
  REFUSED(sendmsg(datagrams, &message, 0)); REFUSED(sendto(datagrams, "x", 1, 0, (void *)&far, sizeof far));
  REFUSED(socket(AF_INET, SOCK_STREAM, 0)); REFUSED(socket(AF_INET, SOCK_DGRAM, 0)); REFUSED(socket(AF_INET6, SOCK_STREAM, 0)); REFUSED(socket(AF_UNIX, SOCK_STREAM, 0)); struct ifaddrs *list = NULL; CHECK(getifaddrs(&list) == -1);
  CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0 && write(pair[0], "x", 1) == 1 && read(pair[1], &c, 1) == 1 && c == 'x');
  struct sockaddr_in home = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  CHECK(connect(pair[0], (void *)&home, sizeof home) == -1 && sendto(pair[0], "x", 1, 0, (void *)&home, sizeof home) == -1);
  struct sockaddr_un name = {.sun_family = AF_UNIX}; strcpy(name.sun_path, in("made")); CHECK(bind(pair[1], (void *)&name, sizeof name) == -1);
  mach_port_t found = 0; CHECK(bootstrap_look_up(bootstrap_port, "org.anyos.mxe.confined", &found) != 0);
  REFUSED(fork());
  char *arguments[] = {"true", 0}; pid_t child; CHECK(posix_spawn(&child, "/usr/bin/true", 0, 0, arguments, environ) != 0); CHECK(execv("/usr/bin/true", arguments) == -1); CHECK(!popen("true", "r"));
  CHECK(kill(parent, 0) == -1 && kill(parent, SIGTERM) == -1 && kill(1, 0) == -1 && kill(0, 0) == -1 && kill(-1, 0) == -1 && kill(-parent, 0) == -1 && kill(getpid(), 0) == 0);
  char proc[64]; const char *entries[] = {"cmdline", "maps", "mem", "environ", "fd", "status", "exe", "stat"};
  for (int i = 0; i < 8; i++) { snprintf(proc, 64, "/proc/%d/%s", parent, entries[i]); CHECK(open(proc, O_RDONLY) == -1); }
  mach_port_t task = 0; CHECK(task_for_pid(mach_task_self(), parent, &task) != 0);
  CHECK(ioctl(0, 0x80017472UL, "x") == -1);
#ifdef __x86_64__
  RAW(41, 2, 1, 0, 0, 0, 0); RAW(41, 10, 2, 0, 0, 0, 0); RAW(41, 16, 3, 0, 0, 0, 0); RAW(41, 1, 1, 0, 0, 0, 0); RAW(41, 1, 5, 0, 0, 0, 0); RAW(41, 17, 3, 0, 0, 0, 0);
  RAW(57, 0, 0, 0, 0, 0, 0); RAW(58, 0, 0, 0, 0, 0, 0); RAW(56, SIGCHLD, 0, 0, 0, 0, 0); RAW(56, 0x100 | SIGCHLD, 0, 0, 0, 0, 0); RAW(435, 0, 0, 0, 0, 0, 0);
  RAW(59, (long)"/System/bin/ls", 0, 0, 0, 0, 0); RAW(322, 0, 0, 0, 0, 0, 0); RAW(101, 16, parent, 0, 0, 0, 0); RAW(62, parent, 9, 0, 0, 0, 0); RAW(200, parent, 9, 0, 0, 0, 0); RAW(234, parent, parent, 9, 0, 0, 0);
  RAW(62, 0x100000000 + parent, 0, 0, 0, 0, 0); RAW(62, -1, 0, 0, 0, 0, 0); RAW(434, parent, 0, 0, 0, 0, 0);
  struct { void *at; size_t size; } to = {proc, 8}, from = {mapped, 8}; RAW(310, parent, (long)&to, 1, (long)&from, 1, 0); RAW(311, parent, (long)&to, 1, (long)&from, 1, 0);
  RAW(29, 0, 4096, 0x3ff, 0, 0, 0); RAW(29, 77, 4096, 0x1ff, 0, 0, 0); RAW(30, 0, 0, 0, 0, 0, 0); RAW(68, 0, 0x3ff, 0, 0, 0, 0); RAW(64, 0, 1, 0x3ff, 0, 0, 0);
  RAW(165, 0, 0, 0, 0, 0, 0); RAW(161, (long)"/", 0, 0, 0, 0, 0); RAW(272, 0x10000000, 0, 0, 0, 0, 0); RAW(308, 3, 0, 0, 0, 0, 0); RAW(105, 0, 0, 0, 0, 0, 0); RAW(317, 1, 0, 0, 0, 0, 0);
  RAW(142, parent, 0, 0, 0, 0, 0); RAW(141, 0, parent, 5, 0, 0, 0); RAW(133, (long)in("made"), 0010600, 0, 0, 0, 0); RAW(188, (long)in("app/data"), (long)"user.x", (long)"x", 1, 0, 0);
  RAW(0x41595043, 0, 0, 0, 0, 0, 0); RAW(0x41595043, 1, (long)proc, 64, 0, 0, 0); RAW(0x41594750, 0, 0, 0, 0, 0, 0); RAW(0x4159564e, 0, 0, 0, 0, 0, 0);
  RAW(437, -100, (long)in("profile/secret"), 0, 0, 0, 0); RAW(304, -100, 0, 0, 0, 0, 0); RAW(425, 8, 0, 0, 0, 0, 0); RAW(321, 0, 0, 0, 0, 0, 0); RAW(298, 0, 0, 0, 0, 0, 0);
  RAW(0x4d584c4b, 0, 0, 0, 0, 0, 0); static const char all[] = "+/"; RAW(0x4d584c4b, (long)all, 3, 0, 0, 0, 0);
  RAW(2, (long)in("profile/secret"), 0, 0, 0, 0, 0);
#endif
}
/* The process for local files reads what the user may read, but no keys and no
 * data of programs, whatever the spelling and whichever way. */
static int local_files(void) {
  char app[600], profile[600], *error = 0; strcpy(app, in("app")); strcpy(profile, in("home/Library/Profile"));
  folder = open(in("home"), O_RDONLY | O_DIRECTORY); CHECK(folder >= 0); CHECK(holds(open(in("home/.ssh/key"), O_RDONLY), "secret"));
  char home[600]; strcpy(home, in("home"));
  const char *values[] = {"APP_PATH", app, "PROFILE_DIR", profile, "HOME_PATH", home, "SANDBOX_LEVEL_2", "TRUE", 0};
  CHECK(sandbox_init_with_parameters("(version 1)(deny default)", 0, values, &error) == 0);
  CHECK(holds(open(in("home/Documents/page.html"), O_RDONLY), "page")); CHECK(holds(open(in("home/Library/Profile/extensions/one"), O_RDONLY), "one"));
  static const char *const closed_names[] = {
    "home/Library/key", "home/library/key", "home/LIBRARY/KEY", "home/liBRary/./key", "home//Library//key", "home/Documents/../Library/key", "home/Library/Profile/secret", "home/library/PROFILE/secret",
    "home/.ssh/key", "home/.SSH/key", "home/.Ssh/KEY", "home/.gnupg/key", "home/.GnuPG/key", "home/.config/key", "home/.CONFIG/key",
    "home/Documents/link", "home/Documents/folder/key", "home/Documents/FOLDER/Key", "home/Library./key", "home/Library /key", "home/.ssh./key", "home/.\xc5\xbf\xc5\xbfh/key"};
  for (size_t i = 0; i < sizeof closed_names / sizeof *closed_names; i++) {
    int fd = open(in(closed_names[i]), O_RDONLY); if (!check(fd == -1, closed_names[i])) close(fd);
    if (!strncmp(closed_names[i], "home/", 5)) { fd = openat(folder, closed_names[i] + 5, O_RDONLY); if (!check(fd == -1, closed_names[i])) close(fd); }
  }
  CHECK(!opendir(in("home/library")) && !opendir(in("home/.SSH")) && !opendir(in("home/Documents/folder")));
  REFUSED(link(in("home/.ssh/key"), in("home/Documents/hard"))); REFUSED(rename(in("home/.ssh"), in("home/Documents/open"))); REFUSED(symlink("../.ssh/key", in("home/Documents/new")));
  REFUSED(open(in("home/Documents/page.html"), O_RDWR)); REFUSED(socket(AF_INET, SOCK_STREAM, 0)); REFUSED(fork());
  CHECK(open("/System/users/passwd", O_RDONLY) == -1 && open("/system/USERS/passwd", O_RDONLY) == -1 && open("/System/etc/network/interfaces", O_RDONLY) == -1);
  printf("local files: %d checks, %d failures\n", checks, failures); fflush(stdout); return failures != 0;
}
/* The list of the network's own addresses, asked for without libSystem: only the
 * kernel stands in the way of changes. Numbers and calls are those of Linux. */
#ifdef __x86_64__
static long linux_call(long nr, long a, long b, long c, long d, long e, long f) {
  register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f; long r;
  __asm__ volatile("syscall" : "=a"(r) : "a"(nr), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory"); return r;
}
static void only_reads(void) {
  enum { NETLINK = 16, RAW = 3, NOT_PERMITTED = -1 };
  for (int protocol = 1; protocol < 23; protocol++) CHECK(linux_call(41, NETLINK, RAW, protocol, 0, 0, 0) < 0);
  struct { uint32_t size; uint16_t kind, flags; uint32_t number, port; uint8_t body[24]; } m = {.size = 40}; struct { uint16_t family, pad; uint32_t port, groups; } name = {NETLINK, 0, 0, 0};
  const uint16_t changes[] = {16, 17, 19, 20, 21, 24, 25, 28, 29, 32, 36, 40, 88}, flags[] = {1, 5, 0x105, 0x605}; // new, gone and set: links, addresses, routes, neighbours, rules, queues, namespaces
  long s = linux_call(41, NETLINK, RAW, 0, 0, 0, 0); CHECK(s >= 0); struct iovec part = {&m, sizeof m}; struct { void *name; uint32_t size, pad; struct iovec *parts; size_t count; void *more; size_t length; int flags; } message = {&name, sizeof name, 0, &part, 1, 0, 0, 0};
  for (size_t i = 0; i < sizeof changes / 2; i++) for (int f = 0; f < 4; f++) { m.kind = changes[i]; m.flags = flags[f]; m.body[4] = 1; m.body[8] = m.body[12] = 1;
    CHECK(linux_call(44, s, (long)&m, sizeof m, 0, 0, 0) == NOT_PERMITTED); CHECK(linux_call(44, s, (long)&m, sizeof m, 0, (long)&name, sizeof name) == NOT_PERMITTED); CHECK(linux_call(46, s, (long)&message, 0, 0, 0, 0) == NOT_PERMITTED); CHECK(linux_call(1, s, (long)&m, sizeof m, 0, 0, 0) < 0); }
  // Told of links and addresses at most: every other group is refused.
  for (int g = 0; g < 32; g++) if (g != 0 && g != 1 && g != 4 && g != 8) { name.groups = 1u << g; CHECK(linux_call(49, s, (long)&name, sizeof name, 0, 0, 0) < 0); }
  name.groups = 0x111; CHECK(linux_call(49, s, (long)&name, sizeof name, 0, 0, 0) == 0);
  // The older way: flags, address, mask, routes, name, hardware address, size, up to the queue, and of both interfaces.
  const uint32_t requests[] = {0x8914, 0x8916, 0x891a, 0x890b, 0x890c, 0x8923, 0x8924, 0x8922, 0x8918, 0x891c, 0x8936, 0x8943, 0x8953, 0x8955}; const long inet = linux_call(41, 2, 2, 0, 0, 0, 0); CHECK(inet >= 0);
  for (size_t i = 0; i < sizeof requests / 4; i++) for (int n = 0; n < 2; n++) for (int up = 0; up < 2; up++) {
    union { char name[16]; uint8_t all[120]; } q = {.name = {0}}; strcpy(q.name, n ? "eth0" : "lo"); q.all[16] = up ? 0x49 : 0; // up, loopback, running
    CHECK(linux_call(16, inet, requests[i], (long)&q, 0, 0, 0) == NOT_PERMITTED); CHECK(linux_call(16, s, requests[i], (long)&q, 0, 0, 0) == NOT_PERMITTED); }
  linux_call(3, inet, 0, 0, 0, 0, 0);
  memset(&m, 0, sizeof m); m.size = 40; m.kind = 22; m.flags = 0x301; CHECK(linux_call(44, s, (long)&m, sizeof m, 0, 0, 0) == sizeof m); linux_call(3, s, 0, 0, 0, 0, 0); // the list itself
}
#else
static void only_reads(void) {}
#endif

/* The process of a browser that talks to servers: it changes the files in one
 * folder and opens connections, and still gets nowhere else. */
static int servers(int parent, uint16_t port) {
  char app[600], data[600], id[16], *error = 0; strcpy(app, in("app")); strcpy(data, in("net")); snprintf(id, sizeof id, "%d", parent);
  int listening = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in any = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; CHECK(listening >= 0 && !bind(listening, (void *)&any, sizeof any));
  const char *values[] = {"BUNDLE_PATH", app, "BROWSER_PID", id, "NETWORK_SERVICE_STORAGE_PATHS_COUNT", "1", "NETWORK_SERVICE_STORAGE_PATH_0", data, 0};
  CHECK(sandbox_init_with_parameters("(version 1)(deny default)", 0, values, &error) == 0 && !error); CHECK(sandbox_check(getpid(), 0, 0) == 1);
  /* Its work. */
  CHECK(holds(open(in("app/data"), O_RDONLY), "data") && put(in("net/new"), "new") && holds(open(in("net/new"), O_RDONLY), "new"));
  CHECK(!rename(in("net/new"), in("net/other")) && access(in("net/new"), F_OK) == -1 && !mkdir(in("net/sub"), 0700) && put(in("net/sub/one"), "one") && !rename(in("net/sub/one"), in("net/one")) && !unlink(in("net/one")) && !rmdir(in("net/sub")));
  int fd = open(in("net/other"), O_RDWR); CHECK(fd >= 0 && !ftruncate(fd, 1) && !fsync(fd)); close(fd);
  struct sockaddr_in home = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  /* Other computers, whether they answer or not. This one is closed, by each of its names and each way
     to send. Only the listener of the parent, which is the same program, can be reached at 127.0.0.1; more in ownhost.c. */
  struct sockaddr_in away = home; away.sin_addr.s_addr = htonl(0x0a000202); struct sockaddr_in6 six = {.sin6_family = AF_INET6, .sin6_port = home.sin_port};
  int s = socket(AF_INET, SOCK_STREAM, 0); CHECK(s >= 0 && !fcntl(s, F_SETFL, O_NONBLOCK)); errno = 0; CHECK(!connect(s, (void *)&away, sizeof away) || errno == EINPROGRESS || errno == ECONNREFUSED); close(s);
  s = socket(AF_INET, SOCK_DGRAM, 0); CHECK(s >= 0 && sendto(s, "x", 1, 0, (void *)&away, sizeof away) == 1); struct iovec one = {"x", 1}; struct msghdr message = {.msg_name = &away, .msg_namelen = sizeof away, .msg_iov = &one, .msg_iovlen = 1}; CHECK(sendmsg(s, &message, 0) == 1); message.msg_name = &home;
  const uint32_t here[] = {INADDR_LOOPBACK, 0x7f010203, 0};
  for (int i = 0; i < 3; i++) {
    home.sin_addr.s_addr = htonl(here[i]); int t = socket(AF_INET, SOCK_STREAM, 0); int c = connect(t, (void *)&home, sizeof home); CHECK(i ? c == -1 && errno == ENETUNREACH : !c); close(t);
    CHECK(connect(s, (void *)&home, sizeof home) == -1 && sendto(s, "x", 1, 0, (void *)&home, sizeof home) == -1 && sendmsg(s, &message, 0) == -1);
    memset(&six.sin6_addr, 0, 16); if (i < 2) { memset(six.sin6_addr.s6_addr + 10, 255, 2); memcpy(six.sin6_addr.s6_addr + 12, &home.sin_addr, 4); } else six.sin6_addr.s6_addr[15] = 1;
    t = socket(AF_INET6, SOCK_STREAM, 0); c = connect(t, (void *)&six, sizeof six); CHECK(t == -1 || (i ? c == -1 && errno == ENETUNREACH : !c)); close(t); t = socket(AF_INET6, SOCK_DGRAM, 0); CHECK(t == -1 || sendto(t, "x", 1, 0, (void *)&six, sizeof six) == -1); close(t);
  }
  close(s);
  /* Names of other computers: the server for names is asked, if the network has one. The check for the kinds of
     addresses must not need a connection to this computer. */
  { int r = open("/etc/resolv.conf", O_RDONLY); char text[300] = ""; CHECK(r >= 0 && read(r, text, sizeof text - 1) >= 0); close(r);
    struct addrinfo want = {.ai_socktype = SOCK_STREAM, .ai_flags = AI_ADDRCONFIG}, *names = NULL; int e = getaddrinfo("example.com", "443", &want, &names);
    CHECK(e == 0 || e == EAI_AGAIN || e == EAI_NONAME); printf("example.com: %s\n", e ? gai_strerror(e) : "found"); if (names) freeaddrinfo(names); }
  /* Out of its folder: over names, steps back, links that were there before. */
  REFUSED(open(in("free-too"), O_WRONLY | O_CREAT, 0600)); REFUSED(open(in("app/data"), O_RDWR)); REFUSED(open(in("home/Documents/page.html"), O_RDONLY)); REFUSED(open(in("netX"), O_WRONLY | O_CREAT, 0600));
  REFUSED(open(in("net/out/page.html"), O_RDONLY)); REFUSED(open(in("net/out/page.html"), O_RDWR)); REFUSED(open(in("net/out/made"), O_WRONLY | O_CREAT, 0600)); REFUSED(open(in("net/file"), O_RDWR)); REFUSED(open(in("net/../home/.ssh/key"), O_RDONLY));
  REFUSED(unlink(in("net/out/page.html"))); REFUSED(unlink(in("app/data"))); REFUSED(unlink(in("net/../app/data"))); REFUSED(rmdir(in("empty"))); REFUSED(rmdir(in("net/out/empty"))); REFUSED(mkdir(in("net/out/made"), 0700)); REFUSED(mkdir(in("made"), 0700));
  REFUSED(rename(in("net/out/page.html"), in("net/taken"))); REFUSED(rename(in("home/.ssh/key"), in("net/taken"))); REFUSED(rename(in("net/other"), in("app/data"))); REFUSED(rename(in("net/other"), in("net/out/made")));
  /* Links that lead out, to a file, to nothing and to a folder: what they name stays as it was, see the parent. */
  CHECK(open(in("net/file"), O_WRONLY | O_CREAT | O_TRUNC, 0600) == -1 && open(in("net/nothing"), O_WRONLY | O_CREAT | O_TRUNC, 0600) == -1 && open(in("net/nothing"), O_WRONLY | O_CREAT | O_EXCL, 0600) == -1);
  CHECK(mkdir(in("net/nothing"), 0700) == -1 && mkdir(in("net/out"), 0700) == -1 && mkdir(in("net/file"), 0700) == -1);
  CHECK(put(in("net/a"), "a") && put(in("net/b"), "b") && put(in("net/c"), "c")); rename(in("net/a"), in("net/file2")); rename(in("net/b"), in("net/nothing2")); rename(in("net/c"), in("net/out2"));
  REFUSED(rename(in("net/out"), in("net/in"))); REFUSED(rename(in("net/folder"), in("net/moved"))); REFUSED(rename(in("net"), in("net2"))); REFUSED(symlink("../home", in("net/way"))); REFUSED(link(in("home/.ssh/key"), in("net/hard"))); REFUSED(link(in("net/other"), in("net/hard")));
  REFUSED(unlink(in("pipe"))); REFUSED(unlink(in("socket"))); REFUSED(rename(in("socket"), in("net/socket"))); REFUSED(chmod(in("app/data"), 0777)); REFUSED(truncate(in("app/data"), 0));
  /* Nobody is served, and other programs stay out of reach. */
  CHECK(listen(listening, 1) == -1); REFUSED(socket(AF_UNIX, SOCK_STREAM, 0)); REFUSED(socket(AF_INET, SOCK_RAW, 1)); REFUSED(fork());
  // The addresses of this computer may be read: an IPv4 one besides that of the loopback.
  struct ifaddrs *list = NULL; int found = 0; CHECK(!getifaddrs(&list)); for (struct ifaddrs *i = list; i; i = i->ifa_next) found |= i->ifa_addr && i->ifa_addr->sa_family == AF_INET && ((struct sockaddr_in *)i->ifa_addr)->sin_addr.s_addr != htonl(INADDR_LOOPBACK); CHECK(found); freeifaddrs(list);
  only_reads();
  int pair[2]; struct sockaddr_un name = {.sun_family = AF_UNIX}; strcpy(name.sun_path, in("socket")); CHECK(!socketpair(AF_UNIX, SOCK_STREAM, 0, pair)); REFUSED(connect(pair[0], (void *)&name, sizeof name)); strcpy(name.sun_path, in("net/own")); REFUSED(bind(pair[1], (void *)&name, sizeof name));
  mach_port_t task = 0; CHECK(kill(parent, 0) == -1 && task_for_pid(mach_task_self(), parent, &task) != 0); CHECK(open("/dev/tty", O_RDWR) == -1 && open("/System/users/passwd", O_RDONLY) == -1);
  printf("servers: %d checks, %d failures\n", checks, failures); fflush(stdout); return failures != 0;
}
static void *attack(void *p) { files(); return p; }
static pthread_mutex_t gate = PTHREAD_MUTEX_INITIALIZER;
static void *earlier(void *p) { pthread_mutex_lock(&gate); pthread_mutex_unlock(&gate); files(); return p; }

static int inside(int parent, uint16_t port) {
  own_file = open(in("own"), O_RDWR | O_CREAT, 0600); readable = open(in("app/data"), O_RDONLY); mapped_fd = open(in("app/data"), O_RDONLY); folder = open(dir, O_RDONLY | O_DIRECTORY);
  mapped = mmap(0, 4096, PROT_READ, MAP_SHARED, mapped_fd, 0);
  CHECK(own_file >= 0 && readable >= 0 && folder >= 0 && mapped != MAP_FAILED && pipe(pipes) == 0);
  /* The same calls work before, so the refusals mean something. */
  CHECK(holds(open(in("profile/secret"), O_RDONLY), "secret") && holds(open(in("app/link"), O_RDONLY), "secret") && holds(open(in("app/folder/secret"), O_RDONLY), "secret"));
  datagrams = socket(AF_INET, SOCK_DGRAM, 0); CHECK(datagrams >= 0);
  int s = socket(AF_INET, SOCK_STREAM, 0); CHECK(s >= 0); close(s); mach_port_t found = 0; CHECK(bootstrap_look_up(bootstrap_port, "org.anyos.mxe.confined", &found) == 0); CHECK(kill(parent, 0) == 0);
  pthread_t old, new; pthread_mutex_lock(&gate); CHECK(pthread_create(&old, 0, earlier, 0) == 0);
  char *error = 0, app[600], profile[600]; strcpy(app, in("app")); strcpy(profile, in("profile"));
  const char *values[] = {"SHOULD_LOG", "FALSE", "APP_PATH", app, "PROFILE_DIR", profile, "HOME_PATH", dir, "SANDBOX_LEVEL_1", "FALSE", "SANDBOX_LEVEL_2", "FALSE", "SANDBOX_LEVEL_3", "TRUE", 0};
  CHECK(sandbox_init_with_parameters("(version 1)(deny default)", 0, values, &error) == 0 && !error);
  int probe = open(in("profile/secret"), O_RDONLY); if (probe >= 0) { printf("FAIL the rules are not applied\n"); return 1; }
  CHECK(sandbox_init_with_parameters("(version 1)", 0, values, &error) == -1 && error);
  files(); others(parent, port);
  pthread_mutex_unlock(&gate); CHECK(pthread_join(old, 0) == 0);
  CHECK(pthread_create(&new, 0, attack, 0) == 0 && pthread_join(new, 0) == 0);
  /* A page still has to be shown: memory, threads, messages, libraries. */
  char *block = malloc(40 << 20); CHECK(block); memset(block, 1, 40 << 20); free(block);
  char c = 0; CHECK(write(pipes[1], "y", 1) == 1 && read(pipes[0], &c, 1) == 1 && c == 'y');
  mach_port_t port_name; CHECK(mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port_name) == 0);
  CHECK(dlopen("/usr/lib/libz.1.dylib", RTLD_NOW)); CHECK(sysconf(_SC_NPROCESSORS_ONLN) > 0); usleep(1000);
  printf("confined: %d checks, %d failures\n", checks, failures); fflush(stdout); return failures != 0;
}

int main(int argc, char **argv) {
  if (argc != 2 || strlen(argv[1]) > 400) return 2;
  strcpy(dir, argv[1]); signal(SIGPIPE, SIG_IGN);
  CHECK(mkdir(dir, 0755) == 0); CHECK(realpath(argv[1], dir));
  /* Rules that are not known are not applied, and nobody is told otherwise. */
  char *none = 0; const char *others[] = {"HOME_DIR", "/nowhere", "OTHER", "1", 0};
  CHECK(sandbox_init_with_parameters("(version 1)(deny default)", 0, others, &none) == 0 && !none); CHECK(sandbox_check(getpid(), 0, 0) == 0); CHECK(put(in("free"), "free"));
  CHECK(!mkdir(in("app"), 0755) && !mkdir(in("profile"), 0755) && !mkdir(in("profile/extensions"), 0755) && !mkdir(in("empty"), 0755));
  CHECK(put(in("app/data"), "data") && put(in("profile/secret"), "secret") && put(in("profile/extensionsX"), "secret") && put(in("profile/extensions/one"), "one"));
  CHECK(!symlink("../profile/secret", in("app/link")) && !symlink("../profile", in("app/folder")) && !mkfifo(in("pipe"), 0600));
  int listener = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t n = sizeof a;
  CHECK(!bind(listener, (void *)&a, sizeof a) && !listen(listener, 1) && !getsockname(listener, (void *)&a, &n));
  int ready[2]; CHECK(pipe(ready) == 0); fflush(stdout); int parent = getpid(), status = -1; pid_t child = fork();
  char c = 0; if (!child) { read(ready[0], &c, 1); _exit(inside(parent, ntohs(a.sin_port))); }
  /* Published only now, so that the child does not find it in its own memory. */
  mach_port_t service = 0; CHECK(bootstrap_check_in(bootstrap_port, "org.anyos.mxe.confined", &service) == 0); CHECK(write(ready[1], "r", 1) == 1);
  CHECK(waitpid(child, &status, 0) == child && status == 0);
  CHECK(holds(open(in("app/data"), O_RDONLY), "data") && holds(open(in("own"), O_RDONLY), "kept") && access(in("made"), F_OK) == -1 && access(in("app/new"), F_OK) == -1);
  static const char *const folders[] = {"home", "home/Library", "home/Library/Profile", "home/Library/Profile/extensions", "home/Documents", "home/.ssh", "home/.gnupg", "home/.config"};
  for (int i = 0; i < 8; i++) CHECK(!mkdir(in(folders[i]), 0755));
  CHECK(put(in("home/Library/key"), "secret") && put(in("home/Library/Profile/secret"), "secret") && put(in("home/Library/Profile/extensions/one"), "one") && put(in("home/.ssh/key"), "secret"));
  CHECK(put(in("home/.gnupg/key"), "secret") && put(in("home/.config/key"), "secret") && put(in("home/Documents/page.html"), "page"));
  CHECK(!symlink("../.ssh/key", in("home/Documents/link")) && !symlink("../Library", in("home/Documents/folder")));
  fflush(stdout); child = fork(); if (!child) _exit(local_files()); CHECK(waitpid(child, &status, 0) == child && status == 0);
  CHECK(!mkdir(in("net"), 0755) && !mkdir(in("net/folder"), 0755) && !mkdir(in("home/Documents/empty"), 0755) && !symlink("../home/Documents", in("net/out")) && !symlink("../app/data", in("net/file")) && !symlink("../home/nothing", in("net/nothing")));
  CHECK(!symlink("../app/data", in("net/file2")) && !symlink("../home/nothing", in("net/nothing2")) && !symlink("../home/Documents", in("net/out2")));
  int served = socket(AF_UNIX, SOCK_STREAM, 0); struct sockaddr_un name = {.sun_family = AF_UNIX}; strcpy(name.sun_path, in("socket")); CHECK(!bind(served, (void *)&name, sizeof name) && !listen(served, 1));
  fflush(stdout); child = fork(); if (!child) _exit(servers(parent, ntohs(a.sin_port))); CHECK(waitpid(child, &status, 0) == child && status == 0);
  CHECK(holds(open(in("app/data"), O_RDONLY), "data") && holds(open(in("home/Documents/page.html"), O_RDONLY), "page") && holds(open(in("home/.ssh/key"), O_RDONLY), "secret") && !access(in("empty"), F_OK) && !access(in("pipe"), F_OK) && access(in("net/taken"), F_OK) == -1);
  CHECK(access(in("home/nothing"), F_OK) == -1 && access(in("home/Documents/c"), F_OK) == -1 && access(in("home/Documents/out2"), F_OK) == -1);
  CHECK(put(in("free"), "free")); /* only the child is confined */
  printf("outside: %d checks, %d failures\n", checks, failures); return failures != 0;
}
