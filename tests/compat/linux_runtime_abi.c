// What managed runtimes such as Android's expect beyond a usual C program:
// a register of their own for each thread, memory at chosen low addresses,
// and a few single devices in a private file system. Needs root. Any other
// user, such as on a Linux host for comparison, skips the devices.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(e) do { if (!(e)) { printf("line %d: %s: %s\n", __LINE__, #e, strerror(errno)); return 1; } } while (0)
#define PAGE 4096ul
enum { SET_GS = 0x1001, GET_GS = 0x1004 };

static uint64_t gs(void) {
  uint64_t v;
  __asm__ volatile("movq %%gs:0, %0" : "=r"(v));
  return v;
}
static int own_register(uint64_t value, int rounds) {
  uint64_t cell = value, base = 0;
  CHECK(!syscall(SYS_arch_prctl, SET_GS, &cell));
  CHECK(!syscall(SYS_arch_prctl, GET_GS, &base) && base == (uint64_t)&cell);
  for (int i = 0; i < rounds; i++) {
    CHECK(gs() == value);
    if (i % 8 == 0) sched_yield();
  }
  return 0;
}
static void* thread(void* arg) { return (void*)(intptr_t)own_register((uintptr_t)arg, 20000); }
static int registers(void) {
  pthread_t t[8];
  for (uintptr_t i = 0; i < 8; i++) CHECK(!pthread_create(&t[i], NULL, thread, (void*)(i + 100)));
  CHECK(!own_register(7, 20000));
  for (int i = 0; i < 8; i++) {
    void* bad;
    CHECK(!pthread_join(t[i], &bad) && !bad);
  }
  static uint64_t kept = 42;
  CHECK(!syscall(SYS_arch_prctl, SET_GS, &kept));
  pid_t p = fork();
  if (!p) _exit(gs() == 42 ? 0 : 1);
  int status;
  CHECK(waitpid(p, &status, 0) == p && !status && gs() == 42);
  CHECK(syscall(SYS_arch_prctl, SET_GS, 1ul << 63) == -1 && errno == EPERM);
  CHECK(gs() == 42);
  return 0;
}

static int addresses(void) {
  int prot = PROT_READ | PROT_WRITE, flags = MAP_PRIVATE | MAP_ANONYMOUS;
  char* low = mmap(NULL, 16 * PAGE, prot, flags | MAP_32BIT, -1, 0);
  CHECK(low != MAP_FAILED && (uintptr_t)low + 16 * PAGE <= 1ul << 31);
  low[0] = 1;
  char* want = mmap(NULL, 4 * PAGE, prot, flags, -1, 0);
  CHECK(want != MAP_FAILED && !munmap(want, 4 * PAGE));
  char* got = mmap(want, 4 * PAGE, prot, flags, -1, 0);
  CHECK(got == want);  // A free address is taken even without MAP_FIXED.
  got[0] = 5;
  char* other = mmap(want, 4 * PAGE, prot, flags, -1, 0);
  CHECK(other != MAP_FAILED && other != want && got[0] == 5);
  CHECK(mmap(want + PAGE, PAGE, prot, flags | MAP_FIXED_NOREPLACE, -1, 0) == MAP_FAILED && errno == EEXIST);
  CHECK(got[0] == 5 && !munmap(want, 4 * PAGE));
  CHECK(mmap(want, PAGE, prot, flags | MAP_FIXED_NOREPLACE, -1, 0) == want && !munmap(want, PAGE));
  return 0;
}

