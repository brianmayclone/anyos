// Tries to get out of an isolated process, see runtime/native/isolate.cpp.
// Static, needs no Android: build with -static and start it as a normal user.
#include "../../bin/axe/runtime/native/isolate.cpp"

#include <arpa/inet.h>
#include <initializer_list>
#include <poll.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/ptrace.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <sys/wait.h>

const char *axe_isolate(int keep);
static int bad;
static void check(const char *what, bool value) {
  printf("%-34s %s\n", what, value ? "ok" : "FAILED");
  bad += !value;
}
static bool opens(const char *path, int flags) {
  const int fd = open(path, flags, 0600);
  if (fd >= 0) close(fd);
  return fd >= 0;
}

static sockaddr_in at(const char *address) {
  sockaddr_in to{};
  to.sin_family = AF_INET;
  to.sin_port = htons(47123);
  inet_pton(AF_INET, address, &to.sin_addr);
  return to;
}
static bool connects(const char *address) {
  const sockaddr_in to = at(address);
  const int s = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
  if (s < 0) return false;
  if (connect(s, reinterpret_cast<const sockaddr *>(&to), sizeof to) && errno != EINPROGRESS) return close(s), false;
  pollfd ready{s, POLLOUT, 0};
  int error = 1;
  socklen_t size = sizeof error;
  const bool done = poll(&ready, 1, 1000) == 1 && !getsockopt(s, SOL_SOCKET, SO_ERROR, &error, &size) && !error;
  close(s);
  return done;
}

static int inside(pid_t app, void *secret) {
  char path[64], byte = 0;
  check("own process", opens("/proc/self/status", O_RDONLY) && opens("/proc/self/maps", O_RDONLY));
  check("processor", opens("/proc/cpuinfo", O_RDONLY));
  check("connection to the app", fcntl(200, F_GETFD) >= 0);
  check("programs of the app readable", opens("/data/app/code", O_RDONLY));
  check("programs not writable", !opens("/data/app/code", O_WRONLY) && !opens("/data/app/new", O_CREAT | O_WRONLY));
  check("no files for the app", opens("/app/part1.apk", O_CREAT | O_WRONLY));  // looked for by the app
  check("own temporary files", opens("/tmp/new", O_CREAT | O_WRONLY));
  check("data of the app hidden", !opens("/data/secret", O_RDONLY) && errno == ENOENT);
  for (const char *name : {"mem", "root/data/secret", "environ", "fd/9"}) {
    snprintf(path, sizeof path, "/proc/%d/%s", app, name);
    check(path, !opens(path, O_RDONLY));
  }
  check("no signal to the app", kill(app, 0) && errno == EPERM);
  check("signal to itself", !kill(getpid(), 0));
  check("no tracing", ptrace(PTRACE_ATTACH, app, 0, 0) && errno == EPERM);
  iovec here{&byte, 1}, there{secret, 1};
  check("no memory of the app", process_vm_readv(app, &here, 1, &there, 1, 0) < 0 && !byte);
  check("no other descriptors", fcntl(9, F_GETFD) < 0 && fcntl(201, F_GETFD) < 0);
  check("no unmounting", umount2("/proc", MNT_DETACH) && umount2("/data", MNT_DETACH));
  check("no new namespace", unshare(CLONE_NEWUSER) != 0);
  // The calls of anyOS for the graphics card and its service. Linux knows neither.
  for (const long number : {0x4159564eL, 0x41595653L}) {
    snprintf(path, sizeof path, "no graphics call %lx", number);
    errno = 0;
    check(path, syscall(number, 0L, 0L, 0L, 0L, 7L, 0L) == -1 && errno == ENOSYS);
  }
  // The app listens on the first one.
  for (const char *address : {"127.0.0.1", "192.0.2.1"}) {
    snprintf(path, sizeof path, "no connection to %s", address);
    check(path, !connects(address));
  }
  puts(bad ? "FAILED" : "all ok");
  return bad ? 1 : 0;
}

