// Room in a file, also with the split numbers of 32-bit programs.
// cc -O2 -static [-m32] linux_fallocate.c
#define _GNU_SOURCE
#define _FILE_OFFSET_BITS 64
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>
#define CHECK(x) do { if (!(x)) { printf("FALLOC failed at line %d: %s, errno %d\n", __LINE__, #x, errno); exit(1); } } while (0)

static void room(int fd) {
  struct stat s;
  CHECK(!fallocate(fd, 0, 4096, 8192) && !fstat(fd, &s) && s.st_size == 12288);
  char c = 1; CHECK(pread(fd, &c, 1, 12287) == 1 && !c);
  CHECK(!fallocate(fd, 0, 0, 100) && !fstat(fd, &s) && s.st_size == 12288);  // never shorter
  errno = 0; CHECK(fallocate(fd, 0, 0, -1) == -1 && errno == EINVAL);
  errno = 0; CHECK(fallocate(fd, 0, -4096, 4096) == -1 && errno == EINVAL);
  errno = 0; CHECK(fallocate(fd, 0, 0, 0) == -1 && errno == EINVAL);
  CHECK(!fstat(fd, &s) && s.st_size == 12288);
  close(fd);
}

int main(void) {
  char name[] = "/tmp/fallocXXXXXX"; int fd = mkstemp(name);
  CHECK(fd >= 0 && !unlink(name)); room(fd);
  fd = memfd_create("room", 0); CHECK(fd >= 0); room(fd);
  errno = 0; CHECK(fallocate(-1, 0, 0, 4096) == -1 && errno == EBADF);
  printf("FALLOC_OK %d bits\n", (int)sizeof(void *) * 8);
  return 0;
}
