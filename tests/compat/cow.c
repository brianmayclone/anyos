#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test)                                                            \
  do {                                                                         \
    if (!(test)) {                                                             \
      fprintf(stderr, "cow failed pid=%d line=%d errno=%d\n", (int)getpid(),   \
              __LINE__, errno);                                                \
      _exit(1);                                                                \
    }                                                                          \
  } while (0)

enum { PAGE = 4096, PAGES = 64, SIZE = PAGE * PAGES };

static void wait_ok(pid_t pid) {
  int status;
  CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) &&
        WEXITSTATUS(status) == 0);
}

static unsigned char pattern(size_t i) {
  return (unsigned char)((i * 13 + (i / PAGE) * 41 + 17) % 251);
}

static void check_shared(void) {
  // Above the private demand-mapping threshold. An untouched page must
  // become visible to the parent even if first written by its grandchild.
  const size_t size = 16 * 1024 * 1024;
  volatile unsigned char *anon = mmap(NULL, size, PROT_READ | PROT_WRITE,
                                      MAP_SHARED | MAP_ANONYMOUS, -1, 0);
  CHECK(anon != MAP_FAILED);
  anon[0] = 42;

  char path[] = "/tmp/lxe-shared-XXXXXX";
  int fd = mkstemp(path);
  CHECK(fd >= 0);
  static unsigned char empty[3 * PAGE];
  CHECK(write(fd, empty, sizeof(empty)) == sizeof(empty));
  volatile unsigned char *file =
      mmap(NULL, sizeof(empty), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  CHECK(file != MAP_FAILED);
  pid_t child = fork();
  CHECK(child >= 0);
  if (!child) {
    CHECK(anon[0] == 42 && !anon[size - 1]);
    anon[0] = 43;
    CHECK(munmap((void *)(file + PAGE), PAGE) == 0);
    file[2 * PAGE + 3] = 0x7b;
    CHECK(msync((void *)(file + 2 * PAGE), PAGE, MS_SYNC) == 0);
    pid_t grandchild = fork();
    CHECK(grandchild >= 0);
    if (!grandchild) {
      CHECK(anon[0] == 43 && file[2 * PAGE + 3] == 0x7b);
      anon[size - 1] = 0xab;
      file[0] = 0x67;
      CHECK(munmap((void *)file, PAGE) == 0);
      _exit(0);
    }
    wait_ok(grandchild);
    CHECK(anon[size - 1] == 0xab && file[0] == 0x67);
    CHECK(munmap((void *)anon, size) == 0);
    _exit(0);
  }
  wait_ok(child);
  CHECK(anon[0] == 43 && anon[size - 1] == 0xab);
  CHECK(!file[PAGE] && file[2 * PAGE + 3] == 0x7b && file[0] == 0x67);
  CHECK(pread(fd, empty, sizeof(empty), 0) == sizeof(empty));
  CHECK(empty[0] == 0x67 && empty[2 * PAGE + 3] == 0x7b && !empty[PAGE]);
  CHECK(munmap((void *)file, sizeof(empty)) == 0);
  CHECK(munmap((void *)anon, size) == 0);
  CHECK(close(fd) == 0);
  CHECK(unlink(path) == 0);
  puts("FORK_SHARED_OK");
}

int main(void) {
  unsigned char *p = mmap(NULL, SIZE, PROT_READ | PROT_WRITE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(p != MAP_FAILED);
  for (size_t i = 0; i < SIZE; ++i)
    p[i] = pattern(i);

  int pipefd[2];
  CHECK(pipe(pipefd) == 0);
  pid_t child = fork();
  CHECK(child >= 0);
  if (!child) {
    // Trigger a kernel-mode write across two still-shared pages.
    unsigned char msg[] = {0xfc, 0xfd, 0xfe, 0xff};
    CHECK(write(pipefd[1], msg, sizeof(msg)) == sizeof(msg));
    CHECK(read(pipefd[0], p + PAGE - 2, sizeof(msg)) == sizeof(msg));
    CHECK(memcmp(p + PAGE - 2, msg, sizeof(msg)) == 0);
    memset(p + 2 * PAGE, 0xfb, PAGE);

    // Clone both privately modified pages and still-shared pages again.
    pid_t grandchild = fork();
    CHECK(grandchild >= 0);
    if (!grandchild) {
      CHECK(memcmp(p + PAGE - 2, msg, sizeof(msg)) == 0);
      CHECK(p[2 * PAGE] == 0xfb);
      for (size_t i = 3 * PAGE; i < SIZE; ++i)
        CHECK(p[i] == pattern(i));
      memset(p, 0, SIZE);
      CHECK(munmap(p + PAGE, SIZE - 2 * PAGE) == 0);
      _exit(0);
    }
    wait_ok(grandchild);
    CHECK(memcmp(p + PAGE - 2, msg, sizeof(msg)) == 0);
    CHECK(p[2 * PAGE] == 0xfb);
    for (size_t i = 3 * PAGE; i < SIZE; ++i)
      CHECK(p[i] == pattern(i));
    CHECK(munmap(p, SIZE) == 0);
    _exit(0);
  }
  wait_ok(child);
  close(pipefd[0]);
  close(pipefd[1]);

  // Every original byte must survive both writers, unmap and exit.
  for (size_t i = 0; i < SIZE; ++i)
    CHECK(p[i] == pattern(i));
  for (size_t i = 0; i < SIZE; i += PAGE)
    p[i] = 0xff;
  for (size_t i = 0; i < SIZE; i += PAGE)
    CHECK(p[i] == 0xff);
  CHECK(munmap(p, SIZE) == 0);
  check_shared();
  puts("COW_OK");
  return 0;
}
