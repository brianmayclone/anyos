// Exercise app-private data, page sharing and denial of executable mappings.
// Build as an alternative bionic-probe in a private AXE test image only.
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/vfs.h>
#include <unistd.h>

static void fail(int line) {
  char msg[72];
  int n = snprintf(msg, sizeof msg, "AXE_DATA_FAIL line=%d\n", line);
  write(1, msg, n);
  _exit(1);
}
#define CHECK(x) do { if (!(x)) fail(__LINE__); } while (0)

__attribute__((force_align_arg_pointer)) void _start(void) {
  const char path[] = "/data/user/0/org.anyos.test/session+=.db";
  int fd = open(path, O_CREAT | O_EXCL | O_RDWR, 0600);
  CHECK(fd >= 3);
  CHECK(open(path, O_CREAT | O_EXCL | O_RDWR, 0600) < 0);
  CHECK(open("/data/user/0/org.anyos.test/../other", O_CREAT | O_RDWR, 0600) < 0);
  CHECK(ftruncate(fd, 32768) == 0);
  int other = open(path, O_RDWR);
  CHECK(other >= 3 && other != fd);
  struct statfs fs;
  CHECK(statfs("/data", &fs) == 0 && fs.f_bsize > 0 && fs.f_bfree < fs.f_blocks);
  CHECK(statfs("/System", &fs) < 0);
  int route = open(path, O_PATH);
  CHECK(route >= 3);
  char link[64], dest[96];
  snprintf(link, sizeof link, "/proc/self/fd/%d", route);
  CHECK(readlink(link, dest, sizeof dest) == sizeof path - 1);
  CHECK(!memcmp(dest, path, sizeof path - 1));
  CHECK(close(route) == 0);
  struct flock lock = {.l_type=F_WRLCK, .l_whence=SEEK_SET, .l_len=16};
  CHECK(fcntl(fd, F_SETLK, &lock) == 0);
  CHECK(fcntl(other, F_SETLK, &lock) < 0);
  lock.l_type = F_UNLCK;
  CHECK(fcntl(fd, F_SETLK, &lock) == 0);
  lock.l_type = F_WRLCK;
  CHECK(fcntl(other, F_SETLK, &lock) == 0);
  volatile int *a = mmap(NULL, 4, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, fd, 0);
  volatile int *b = mmap(NULL, 32768, PROT_READ | PROT_WRITE, MAP_SHARED, other, 0);
  CHECK(a != MAP_FAILED && b != MAP_FAILED && a != b);
  CHECK(mmap(NULL, 4, PROT_READ | PROT_EXEC, MAP_SHARED, fd, 0) == MAP_FAILED);
  CHECK(mprotect((void *)a, 4096, PROT_READ | PROT_EXEC) < 0);
  *a = 846;
  CHECK(*b == 846);
  CHECK(close(fd) == 0 && close(other) == 0 && unlink(path) == 0);
  *b = 699;
  CHECK(*a == 699);
  CHECK(munmap((void *)a, 4) == 0 && munmap((void *)b, 32768) == 0);
  const char done[] = "AXE_DATA_OK private locks shared pages noexec\n";
  write(1, done, sizeof done - 1);
  _exit(0);
}
