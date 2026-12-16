// cc -O2 -static tests/compat/sched.c -o <rootfs>/opt/sched
// Run with "lxe run /opt/sched". Compare elapsed times on the same VM setup.
// Add "stress" for 60 forks, 32 concurrent children and 1,440 MiB of mmap churn.
// Times are observations only. Check correctness independently of host load.
#define _GNU_SOURCE
#include <errno.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CHECK(test)                                                            \
  do {                                                                         \
    if (!(test)) {                                                             \
      fprintf(stderr, "sched failed pid=%d line=%d errno=%d\n", (int)getpid(), \
              __LINE__, errno);                                                \
      _exit(1);                                                                \
    }                                                                          \
  } while (0)

static long ms(void) {
  struct timespec now;
  CHECK(clock_gettime(CLOCK_MONOTONIC, &now) == 0);
  return now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static uint64_t burn(void) {
  // Read the seed on each call to prevent folding repeated runs.
  static volatile uint64_t seed = 33;
  uint64_t a = seed;
  for (size_t i = 0; i < 5000000; ++i)
    a = (a + 39) * 435 + (a >> 16);
  return a;
}

static void yields(int count) {
  for (int i = 0; i < count; ++i)
    CHECK(sched_yield() == 0);
}

// Parent pages must remain intact while children write their own copies.
// Anonymous scratch pages must be zeroed even after heavy frame reuse.
static void exercise_mapping(unsigned id, volatile uint32_t *p) {
  for (unsigned round = 0; round < 3; ++round) {
    unsigned previous = round ? (id << 20) | ((round - 1) << 16) : 0;
    unsigned stamp = (id << 20) | (round << 16);
    for (unsigned i = 0; i < 512; ++i) {
      CHECK(p[i * 1024] == (previous | i));
      p[i * 1024] = stamp | i;
      if (!(i & 15))
        yields(1);
    }
    volatile uint32_t *q = mmap(NULL, 8 << 20, PROT_READ | PROT_WRITE,
                                 MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
    CHECK(q != MAP_FAILED);
    for (unsigned i = 0; i < 2048; ++i) {
      CHECK(q[i * 1024] == 0);
      q[i * 1024] = stamp | i;
      if (!(i & 127))
        yields(1);
    }
    for (unsigned i = 0; i < 2048; ++i)
      CHECK(q[i * 1024] == (stamp | i));
    CHECK(munmap((void *)q, 8 << 20) == 0);
  }
  _exit(0);
}

static void stress(void) {
  volatile uint32_t *p = mmap(NULL, 2 << 20, PROT_READ | PROT_WRITE,
                               MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
  CHECK(p != MAP_FAILED);
  for (unsigned i = 0; i < 512; ++i)
    p[i * 1024] = i;
  for (unsigned n = 4; n <= 32; n *= 2) {
    long start = ms();
    pid_t children[32];
    for (unsigned i = 0; i < n; ++i) {
      children[i] = fork();
      CHECK(children[i] >= 0);
      if (!children[i])
        exercise_mapping(i + 1, p);
    }
    for (unsigned i = 0; i < n; ++i) {
      int status;
      CHECK(waitpid(children[i], &status, 0) == children[i]);
      CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    }
    for (unsigned i = 0; i < 512; ++i)
      CHECK(p[i * 1024] == i);
    printf("SCHED_CHILDREN=%u elapsed_ms=%ld\n", n, ms() - start);
    fflush(stdout);
  }
  CHECK(munmap((void *)p, 2 << 20) == 0);
}

int main(int argc, char **argv) {
  unsigned cpu = UINT32_MAX, node = UINT32_MAX;
  cpu_set_t online;
  CPU_ZERO(&online);
  CHECK(sched_getaffinity(0, sizeof(online), &online) == 0);
  CHECK(syscall(SYS_getcpu, &cpu, &node, 0) == 0);
  CHECK(cpu < CPU_SETSIZE && CPU_ISSET(cpu, &online) && node < 64);
  CHECK(syscall(SYS_getcpu, NULL, NULL, 0) == 0);
  printf("GETCPU_OK cpu=%u node=%u\n", cpu, node);
  if (argc == 2 && !strcmp(argv[1], "stress"))
    stress();
  puts("SCHED_START");
  fflush(stdout);
  uint64_t expected = burn();
  for (int i = 0; i < 3; ++i) {
    long a = ms();
    yields(300);
    long b = ms();
    CHECK(burn() == expected);
    long c = ms();
    printf("SCHED_RUN=%d yield300_ms=%ld burn_ms=%ld\n", i, b - a, c - b);
    fflush(stdout);
  }

  pid_t children[3];
  long start = ms();
  for (int i = 0; i < 3; ++i) {
    children[i] = fork();
    CHECK(children[i] >= 0);
    if (!children[i]) {
      yields(200);
      _exit(burn() == expected ? 0 : 1);
    }
  }
  yields(200);
  for (int i = 0; i < 3; ++i) {
    int status;
    CHECK(waitpid(children[i], &status, 0) == children[i]);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
  }
  printf("SCHED_PARALLEL_MS=%ld\nSCHED_DONE\n", ms() - start);
  return 0;
}
