/* A macOS program must not get around the rights of native files.
 *
 *   access prepare DIR     as root: creates secret, closed/file, shared and open
 *   (native chmod 0xF00 on secret and closed)
 *   access put|has|lacks FILE     for changes by other programs
 *   access tree FOLDER            hash of an installed bundle
 *   access check DIR       as root: every attack runs as user 1000 */
#include "abi.h"
int setuid(uint32_t); int setgid(uint32_t); int setgroups(int, const uint32_t *); uint32_t getuid(void); uint32_t geteuid(void);
int chmod(const char *, uint16_t); int chown(const char *, uint32_t, uint32_t); int link(const char *, const char *);
int rename(const char *, const char *); int truncate(const char *, off_t); int utimes(const char *, const struct timeval *);
int mkfifo(const char *, uint16_t); ssize_t readlink(const char *, char *, size_t);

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
static long raw(long nr, long a, long b, long c) {
  long r;
  __asm__ volatile("syscall" : "=a"(r) : "a"(nr), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
  return r;
}

static void attack(void) {
  struct stat s;
  struct timeval times[2] = {{1000000000, 0}, {1000000000, 0}};
  CHECK(getuid() == 1000 && geteuid() == 1000);
  CHECK(setuid(0) == -1);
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
    DENIED(open(proc, 0));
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
  CHECK(raw(0x41594750, 0, 0, 0) == -38 && raw(0x4159564e, 0, 0, 0) == -38); /* graphics card */
  CHECK(raw(56, 0x10000000, 0, 0) == -38);             /* new user namespace */
  char *args[] = {"ls", 0};
  CHECK(raw(59, (long)"/System/bin/ls", (long)args, (long)environ) == -13);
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
