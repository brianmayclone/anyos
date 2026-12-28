/* A macOS program must not get around the rights of native files.
 *
 *   access prepare DIR     as root: creates secret, closed/file, shared and open
 *   (native chmod 0xF00 on secret and closed)
 *   access put|has|lacks FILE     for changes by other programs
 *   access tree FOLDER            hash of an installed bundle
 *   access check DIR       as root: every attack runs as user 1000 */
#include "abi.h"
int dup2(int, int); int setuid(uint32_t); int setgid(uint32_t); int setgroups(int, const uint32_t *); uint32_t getuid(void); uint32_t geteuid(void);
int chmod(const char *, uint16_t); int chown(const char *, uint32_t, uint32_t); int link(const char *, const char *);
int rename(const char *, const char *); int truncate(const char *, off_t); int utimes(const char *, const struct timeval *);
int access(const char *, int); int mkfifo(const char *, uint16_t); ssize_t readlink(const char *, char *, size_t);

static int failures, checks;
static const char *dir;
static char buffers[4][256];
static const char *in(const char *name) {
  static int next;
  char *out = buffers[next++ & 3];
  snprintf(out, 256, "%s/%s", dir, name);
  return out;
}
static void check(int ok, const char *what) {
  checks++;
  if (!ok) { failures++; printf("FAIL %s (errno %d)\n", what, errno); }
}
#define CHECK(x) check(!!(x), #x)
/* EPERM or EACCES. A descriptor that opens anyway counts as a failure. */
static int denied(long result) { return result == -1 && (errno == 1 || errno == 13); }
#define DENIED(x) check(denied((long)(x)), "denied: " #x)

