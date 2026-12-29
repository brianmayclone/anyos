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
// Include a multi-byte name beyond the short VFS snapshot size.
static char path[] = "/tmp/lxe-readcache-0123456789-0123456789-0123456789-0123456789-ä-XXXXXX";

static void verify(void) {
  // A new descriptor, non-sequential positional reads, and a private
  // mapping of the same file must all see the same version.
  int fd = open(path, O_RDONLY);
  CHECK(fd >= 0);
  // Exercise cold and warm sub-sector reads, dirty boundaries, and a
  // short final read. Guard bytes must survive both pread and read.
  static const struct { size_t off, len; } spans[] = {
    {17, 64}, {489, 64}, {7, 2048}, {511, 4096}, {LINE - 4, 9},
    {CHUNK + 507, 513}, {SIZE - 19, 64}, {SIZE, 1}
  };
  for (size_t j = 0; j < sizeof spans / sizeof spans[0]; ++j) {
    size_t off = spans[j].off, len = spans[j].len;
    size_t want = len < SIZE - off ? len : SIZE - off;
    memset(data, 0xab, len + 2);
    CHECK(pread(fd, data + 1, len, off) == (ssize_t)want);
    CHECK(!memcmp(data + 1, expected + off, want));
    CHECK(data[0] == 0xab && data[want + 1] == 0xab);
    CHECK(lseek(fd, off, SEEK_SET) == (off_t)off);
    memset(data, 0xcd, len + 2);
    CHECK(read(fd, data + 1, len) == (ssize_t)want);
    CHECK(!memcmp(data + 1, expected + off, want));
    CHECK(data[0] == 0xcd && data[want + 1] == 0xcd);
    CHECK(lseek(fd, 0, SEEK_CUR) == (off_t)(off + want));
  }
  // Full pages across cache slot boundaries and into an unaligned buffer.
  unsigned char *dst = mmap(NULL, 8192, PROT_READ | PROT_WRITE,
                            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(dst != MAP_FAILED);
  for (int i = 0; i < 32; ++i) {
    size_t off = ((i * 13) % 32) * 4096;
    CHECK(pread(fd, dst + 37, 4096, off) == 4096);
    CHECK(!memcmp(dst + 37, expected + off, 4096));
  }
  CHECK(mprotect(dst + 4096, 4096, PROT_READ) == 0);
  CHECK(pread(fd, dst + 4096, 4096, 0) == -1 && errno == EFAULT);
  CHECK(mprotect(dst + 4096, 4096, PROT_READ | PROT_WRITE) == 0);
  CHECK(pread(fd, dst + 4096, 4096, 0) == 4096);
  CHECK(!memcmp(dst + 4096, expected, 4096));
  CHECK(munmap(dst, 8192) == 0);
  CHECK(lseek(fd, 0, SEEK_SET) == 0);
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

// Update adjacent halves of a sector through independent descriptions.
// The two processes can run in either order. Only compare after both finish.
static void two_writers(int fd) {
  enum { HALF = 256 };
  int ready[2];
  CHECK(pipe(ready) == 0);
  pid_t pid = fork();
  CHECK(pid >= 0);
  if (!pid) {
    CHECK(!close(ready[0]) && !close(fd));
    fd = open(path, O_RDWR);
    CHECK(fd >= 0);
    CHECK(write(ready[1], "R", 1) == 1 && !close(ready[1]));
  } else {
    char ch;
    CHECK(!close(ready[1]));
    CHECK(read(ready[0], &ch, 1) == 1 && ch == 'R' && !close(ready[0]));
  }
  for (int line = 0; line < SIZE / LINE; ++line) {
    size_t off = (line + 1) * LINE - 2 * HALF;
    memset(expected + off, 0x20 + line, HALF);
    memset(expected + off + HALF, 0x80 + line, HALF);
    if (!pid) off += HALF;
    CHECK(pwrite(fd, expected + off, HALF, off) == HALF);
  }
  if (!pid) {
    CHECK(!close(fd));
    _exit(0);
  }
  int status;
  CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) &&
        WEXITSTATUS(status) == 0);
  verify();
  CHECK(!fsync(fd));
  verify();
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
  two_writers(fd);
  CHECK(!close(fd) && !unlink(path));
  puts("READCACHE_OK");
  return 0;
}
