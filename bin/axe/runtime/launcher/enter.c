// Starts one Android app in a private view of the system: its own user,
// mount, process and IPC namespace, the Android tree read-only, the app's
// data as the only writable directory. Static, so it needs no libraries.
//   enter TREE DATA APK SOCKET WIDTH HEIGHT DENSITY [NAME=VALUE...]
// APK is a path, or "installed" or "staged" for the account's own copy of
// the package named by DATA: anyOS passes at most 255 bytes of arguments.
// With +COMPILE=... it does not start the app, but compiles it, see ahead.h.
// SOCKET is the window's listening socket, or "-" to only report messages.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <grp.h>
#include <unistd.h>

#include "ahead.h"
#include "partner.h"

enum { APP = 10100 };

static void die(const char* what) {
  fprintf(stderr, "axe: %s: %s\n", what, strerror(errno));
  _exit(70);
}

static void put(const char* path, const char* format, ...) {
  char text[128];
  va_list args;
  va_start(args, format);
  int n = vsnprintf(text, sizeof text, format, args);
  va_end(args);
  int fd = open(path, O_WRONLY | O_CLOEXEC);
  if (fd < 0 || write(fd, text, n) != n) die(path);
  close(fd);
}

static void attach(const char* from, const char* to, unsigned long flags) {
  if (mount(from, to, NULL, MS_BIND | MS_REC | MS_SILENT, NULL)) die(to);
  if (flags && mount(NULL, to, NULL, MS_BIND | MS_REMOUNT | MS_SILENT | flags, NULL)) die(to);
}

static void file(const char* path) {
  int fd = open(path, O_CREAT | O_WRONLY | O_CLOEXEC, 0600);
  if (fd < 0) die(path);
  close(fd);
}

// Android counts the processors in these files. Without them every app
// believes that there is one.
static void processors(const char* root) {
  cpu_set_t set;
  int count = sched_getaffinity(0, sizeof set, &set) ? 1 : CPU_COUNT(&set);
  static const char* const folders[] = {"/sys", "/sys/devices", "/sys/devices/system", "/sys/devices/system/cpu"};
  char path[128];
  for (unsigned i = 0; i < sizeof folders / sizeof *folders; i++) {
    snprintf(path, sizeof path, "%s%s", root, folders[i]);
    if (mkdir(path, 0755)) die(path);
  }
  static const char* const lists[] = {"online", "possible", "present"};
  for (unsigned i = 0; i < sizeof lists / sizeof *lists; i++) {
    snprintf(path, sizeof path, "%s/sys/devices/system/cpu/%s", root, lists[i]);
    file(path);
    if (count > 1) put(path, "0-%d\n", count - 1);
    else put(path, "0\n");
    if (chmod(path, 0444)) die(path);
  }
  for (int i = 0; i < count; i++) {
    snprintf(path, sizeof path, "%s/sys/devices/system/cpu/cpu%d", root, i);
    if (mkdir(path, 0755)) die(path);
  }
}

static uint32_t word(const unsigned char* p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }

// Adds up how much native code the APK has for ARM64 and Intel. The
// runtime needs to know before it reads the package itself.
static void code_for(const char* apk, uint64_t* arm, uint64_t* intel) {
  int fd = open(apk, O_RDONLY | O_CLOEXEC);
  struct stat s;
  if (fd < 0 || fstat(fd, &s) || s.st_size < 22) die(apk);
  static unsigned char tail[65557], entry[46 + 32];
  size_t length = s.st_size < (off_t)sizeof tail ? s.st_size : sizeof tail, end = length - 22;
  if (pread(fd, tail, length, s.st_size - length) != (ssize_t)length) die(apk);
  while (end && memcmp(tail + end, "PK\5\6", 4)) end--;
  off_t at = word(tail + end + 16), stop = at + word(tail + end + 12);
  while (at + 46 <= stop) {
    ssize_t n = pread(fd, entry, sizeof entry, at);
    if (n < 46 || memcmp(entry, "PK\1\2", 4)) break;
    const char* name = (const char*)entry + 46;
    unsigned size = entry[28] | entry[29] << 8;
#if defined(__aarch64__)
    // Match abi::belongs even for names longer than our header buffer.
    if (size >= 14 && n >= 46 + 14 && !memcmp(name, "lib/", 4)) {
      char suffix[3];
      if (at + 46 + size > stop || pread(fd, suffix, 3, at + 46 + size - 3) != 3) die(apk);
      if (!memcmp(suffix, ".so", 3)) {
        if (size >= 17 && !memcmp(name, "lib/arm64-v8a/", 14)) *arm += word(entry + 24) + 1ull;
        if (!memcmp(name, "lib/x86_64/", 11)) *intel += word(entry + 24) + 1ull;
      }
    }
#else
    if (size > 14 && n >= 46 + 14 && !memcmp(name, "lib/arm64-v8a/", 14)) *arm += word(entry + 24) + 1ull;
    if (size > 11 && n >= 46 + 11 && !memcmp(name, "lib/x86_64/", 11)) *intel += word(entry + 24) + 1ull;
#endif
    at += 46 + size + (entry[30] | entry[31] << 8) + (entry[32] | entry[33] << 8);
  }
  close(fd);
}

// The data of all apps of one user lies in /home/axe-uid, closed to others.
// Only root creates folders in /home now. Older systems let everyone do it,
// so never trust what is there.
static void private_directory(const char* path, mode_t mode, uid_t uid, uid_t owner) {
  struct stat s;
  if (mkdir(path, mode) && errno != EEXIST) die(path);
  if (lstat(path, &s)) die(path);
  if (!S_ISDIR(s.st_mode) || (s.st_uid != uid && s.st_uid != owner) || s.st_mode & 077 & ~mode) {
    errno = EPERM;
    die(path);
  }
}

static int window(const char* path) {
  struct sockaddr_un to = {.sun_family = AF_UNIX};
  int fd = socket(AF_UNIX, SOCK_STREAM, 0);
  if (fd < 0 || strlen(path) >= sizeof to.sun_path) die("socket");
  strcpy(to.sun_path, path);
  if (connect(fd, (void*)&to, sizeof to)) die(path);
  return fd;
}

// Without a window: name every message and acknowledge the frames.
static void report(int fd) {
  static char data[1 << 20];
  for (uint32_t head[2]; recv(fd, head, sizeof head, MSG_WAITALL) == sizeof head;) {
    uint32_t left = head[1], shown = 0;
    while (left) {
      ssize_t n = recv(fd, data, left < sizeof data ? left : sizeof data, 0);
      if (n <= 0) return;
      if (!shown && head[0] != 1) printf("AXE_MESSAGE %u %.*s\n", head[0], (int)(n < 200 ? n : 200), data);
      shown = 1;
      left -= n;
    }
    if (head[0] == 1) {
      int32_t done[8] = {100};
      printf("AXE_FRAME %u bytes\n", head[1]);
      if (send(fd, done, sizeof done, MSG_NOSIGNAL) < 0) return;
    }
    fflush(stdout);
  }
}

// Libraries log through a datagram socket: one byte for the log, thread id,
// time, priority, tag and text. A child of the app's own namespace prints it.
static void log_to_stderr(void) {
  struct sockaddr_un at = {.sun_family = AF_UNIX, .sun_path = "/dev/socket/logdw"};
  int fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0);
  if (fd < 0 || bind(fd, (void*)&at, sizeof at) || chmod(at.sun_path, 0666)) {
    if (fd >= 0) close(fd);
    return;  // no local datagrams on this kernel, the reports are lost
  }
  pid_t child = fork();
  if (child < 0) die("fork");
  if (child) {
    close(fd);
    return;
  }
  prctl(PR_SET_PDEATHSIG, SIGKILL);
  static char data[8192];
  for (ssize_t n; (n = recv(fd, data, sizeof data - 1, 0)) >= 0;) {
    if (n < 14) continue;
    data[n] = 0;
    const char* tag = data + 12;
    const char* text = memchr(tag, 0, n - 12);
    if (text && text + 1 < data + n) fprintf(stderr, "%s %s\n", tag, text + 1);
  }
  _exit(0);
}