static int calls(void) {
  // The fourth register is not an argument of the old faccessat.
  CHECK(!syscall(SYS_faccessat, AT_FDCWD, "/proc/self/status", R_OK, 0xdeadbeef));
  CHECK(syscall(SYS_faccessat, AT_FDCWD, "/missing", R_OK, 0xdeadbeef) == -1 && errno == ENOENT);
  long have = syscall(SYS_membarrier, 0, 0, 0);
  CHECK(have > 0 && have & 8 && have & 16);  // private expedited, and its registration
  CHECK(!syscall(SYS_membarrier, 16, 0, 0) && !syscall(SYS_membarrier, 8, 0, 0));
  char from[5000], to[5000] = {0};
  memset(from, 'x', sizeof from);
  struct iovec a = {to, sizeof to}, b[] = {{from, 10}, {from + 10, sizeof from - 10}};
  CHECK(process_vm_readv(getpid(), &a, 1, b, 2, 0) == sizeof from && !memcmp(from, to, sizeof to));
  struct iovec gone = {(void*)8, 8};
  CHECK(process_vm_readv(getpid(), &a, 1, &gone, 1, 0) == -1 && errno == EFAULT);
  char text[4096];
  int fd = open("/proc/self/status", O_RDONLY);
  ssize_t n = read(fd, text, sizeof text - 1);
  CHECK(fd >= 0 && n > 0 && !close(fd));
  text[n] = 0;
  CHECK(strstr(text, "\nTracerPid:\t0\n"));
  return 0;
}

static int touch(const char* path) {
  int fd = open(path, O_CREAT | O_WRONLY, 0600);
  return fd < 0 ? fd : close(fd);
}
static int devices(void* arg) {
  (void)arg;
  struct stat s;
  char data[64];
  CHECK(!mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL));
  CHECK(!mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID, NULL) && !chdir("/tmp"));
  CHECK(!mkdir("new", 0755) && !mkdir("old", 0755) && !mount("new", "new", NULL, MS_BIND | MS_REC, NULL));
  CHECK(!syscall(SYS_pivot_root, "/tmp", "old") && !chdir("/new"));
  CHECK(!touch("null") && !touch("zero") && !touch("random") && !touch("disk") && !mkdir("dir", 0755));
  CHECK(!mount("/old/dev/null", "null", NULL, MS_BIND, NULL));
  CHECK(!mount("/old/dev/zero", "zero", NULL, MS_BIND, NULL));
  CHECK(!mount("/old/dev/urandom", "random", NULL, MS_BIND, NULL));
  CHECK(mount("/old/dev/null", "dir", NULL, MS_BIND, NULL) == -1 && errno == ENOTDIR);
  /* A disk must never become reachable this way. */
  DIR* list = opendir("/old/dev");
  CHECK(list);
  for (struct dirent* e; (e = readdir(list));) {
    char name[300];
    snprintf(name, sizeof name, "/old/dev/%s", e->d_name);
    if (lstat(name, &s) || !S_ISBLK(s.st_mode)) continue;
    CHECK(mount(name, "disk", NULL, MS_BIND, NULL) == -1);
  }
  closedir(list);
  CHECK(mount("/old/dev/loop0", "disk", NULL, MS_BIND, NULL) == -1);
  CHECK(!stat("null", &s) && S_ISCHR(s.st_mode) && s.st_rdev == makedev(1, 3));
  int fd = open("null", O_RDWR);
  CHECK(fd >= 0 && !fstat(fd, &s) && S_ISCHR(s.st_mode) && write(fd, "x", 1) == 1 && !read(fd, data, 1) && !close(fd));
  memset(data, 1, sizeof data);
  fd = open("zero", O_RDONLY);
  CHECK(fd >= 0 && read(fd, data, sizeof data) == sizeof data && !data[0] && !data[63] && !close(fd));
  fd = open("random", O_RDONLY);
  CHECK(fd >= 0 && read(fd, data, sizeof data) == sizeof data && !close(fd));
  int sum = 0;
  for (int i = 0; i < 64; i++) sum |= data[i];
  CHECK(sum);
  CHECK(!umount2("null", 0) && !stat("null", &s) && S_ISREG(s.st_mode) && !s.st_size);
  return 0;
}
static int private_devices(void) {
  static char stack[65536] __attribute__((aligned(16)));
  pid_t p = clone(devices, stack + sizeof stack, CLONE_NEWNS | SIGCHLD, NULL);
  int status;
  CHECK(p > 0 && waitpid(p, &status, 0) == p && !status);
  struct stat s;
  CHECK(!stat("/dev/null", &s) && S_ISCHR(s.st_mode));
  return 0;
}

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0);
  if (registers() || addresses() || calls() || (!getuid() && private_devices())) return 1;
  puts("LXE_RUNTIME_ABI_OK");
  return 0;
}
