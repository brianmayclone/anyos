// Repeated reads must observe both write-back and direct sector updates.
// Build statically, then run with "lxe run /opt/readcache".
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test)                                                            \
  do {                                                                         \
    if (!(test)) {                                                             \
      fprintf(stderr, "readcache failed line=%d errno=%d\n", __LINE__, errno);  \
      _exit(1);                                                                \
    }                                                                          \
  } while (0)

enum { LINE = 64 * 1024, CHUNK = 4 * LINE, SIZE = 8 * CHUNK };
static unsigned char expected[SIZE], data[CHUNK];
static char path[] = "/tmp/lxe-readcache-XXXXXX";

static void verify(void) {
  // A new descriptor, non-sequential positional reads, and a private
  // mapping of the same file must all see the same version.
  int fd = open(path, O_RDONLY);
  CHECK(fd >= 0);
  for (int i = 0; i < SIZE; i += CHUNK) {
    size_t off = (i * 3) % SIZE;
    CHECK(pread(fd, data, CHUNK, off) == CHUNK);
    CHECK(!memcmp(data, expected + off, CHUNK));
  }
  CHECK(lseek(fd, 0, SEEK_CUR) == 0);
  unsigned char *p = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0);
  CHECK(p != MAP_FAILED && !memcmp(p, expected, SIZE));
  p[LINE] ^= 0xff;
  CHECK(munmap(p, SIZE) == 0 && close(fd) == 0);
}

int main(void) {
  int fd = mkstemp(path);
  CHECK(fd >= 0);
  for (int i = 0; i < SIZE; ++i)
    expected[i] = (i * 71 + (i >> 10)) & 255;
  for (int i = 0; i < SIZE; i += CHUNK)
    CHECK(write(fd, expected + i, CHUNK) == CHUNK);
  CHECK(!fsync(fd));
  verify();
  verify();

  // Straddle both a sector and a cache line with a buffered write.
  memset(expected + LINE - 3, 0xc3, 7);
  CHECK(pwrite(fd, expected + LINE - 3, 7, LINE - 3) == 7);
  verify();

  // A streaming write can span multiple entries and stop in a partial one.
  const int off = CHUNK + 512;
  memset(expected + off, 0x5a, CHUNK);
  CHECK(pwrite(fd, expected + off, CHUNK, off) == CHUNK);
  verify();
  CHECK(!fsync(fd));

  // Exercise concurrent pins, and verify that private writes from one
  // process never change another mapping or the cached backing bytes.
  pid_t pid = fork();
  CHECK(pid >= 0);
  verify();
  if (!pid)
    _exit(0);
  int status;
  CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) &&
        WEXITSTATUS(status) == 0);
  CHECK(!close(fd) && !unlink(path));
  puts("READCACHE_OK");
  return 0;
}