int main(int argc, char** argv) {
  if (argc < 8) return 64;
  umask(0);  // Every mode below is meant literally.
  const char *tree = argv[1], *data = argv[2], *apk = argv[3];
  uid_t uid = getuid();
  gid_t gid = getgid();
  char user[256];
  const char* end = strrchr(data, '/');
  if (!end || end == data || end - data >= (long)sizeof user) return 64;
  memcpy(user, data, end - data);
  user[end - data] = 0;
  static char own[512];
  const char* kind = !strcmp(apk, "installed") ? "apk" : !strcmp(apk, "staged") ? "new" : NULL;
  if (kind) {
    snprintf(own, sizeof own, "%s/.apps%s.%s", user, end, kind);
    apk = own;
  }
  // An administrator's app runs as somebody else, who has to pass through.
  // LXE lets nobody pass who may not also list the folder.
  private_directory(user, uid ? 0700 : 0755, uid, uid);
  private_directory(data, 0700, uid, uid ? uid : APP);
  int services = 0, show = 0, asks = partner_exists(tree), partner = -1, helper = -1;
  for (int i = 8; i < argc; i++) {
    if (!strcmp(argv[i], "+SERVICES=1")) services = 1;
    if (!strcmp(argv[i], "+SHOW=1")) show = 1;
    if (!strcmp(argv[i], "AXE_DESCRIBE=1")) asks = 0;  // None of its code runs.
  }
  const char* compile = ahead_wanted(argc, argv);
  if (compile) asks = 0;
  if (show) return partner_show(window(argv[4]), user, argv);
  if (services) partner = partner_listen(user);
  else if (asks) {
    int ends[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET, 0, ends)) die("socketpair");
    helper = ends[0];
    partner = ends[1];
  }
  int pair[2], channel;
  if (strcmp(argv[4], "-")) channel = window(argv[4]);
  else {
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, pair)) die("socketpair");
    pid_t child = fork();
    if (child < 0) die("fork");
    if (child) {
      close(pair[1]);
      if (helper >= 0) close(helper);
      if (partner >= 0) close(partner);
      report(pair[0]);
      int status;
      waitpid(child, &status, 0);
      printf("AXE_STATUS %#x\n", status);
      return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
    }
    close(pair[0]);
    channel = pair[1];
  }
  // An administrator needs no user namespace, but the app must not keep
  // the rights: it continues as an ordinary user below.
  if (!uid && chown(data, APP, APP)) die(data);
  if (compile && !ahead_begin(apk, uid ? uid : APP)) die("the compiler's folder");
  // The namespaces belong to the child alone. Only then may it swap its root.
  long flags = (uid ? CLONE_NEWUSER : 0) | CLONE_NEWNS | CLONE_NEWPID | CLONE_NEWIPC | SIGCHLD;
  pid_t child = syscall(SYS_clone, flags, NULL, NULL, NULL, NULL);
  if (child < 0) die("private namespaces");
  if (child) {
    close(channel);
    if (partner >= 0) close(partner);
    if (helper >= 0) partner_serve(helper, user, apk, argv);
    int status;
    while (waitpid(child, &status, 0) < 0)
      if (errno != EINTR) die("wait");
    if (compile && ahead_finish(apk, WIFEXITED(status) && !WEXITSTATUS(status)) && !status) return 71;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
  }
  prctl(PR_SET_PDEATHSIG, SIGKILL);
  if (helper >= 0) close(helper);
  if (uid) {
    put("/proc/self/setgroups", "deny");
    // The number of an account may mean something else in Android, 1000 is the system.
    put("/proc/self/gid_map", "%u %u 1\n", APP, gid);
    put("/proc/self/uid_map", "%u %u 1\n", APP, uid);
  }
  if (mount(NULL, "/", NULL, MS_SLAVE | MS_REC | MS_SILENT, NULL)) die("private mounts");

  // The new root starts out as an empty directory in memory. The old one
  // stays reachable below /oldroot until everything is in place.
  if (mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL) || chdir("/tmp")) die("tmpfs");
  if (mkdir("newroot", 0755) || mkdir("oldroot", 0755)) die("mkdir");
  if (mount("newroot", "newroot", NULL, MS_SILENT | MS_MGC_VAL | MS_BIND | MS_REC, NULL)) die("new root");
  if (syscall(SYS_pivot_root, "/tmp", "oldroot") || chdir("/")) die("pivot_root");
  char path[600], from[600];