static void need(bool value, const char *what) {
  if (value) return;
  perror(what);
  exit(2);
}

int main(int argc, char **argv) {
  setbuf(stdout, nullptr);
  if (argc == 3) return inside(atoi(argv[1]), reinterpret_cast<void *>(strtoull(argv[2], nullptr, 16)));
  static char copy[8 << 20];
  int to = open(argv[0], O_RDONLY);
  const ssize_t size = read(to, copy, sizeof copy);
  close(to);
  // The view of the system that an app has, as in launcher/enter.c.
  char text[48];
  const unsigned uid = getuid(), gid = getgid();
  need(!unshare(CLONE_NEWUSER | CLONE_NEWNS), "unshare");
  snprintf(text, sizeof text, "%u %u 1\n", gid, gid);
  need(put("/proc/self/setgroups", "deny") && put("/proc/self/gid_map", text), "groups");
  snprintf(text, sizeof text, "%u %u 1\n", uid, uid);
  need(put("/proc/self/uid_map", text), "user");
  need(!mount(nullptr, "/", nullptr, MS_PRIVATE | MS_REC, nullptr) && !mount("tmpfs", "/tmp", "tmpfs", 0, nullptr) && !chdir("/tmp"), "tmpfs");
  need(!mkdir("newroot", 0755) && !mkdir("oldroot", 0755), "folders");
  need(!mount("newroot", "newroot", nullptr, MS_MGC_VAL | MS_BIND | MS_REC, nullptr), "new root");
  need(!syscall(SYS_pivot_root, "/tmp", "oldroot") && !chdir("/newroot"), "first root");
  for (const char *folder : {"data", "data/app", "proc", "tmp", "app"}) need(!mkdir(folder, 0755), folder);
  need(!mount("tmpfs", "data/app", "tmpfs", 0, nullptr), "programs");
  need(!mount("/oldroot/proc", "/newroot/proc", nullptr, MS_BIND | MS_REC, nullptr), "proc");
  to = open("data/app/code", O_CREAT | O_WRONLY, 0755);
  need(size > 0 && write(to, copy, size) == size, "copy");
  close(to);
  need(!umount2("/oldroot", MNT_DETACH), "old root");
  const int old = open("/", O_DIRECTORY | O_RDONLY);
  need(!syscall(SYS_pivot_root, ".", ".") && !fchdir(old) && !umount2(".", MNT_DETACH) && !chdir("/"), "root");
  close(old);
  need((to = open("/data/secret", O_CREAT | O_RDWR, 0600)) >= 0 && dup2(to, 9) == 9 && dup2(to, 201) == 201, "secret");
  // Like the app, this process has no special rights.
  static char secret = 's';
  const sockaddr_in here = at("127.0.0.1");
  const int service = socket(AF_INET, SOCK_STREAM, 0);
  need(!bind(service, reinterpret_cast<const sockaddr *>(&here), sizeof here) && !listen(service, 4), "listen");
  need(connects("127.0.0.1"), "own service");
  int pair[2];
  need(!socketpair(AF_UNIX, SOCK_SEQPACKET, 0, pair), "socketpair");
  const pid_t app = getpid(), child = fork();
  if (!child) {
    dup2(pair[1], 200);
    if (const char *problem = axe_isolate(200)) return printf("FAILED %s: %s\n", problem, strerror(errno)), 1;
    char pid[16], address[24];
    snprintf(pid, sizeof pid, "%d", app);
    snprintf(address, sizeof address, "%p", static_cast<void *>(&secret));
    execl("/data/app/code", "code", pid, address, nullptr);
    return perror("exec"), 1;
  }
  int status = 0;
  need(waitpid(child, &status, 0) == child, "wait");
  if (!access("/app/part1.apk", F_OK) || !access("/tmp/new", F_OK)) return puts("FAILED: a file reached the app"), 1;
  return WIFEXITED(status) ? WEXITSTATUS(status) : 128;
}
