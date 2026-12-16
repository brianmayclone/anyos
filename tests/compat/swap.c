#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/sysinfo.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test)                                                            \
  do {                                                                         \
    if (!(test)) {                                                             \
      fprintf(stderr, "swap failed line %d errno %d\n", __LINE__, errno);      \
      return 1;                                                                \
    }                                                                          \
  } while (0)
#define PAGE 4096UL
static unsigned long swap_used(void) {
  struct sysinfo info;
  if (sysinfo(&info) != 0 || !info.totalswap)
    return ~0UL;
  return (info.totalswap - info.freeswap) * info.mem_unit / PAGE;
}
static unsigned char pattern(size_t i) {
  return (unsigned char)((i * 17 + i / PAGE * 73 + 33) % 251);
}
int main(int argc, char **argv) {
  const unsigned long base = swap_used();
  CHECK(base != ~0UL);
  if (argc > 1 && strcmp(argv[1], "pressure") == 0) {
    struct sysinfo info;
    CHECK(sysinfo(&info) == 0);
    const size_t free_bytes = info.freeram * info.mem_unit;
    CHECK(free_bytes > 128UL * 1024 * 1024 && free_bytes < 800UL * 1024 * 1024);
    size_t len = (free_bytes - 63UL * 1024 * 1024) & ~(PAGE - 1);
    volatile unsigned char *p = mmap(NULL, len, PROT_READ | PROT_WRITE,
                                     MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    for (size_t i = 0; i < len; i += PAGE)
      p[i] = pattern(i);
    unsigned long used = swap_used();
    printf("PRESSURE pages=%zu swap=%lu\n", len / PAGE, used - base);
    CHECK(used > base);
    for (size_t i = 0; i < len; i += PAGE)
      CHECK(p[i] == pattern(i));
    CHECK(munmap((void *)p, len) == 0);
    CHECK(swap_used() == base);
    puts("PRESSURE_OK");
    return 0;
  }
  const size_t n = 64;
  unsigned char *p = mmap(NULL, n * PAGE, PROT_READ | PROT_WRITE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(p != MAP_FAILED);
  for (size_t i = 0; i < n * PAGE; i++)
    p[i] = pattern(i);
  CHECK(madvise(p, n * PAGE, MADV_PAGEOUT) == 0);
  printf("SWAP_OUT=%lu\n", swap_used() - base);
  CHECK(swap_used() == base + n);
  unsigned char resident[64];
  CHECK(mincore(p, n * PAGE, resident) == 0);
  for (int i = 0; i < 64; i++)
    CHECK(!resident[i]);
  pid_t pid = fork();
  CHECK(pid >= 0);
  if (!pid) {
    for (size_t i = 0; i < 4 * PAGE; i++)
      CHECK(p[i] == pattern(i));
    memset(p, 0, 4 * PAGE);
    _exit(0);
  }
  int status;
  CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) &&
        WEXITSTATUS(status) == 0);
  for (size_t i = 0; i < n * PAGE; i++)
    CHECK(p[i] == pattern(i));
  for (int retry = 0; retry < 100 && swap_used() != base; retry++)
    usleep(10000);
  CHECK(swap_used() == base);
  CHECK(madvise(p, n * PAGE, MADV_PAGEOUT) == 0);
  CHECK(swap_used() == base + n);
  // Discard one swapped and one resident page, retaining the VMA.
  CHECK(p[PAGE] == pattern(PAGE));
  CHECK(madvise(p + PAGE, 2 * PAGE, MADV_DONTNEED) == 0);
  CHECK(swap_used() == base + n - 2);
  for (size_t i = PAGE; i < 3 * PAGE; ++i)
    CHECK(p[i] == 0);
  CHECK(munmap(p + PAGE, 62 * PAGE) == 0 && swap_used() == base + 2);
  CHECK(munmap(p, PAGE) == 0 && munmap(p + 63 * PAGE, PAGE) == 0);
  CHECK(swap_used() == base);
  puts("SWAP_OK");
}