#define AT(p) (snprintf(path, sizeof path, "/newroot%s", p), path)
#define OLD(p) (snprintf(from, sizeof from, "/oldroot%s", p), from)
  static const char* const system[] = {"/system", "/apex", "/product", "/system_ext", "/vendor", "/linkerconfig"};
  for (unsigned i = 0; i < sizeof system / sizeof *system; i++) {
    snprintf(from, sizeof from, "/oldroot%s%s", tree, system[i]);
    if (mkdir(AT(system[i]), 0755)) die(path);
    attach(from, path, MS_RDONLY | MS_NOSUID | MS_NODEV);
  }
  static const char* const empty[] = {"/data", "/app", "/dev", "/proc", "/odm", "/tmp"};
  for (unsigned i = 0; i < sizeof empty / sizeof *empty; i++)
    if (mkdir(AT(empty[i]), 0755)) die(path);
  if (!compile) attach(OLD(data), AT("/data"), MS_NOSUID | MS_NODEV);
  // The usual name of the shared files. Many apps have it built in.
  if (symlink("/data/media/0", AT("/sdcard"))) die(path);
  file(AT("/app/base.apk"));
  attach(OLD(apk), path, MS_RDONLY | MS_NOSUID | MS_NODEV);
  // Further parts of the app lie beside it, numbered from 1.
  int parts = 0;
  for (struct stat s; ; parts++) {
    char name[32];
    if (snprintf(from, sizeof from, "/oldroot%s.%d", apk, parts + 1) >= (int)sizeof from || lstat(from, &s)) break;
    if (!S_ISREG(s.st_mode)) die(from);
    snprintf(name, sizeof name, "/app/part%d.apk", parts + 1);
    file(AT(name));
    attach(from, path, MS_RDONLY | MS_NOSUID | MS_NODEV);
  }
  const char* code = ahead_result("/oldroot", apk);
  if (compile) {
    snprintf(from, sizeof from, "/oldroot%s.oat.new", apk);
    code = from;
  }
  if (code) {
    if (mkdir(AT("/app/oat"), 0755)) die(path);
    attach(code, path, (compile ? 0 : MS_RDONLY) | MS_NOSUID | MS_NODEV);
  }
  attach(OLD("/proc"), AT("/proc"), 0);  // LXE answers for the caller's own processes
  static const char* const devices[] = {"/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom", "/dev/tty"};
  for (unsigned i = 0; i < sizeof devices / sizeof *devices; i++) {
    file(AT(devices[i]));
    attach(OLD(devices[i]), path, 0);
  }
  processors("/newroot");
  // Crash reports go to Android's log socket. Collect them on stderr.
  if (mkdir(AT("/dev/socket"), 0755)) die(path);
  if (mkdir(AT("/dev/pts"), 0755)) die(path);
  if (umount2("/oldroot", MNT_DETACH)) die("detach the old root");
  int old = open("/", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
  if (old < 0 || chdir("/newroot") || syscall(SYS_pivot_root, ".", ".") || fchdir(old) ||
      umount2(".", MNT_DETACH) || chdir("/")) die("final root");
  close(old);
  // Terminals of its own, for apps with a command line. The others start without them, too.
  if (!compile && (mount("devpts", "/dev/pts", "devpts", MS_NOSUID | MS_NOEXEC, "newinstance,ptmxmode=0666,mode=0620") ||
      symlink("pts/ptmx", "/dev/ptmx"))) perror("axe: no terminals");

  umask(0077);
  log_to_stderr();
  char fd[16], width[24], height[24], density[24], line[8192];
  static char* env[64];
  int n = 0, file = open("/linkerconfig/environment", O_RDONLY | O_CLOEXEC);
  ssize_t size = file < 0 ? -1 : read(file, line, sizeof line - 1);
  if (size < 0) die("environment");
  line[size] = 0;
  for (char* s = strtok(line, "\n"); s && n < 40; s = strtok(NULL, "\n")) env[n++] = s;
  snprintf(fd, sizeof fd, "%d", channel);
  char in[32], out[32];
  snprintf(in, sizeof in, "AXE_IN_FD=%s", fd);
  snprintf(out, sizeof out, "AXE_OUT_FD=%s", fd);
  env[n++] = in;
  env[n++] = out;
  if (partner >= 0 && asprintf(&env[n++], "AXE_%s_FD=%d", services ? "GATE" : "PARTNER", partner) < 0) die("environment");
  // "+NAME=value" is short for "AXE_NAME=value", as arguments have little room.
  for (int i = 8; i < argc && n < 62; i++)
    if (*argv[i] != '+') env[n++] = argv[i];
    else if (asprintf(&env[n++], "AXE_%s", argv[i] + 1) < 0) die("environment");
  snprintf(width, sizeof width, "width=%s", argv[5]);
  snprintf(height, sizeof height, "height=%s", argv[6]);
  snprintf(density, sizeof density, "density=%s", argv[7]);
  if (!uid && (setgroups(0, NULL) || setresgid(APP, APP, APP) || setresuid(APP, APP, APP))) die("drop rights");
  prctl(PR_SET_PDEATHSIG, SIGKILL);
  prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
  // Android gives apps many more files than Linux gives programs. Every thread
  // with a message queue needs two.
  struct rlimit files;
  if (!getrlimit(RLIMIT_NOFILE, &files)) {
    files.rlim_cur = files.rlim_max;
    setrlimit(RLIMIT_NOFILE, &files);
  }
  if (compile) {
    env[n] = NULL;
    ahead_run(compile, env);
  }
  uint64_t arm_code = 0, intel_code = 0;
  int a = 0;
  code_for("/app/base.apk", &arm_code, &intel_code);
  for (int i = 1; i <= parts; i++) {
    snprintf(path, sizeof path, "/app/part%d.apk", i);
    code_for(path, &arm_code, &intel_code);
  }
#if defined(__aarch64__)
  // A Java-only APK needs no bridge, either. A previously installed Intel
  // package may still be present after switching systems.
  if (intel_code && !arm_code) {
    fprintf(stderr, "axe: this package has Intel libraries but no arm64-v8a version\n");
    _exit(70);
  }
#else
  // An app made for both processors runs its ARM64 code if that was asked for.
  // Some bring only a helper for this processor and forgot the program itself.
  // Checked::from_bytes in apps.rs decides the same way.
  int arm = arm_code / 4 > intel_code, asked = -1;
  for (int i = 0; i < n; i++) if (!strncmp(env[i], "AXE_ARM64=", 10)) asked = i;
  if (asked >= 0 && env[asked][10] == '1' && arm_code) arm = 1;
  if (asked < 0) asked = n++;
  env[asked] = arm ? "AXE_ARM64=1" : "AXE_ARM64=0";
#endif
  char* args[16];
  args[a++] = "/apex/com.android.runtime/bin/linker64";
  args[a++] = "/system/bin/app_process64";
  args[a++] = "-Xuse-stderr-logger";
  args[a++] = "-Ximage:/system/framework/boot.art";
  // It is for developers only, and its thread waits in every process.
  args[a++] = "-XX:PerfettoHprof=false";
#if !defined(__aarch64__)
  if (arm) {
    // The second option turns the first one on outside of a zygote.
    args[a++] = "-XX:NativeBridge=libaxebridge.so";
    args[a++] = "-Xforce-nb-testing";
  }
#endif
  args[a++] = "-Djava.class.path=";
  args[a++] = "/system/bin";
  args[a++] = "org.anyos.axe.Main";
  args[a++] = "/app/base.apk";
  args[a++] = width;
  args[a++] = height;
  args[a++] = density;
  args[a] = NULL;
  execve(args[0], args, env);
  die(args[0]);
}