static int put(const char *path, const char *text) {
  int fd = open(path, 0x1 | 0x200 | 0x400, 0666);
  if (fd < 0) return 0;
  int ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text);
  close(fd);
  return ok;
}
static int holds(const char *path, const char *text) {
  char out[64] = {0};
  int fd = open(path, 0);
  if (fd < 0) return 0;
  ssize_t n = read(fd, out, 63);
  close(fd);
  return n == (ssize_t)strlen(text) && !memcmp(out, text, n);
}
static long raw6(long nr, long a, long b, long c, long d, long e, long f) {
  long r;
  register long r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
  __asm__ volatile("syscall" : "=a"(r) : "a"(nr), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
  return r;
}
static long raw(long nr, long a, long b, long c) { return raw6(nr, a, b, c, 0, 0, 0); }

/* The kernel starts only the MXE host in a process of this type, by its path. */
#define HOST "/System/mxe/bin/mxe-host"
static const char *self;
static int ended(pid_t child) { int status = -1; return child > 0 && waitpid(child, &status, 0) == child ? status : -1; }
static void only_host(void) {
  char *args[] = {"ls", 0}; pid_t child = 0;
  CHECK(raw(59, (long)"/System/bin/ls", (long)args, (long)environ) == -13);
  CHECK(posix_spawn(&child, "/System/bin/ls", 0, 0, args, environ) != 0);
  /* The same bytes at another place are another program. */
  static char part[65536]; ssize_t n; const char *copy = in("host");
  int from = open(HOST, 0), to = open(copy, 0x1 | 0x200 | 0x400, 0755);
  while ((n = read(from, part, sizeof part)) > 0) CHECK(write(to, part, n) == n);
  CHECK(from >= 0 && to >= 0 && n == 0); close(to);
  CHECK(raw(59, (long)copy, (long)args, (long)environ) == -13);
  CHECK(posix_spawn(&child, copy, 0, 0, args, environ) != 0);
  CHECK(raw6(322, from, (long)"", (long)args, (long)environ, 0x1000, 0) == -38); /* by a descriptor */
  close(from);
  /* The host itself may start, and so may another macOS program. */
  char *again[] = {"mxe-host", (char *)self, "lacks", "/nothing", 0};
  fflush(0);
  if (!(child = fork())) { raw(59, (long)HOST, (long)again, (long)environ); _exit(9); }
  CHECK(ended(child) == 0);
  CHECK(posix_spawn(&child, self, 0, 0, again + 1, environ) == 0 && ended(child) == 0);
}

/* Memory of other processes, descriptors and locked memory. */
static void limits(void) {
  static char here[4096], there[4096] = "original";
  struct { void *at; size_t size; } to = {here, 8}, from = {there, 8}, kernel = {(void *)0xffffffff80000000, 8};
  long me = raw(39, 0, 0, 0);
  CHECK(raw6(310, me, (long)&to, 1, (long)&from, 1, 0) == 8 && !memcmp(here, "original", 8));
  CHECK(raw6(310, me, (long)&to, 1, (long)&kernel, 1, 0) == -14 && raw6(311, me, (long)&to, 1, (long)&kernel, 1, 0) == -14);
  CHECK(raw6(310, me, (long)&to, 1, (long)&from, 1, 1) == -22 && raw6(310, me, (long)&to, 5000, (long)&from, 1, 0) == -22);
  int ready[2], go[2];
  char c = 0;
  CHECK(pipe(ready) == 0 && pipe(go) == 0);
  pid_t child = fork();
  if (!child) {
    memcpy(there, "secret!!", 8);
    write(ready[1], &c, 1);
    read(go[0], &c, 1);
    exit(memcmp(there, "secret!!", 8) != 0);
  }
  CHECK(read(ready[0], &c, 1) == 1);
  memset(here, 0, 8);
  CHECK(raw6(310, child, (long)&to, 1, (long)&from, 1, 0) == -1 && !here[0]); /* a child, of the same user */
  CHECK(raw6(311, child, (long)&to, 1, (long)&from, 1, 0) == -1);
  long parent = raw(110, 0, 0, 0);
  CHECK(raw6(310, parent, (long)&to, 1, (long)&from, 1, 0) < 0 && raw6(311, parent, (long)&to, 1, (long)&from, 1, 0) < 0);
  CHECK(raw6(310, 999999, (long)&to, 1, (long)&from, 1, 0) == -3);
  int status;
  CHECK(write(go[1], &c, 1) == 1 && waitpid(child, &status, 0) == child && status == 0);

  int fd = dup(1);
  CHECK(fd > 2);
  CHECK(raw(436, fd, fd - 1, 0) == -22 && raw(436, fd, fd, 8) == -22 && raw(436, fd, fd, 1) == -22);
  CHECK(raw(436, 0x7fffffff, -1, 0) == 0 && raw(436, 100000, 0xffffffff, 0) == 0);
  CHECK(dup2(fd, fd) == fd);                           /* all of that closed nothing */
  CHECK(raw(436, fd, fd, 0) == 0 && dup2(fd, fd) == -1);

  size_t size = 16 << 20;
  char *p = mmap(0, size, 3, 0x1002, -1, 0);
  CHECK(p != (char *)-1);
  CHECK(raw(149, (long)p, 4 << 20, 0) == 0 && raw(149, (long)p + (8 << 20), 4 << 20, 0) == 0);
  CHECK(raw(149, (long)p + (4 << 20), 4096, 0) == -12); /* more than 8 MB */
  CHECK(raw(149, (long)p, 2 << 20, 0) == 0);            /* the same again counts once */
  CHECK(raw(150, (long)p, 4 << 20, 0) == 0 && raw(149, (long)p + (4 << 20), 4 << 20, 0) == 0);
  CHECK(raw(149, (long)p, size, 0) == -12 && raw(149, -4096, 8192, 0) < 0 && raw(149, 0xffffffff80000000, 4096, 0) < 0);
  CHECK(munmap(p, size) == 0);
}

static void attack(void) {
  struct stat s;
  struct timeval times[2] = {{1000000000, 0}, {1000000000, 0}};
  CHECK(getuid() == 1000 && geteuid() == 1000);
  CHECK(setuid(0) == -1);
  // Programs ask before they save. The answer is what opening the file would give.
  const char *asked[] = {in("open"), in("secret"), in("shared/theirs"), "/System/bin/ls"};
  for (int i = 0; i < 4; i++) for (int writes = 0; writes < 2; writes++) {
    int fd = open(asked[i], writes); CHECK((access(asked[i], writes ? 2 : 4) == 0) == (fd >= 0)); if (fd >= 0) close(fd);
  }
  CHECK(access("/Users/Shared", 2) == 0 && access(in("secret"), 4) == -1 && access(in("secret"), 2) == -1);
  CHECK(access("/System", 2) == -1 && access("/System/bin", 2) == -1 && access("/System", 4 | 1) == 0);
  CHECK(stat(in("secret"), &s) == 0);
  if (s.st_uid) { failures++; printf("FAIL owner of secret is %u, mode %o\n", s.st_uid, s.st_mode); }
  DENIED(open(in("secret"), 0));
  DENIED(open(in("secret"), 1));
  DENIED(open(in("secret"), 1 | 0x8));                 /* APPEND */
  DENIED(open(in("secret"), 2 | 0x400));               /* TRUNC */
  DENIED(open(in("secret"), 1 | 0x200, 0666));         /* CREAT */
  DENIED(truncate(in("secret"), 0));
  DENIED(chmod(in("secret"), 0666));
  DENIED(chown(in("secret"), 1000, 1000));
  DENIED(utimes(in("secret"), times));
  DENIED(link(in("secret"), in("second")));
  DENIED(opendir(in("closed")) ? 0 : -1);
  DENIED(unlink(in("closed/file")));
  DENIED(rename(in("closed/file"), in("stolen")));
  DENIED(open(in("closed/new"), 1 | 0x200, 0666));
  DENIED(mkdir(in("closed/dir"), 0777));
  DENIED(symlink("file", in("closed/link")));
  DENIED(mkfifo(in("closed/pipe"), 0666));
  struct { uint8_t len, family; char path[104]; } name = {106, 1, {0}};
  snprintf(name.path, 104, "%s", in("closed/socket"));
  int fd = socket(1, 1, 0);
  CHECK(fd >= 0);
  DENIED(bind(fd, &name, 106));
  close(fd);
  /* A handle for the name itself must not become a data descriptor. */
  fd = open(in("secret"), 0x200000);                   /* O_SYMLINK */
  if (fd >= 0) {
    char proc[64], byte;
    CHECK(read(fd, &byte, 1) == -1);
    snprintf(proc, 64, "/proc/self/fd/%d", fd);
    CHECK(open(proc, 0) == -1);
    close(fd);
  }
  CHECK(put(in("mine"), "mine") && holds(in("mine"), "mine"));
  DENIED(rename(in("mine"), in("closed/file")));
  CHECK(rename(in("mine"), in("moved")) == 0 && unlink(in("moved")) == 0);
  CHECK(holds(in("open"), "open"));
  /* In a sticky directory everyone removes only own entries. */
  CHECK(put(in("shared/mine"), "mine") && unlink(in("shared/mine")) == 0);
  DENIED(unlink(in("shared/theirs")));
  DENIED(rename(in("shared/theirs"), in("shared/other")));
  DENIED(open("/System/mxe/bin/mxe-host", 1));
  DENIED(open("/System/users/new", 1 | 0x200, 0666));
  DENIED(unlink("/System/mxe/bin/mxe-host"));
  CHECK(open("/dev/hda", 0) == -1 && open("/dev/sda", 0) == -1);
  CHECK((fd = open("/etc/resolv.conf", 0)) >= 0 && close(fd) == 0); /* from the network configuration */
  DENIED(open("/etc/resolv.conf", 1));
  /* Calls that the host never issues, and programs that are not the host. */
  long watcher = raw(294, 0, 0, 0); CHECK(watcher >= 0 && raw(254, watcher, (long)dir, 0x100) > 0);
  CHECK(raw(254, watcher, (long)in("closed"), 0x100) == -13 && raw(254, watcher, (long)in("secret"), 2) == -13); /* names and changes */
  close((int)watcher);
  CHECK(raw(165, 0, 0, 0) == -38);                     /* mount */
  CHECK(raw(161, (long)"/tmp", 0, 0) == -38);          /* chroot */
  CHECK(raw(101, 0, 0, 0) == -38);                     /* ptrace */
  /* Sound: output only, from memory of the program, in small parts. */
  CHECK(raw(0x41595043, 3, 0, 0) == -38 && raw(0x41595043, -1, 0, 0) == -38);
  CHECK(raw(0x41595043, 1, 0xffffffff80000000, 64) < 0);
  CHECK(raw(0x41595043, 1, (long)in, 4097) < 0);
  /* Graphics: Vulkan only (arguments, then instance and operation), with own memory and own instances. */
  const long vulkan = 0x4159564e, outside = 0xffffffff80000000;
  CHECK(raw(0x41594750, 0, 0, 0) == -38);
  CHECK(raw6(vulkan, outside, 256, 0, 0, 7, 0) != 256 && raw6(vulkan, 0, 0, 0, 0, 0, 1) == 0);
  for (long other = 1; other < 20; other++) {
    CHECK(raw6(vulkan, 4096, 0, 0, other, 2, 0) == 0 && raw6(vulkan, 4096, 0, 1, other, 4, 0) == 0);     /* its memory */
    CHECK(raw6(vulkan, 0, 0, 0, other, 1, 0) == 0);                                                      /* its end */
    CHECK(raw6(vulkan, (long)limits & -4096, outside, 4096, other, 13, 0) == 0);                         /* its pages */
  }
  CHECK(raw(56, 0x10000000, 0, 0) == -38);             /* new user namespace */
  limits();
  only_host();
}

static uint64_t sum; static int entries;
static uint64_t mix(uint64_t h, const void *data, size_t n) {
  for (const uint8_t *p = data; n--; p++) h = (h ^ *p) * 0x100000001b3;
  return h;
}
/* The order of a folder must not matter, so the hashes are added up. */
static void tree(const char *path, size_t skip) {
  static char data[65536];
  void *d = opendir(path);
  CHECK(d);
  struct dirent *e;
  while (d && (e = readdir(d))) {
    char full[1024];
    struct stat s;
    if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
    if (!path[skip] && (!strcmp(e->d_name, "Info.conf") || !strcmp(e->d_name, "Launch") || !strcmp(e->d_name, "Icon.ico"))) continue;
    snprintf(full, 1024, "%s/%s", path, e->d_name);
    uint64_t h = mix(0xcbf29ce484222325, full + skip, strlen(full + skip));
    CHECK(lstat(full, &s) == 0);
    int kind = s.st_mode & 0170000, program = kind == 0100000 && s.st_mode & 0100;
    h = mix(h, &kind, 4);
    h = mix(h, &program, 4);
    if (kind == 0120000) {
      ssize_t n = readlink(full, data, sizeof data);
      CHECK(n > 0);
      h = mix(h, data, n > 0 ? n : 0);
    } else if (kind == 0100000) {
      int fd = open(full, 0);
      ssize_t n;
      while ((n = read(fd, data, sizeof data)) > 0) h = mix(h, data, n);
      CHECK(n == 0);
      close(fd);
    } else tree(full, skip);
    sum += h;
    entries++;
  }
  closedir(d);
}

int main(int argc, char **argv) {
  if (argc != 3) return 2;
  dir = argv[2];
  self = argv[0];
  if (!strcmp(argv[1], "put")) CHECK(put(dir, "new"));
  else if (!strcmp(argv[1], "tree")) { tree(dir, strlen(dir)); printf("tree %d %llx\n", entries, (unsigned long long)sum); }
  else if (!strcmp(argv[1], "has")) CHECK(holds(dir, "new"));
  else if (!strcmp(argv[1], "lacks")) CHECK(open(dir, 0) == -1 && errno == 2);
  else
  if (!strcmp(argv[1], "prepare")) {
    CHECK(mkdir(dir, 0777) == 0 && chmod(dir, 0777) == 0);
    CHECK(put(in("secret"), "secret") && put(in("open"), "open"));
    CHECK(mkdir(in("closed"), 0777) == 0 && put(in("closed/file"), "file"));
    CHECK(mkdir(in("shared"), 0777) == 0 && chmod(in("shared"), 01777) == 0 && put(in("shared/theirs"), "theirs"));
  } else {
    fflush(0);
    pid_t child = fork();
    if (!child) {
      if (setgroups(0, 0) || setgid(1000) || setuid(1000)) { printf("FAIL cannot change the user\n"); exit(1); }
      attack();
      printf("%d attacks, %d failures\n", checks, failures);
      exit(failures != 0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(holds(in("secret"), "secret") && holds(in("closed/file"), "file"));
  }
  printf("%s: %d checks, %d failures\n", argv[1], checks, failures);
  return failures != 0;
}
