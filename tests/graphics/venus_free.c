/* Memory of a virtual card goes back while programs run: a Linux program that
 * uses the kernel calls of docs/graphics-api.md directly.
 * gcc -O2 -static -pthread tests/graphics/venus_free.c -o venus_free
 * venus_free FILE: FILE holds 16 MiB in which every word is its own number and
 * that nobody has read since the start, so that the disk driver gets our pages.
 * venus_free hold N: the end of a program that still has N blocks.
 * venus_free next N M: another one that wants M blocks starts right after it. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { OPEN, CLOSE, MAP, CONTROL, FREE = 8, SIZE = 4 << 20, WORDS = SIZE / 4, PAGE = 4096 };
#define CHECK(ok) do { if (!(ok)) { printf("FREE FAIL line %d: %s, errno %d\n", __LINE__, #ok, errno); _exit(1); } } while (0)

static uint64_t gpu(int op, uint64_t instance, uint64_t a, uint64_t b, uint64_t c) {
  return syscall(0x4159564e, a, b, c, instance, op, 0);
}
static uint32_t *map(uint64_t in, uint32_t size, uint32_t *id) { return (void *)gpu(MAP, in, size, (uintptr_t)id, 0); }
static int give(uint64_t in, volatile void *at, uint32_t id) { return gpu(FREE, in, (uintptr_t)at, id, 0) == 1; }
static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
static uint64_t start(void) {
  uint64_t in = gpu(OPEN, 0, 0, 0, 0);
  CHECK(in != 0);
  return in;
}

static __thread sigjmp_buf out;
static __thread int armed;
static void fault(int sig) {
  if (!armed) { signal(sig, SIG_DFL); return; }
  siglongjmp(out, 1);
}
static int readable(volatile uint32_t *at) {
  armed = 1;
  int ok = !sigsetjmp(out, 1);
  if (ok) (void)*at;
  armed = 0;
  return ok;
}

/* More than the window of the card, one after the other. */
static double mapping, giving;
static void many(uint64_t in, int count, uint32_t mark) {
  for (int i = 0; i < count; i++) {
    double from = now();
    uint32_t id, *at = map(in, SIZE, &id);
    mapping += now() - from;
    CHECK(at != 0);
    for (int w = 0; w < WORDS; w += PAGE / 4) {
      CHECK(at[w] == 0);
      at[w] = mark + i;
    }
    for (int w = 0; w < WORDS; w += PAGE / 4) CHECK(at[w] == mark + i);
    from = now();
    CHECK(give(in, at, id));
    giving += now() - from;
  }
}

static void refused(uint64_t in) {
  uint64_t other = start();
  uint32_t id, id2, *at = map(in, SIZE, &id), *at2 = map(in, SIZE, &id2);
  CHECK(at && at2);
  CHECK(!give(in, at + PAGE / 4, id) && !give(in, at2, id) && !give(in, 0, id));
  CHECK(!give(in, at, id + 1000) && !give(other, at, id) && !give(in + 1000, at, id));
  /* A ring uses its memory until it is gone. */
  uint32_t n = 65536, ring[35] = {188, 0, 0x5000, 0, 1, 0, 1000384000, 1, 0, 1000384006, 0, 0, 3000000, 0, id,
      0, 0, n + 196, 0, 1000000, 0, 0, 0, 64, 0, 128, 0, 192, 0, n, 0, n + 192, 0, 4, 0};
  uint32_t end[4] = {189, 0, 0x5000, 0};
  CHECK(gpu(CONTROL, in, (uintptr_t)ring, sizeof ring, 0) == 1);
  CHECK(!give(in, at, id));
  at[0] = 0;
  CHECK(gpu(CONTROL, in, (uintptr_t)end, sizeof end, 0) == 1);
  CHECK(give(in, at, id));
  CHECK(!readable(at));
  CHECK(!give(in, at, id));
  CHECK(at2[0] == 0 && give(in, at2, id2));
  CHECK(gpu(CLOSE, other, 0, 0, 0) == 1);
  puts("FREE wrong and repeated calls are refused");
}

/* The program has taken out or moved parts itself. */
static void parts(uint64_t in) {
  for (int i = 0; i < 8; i++) {
    uint32_t id, *at = map(in, SIZE, &id);
    CHECK(at != 0);
    at[5 * PAGE / 4] = 77;
    if (i % 2) {
      CHECK(!munmap((char *)at + 5 * PAGE, 3 * PAGE));
    } else {
      uint32_t *moved = mremap((char *)at + 5 * PAGE, PAGE, PAGE, MREMAP_MAYMOVE | MREMAP_FIXED,
          mmap(0, PAGE, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
      if (moved == MAP_FAILED) CHECK(!munmap((char *)at + 5 * PAGE, PAGE));
      else CHECK(*moved == 77); /* a copy */
    }
    CHECK(!give(in, at, id)); /* the place stays reserved */
    CHECK(!give(in, at, id));
    CHECK(!readable(at) && !readable(at + WORDS - 1));
  }
  /* Something else lies there by now. */
  uint32_t id, *at = map(in, SIZE, &id);
  CHECK(at != 0 && !munmap(at, SIZE));
  CHECK(mmap(at, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == at);
  for (int w = 0; w < WORDS; w += PAGE / 4) at[w] = w + 1;
  CHECK(!give(in, at, id));
  for (int w = 0; w < WORDS; w += PAGE / 4) CHECK(at[w] == (uint32_t)w + 1);
  CHECK(!munmap(at, SIZE));
  puts("FREE incomplete memory is not given to others");
}

static void files(uint64_t in, const char *name) {
  uint32_t id, *at = map(in, SIZE, &id), *plain = malloc(SIZE);
  int from = open(name, O_RDONLY), to = open("/venus-copy", O_RDWR | O_CREAT | O_TRUNC, 0600);
  CHECK(at && plain && from >= 0 && to >= 0);
  for (int part = 0; part < 4; part++) {
    for (int done = 0; done < SIZE;) {
      ssize_t n = read(from, (char *)at + done, SIZE - done);
      CHECK(n > 0);
      done += n;
    }
    for (int w = 0; w < WORDS; w++) CHECK(at[w] == (uint32_t)(part * WORDS + w));
    for (int w = 0; w < WORDS; w++) at[w] = ~at[w];
    CHECK(write(to, at, SIZE) == SIZE);
  }
  CHECK(!fsync(to));
  for (int part = 0; part < 4; part++) {
    CHECK(pread(to, plain, SIZE, (off_t)part * SIZE) == SIZE);
    for (int w = 0; w < WORDS; w++) CHECK(plain[w] == ~(uint32_t)(part * WORDS + w));
  }
  CHECK(give(in, at, id));
  close(from);
  close(to);
  unlink("/venus-copy");
  free(plain);
  puts("FREE files are read and written directly in the window");
}

/* Two threads keep using memory while it is given back. Another program gets
 * the place at once and must never see anything of theirs. */
static _Atomic(uint32_t *) target;
static atomic_int stopped;
static const char *file;
static void *writer(void *unused) {
  volatile uint32_t *at = target;
  armed = 1;
  if (!sigsetjmp(out, 1))
    for (uint32_t w = 0;; w = (w + 1021) % WORDS) at[w] = 0xdeadbeef;
  armed = 0;
  stopped++;
  return unused;
}
static void *reader(void *unused) {
  volatile uint32_t *at = target;
  while (readable(at)) {}
  stopped++;
  return unused;
}
static void *file_reader(void *unused) {
  int f = open(file, O_RDONLY);
  CHECK(f >= 0);
  ssize_t n;
  while ((n = pread(f, target, SIZE, 4096)) == SIZE) {}
  CHECK(n >= 0 || errno == EFAULT || errno == EIO);
  close(f);
  return unused;
}
/* The kernel itself writes into the memory while it goes away. The read is
 * refused and the program goes on. */
static void file_race(int rounds) {
  for (int i = 0; i < rounds; i++) {
    pid_t p = fork();
    CHECK(p >= 0);
    if (!p) {
      uint64_t in = start();
      uint32_t id;
      pthread_t t;
      target = map(in, SIZE, &id);
      CHECK(target != 0 && !pthread_create(&t, 0, file_reader, 0));
      usleep(300 + i % 7 * 700);
      CHECK(give(in, target, id));
      CHECK(!pthread_join(t, 0) && !readable(target));
      many(in, 4, 1);
      _exit(0);
    }
    int status;
    CHECK(waitpid(p, &status, 0) == p && status == 0);
  }
  printf("FREE %d times during a file read\n", rounds);
}
static void race(int rounds) {
  int go[2], back[2];
  CHECK(!pipe(go) && !pipe(back));
  pid_t other = fork();
  CHECK(other >= 0);
  char c;
  if (!other) {
    close(go[1]);
    uint64_t in = start();
    CHECK(write(back[1], "r", 1) == 1);
    while (read(go[0], &c, 1) == 1) {
      uint32_t id[4], *at[4];
      for (int i = 0; i < 4; i++) CHECK((at[i] = map(in, SIZE, &id[i])) != 0);
      for (double until = now() + 3; now() < until;)
        for (int i = 0; i < 4; i++)
          for (int w = 0; w < WORDS; w += 64) CHECK(at[i][w] == 0);
      for (int i = 0; i < 4; i++) CHECK(give(in, at[i], id[i]));
      CHECK(write(back[1], "d", 1) == 1);
    }
    _exit(0);
  }
  close(go[0]);
  uint64_t in = start();
  CHECK(read(back[0], &c, 1) == 1);
  for (int i = 0; i < rounds; i++) {
    uint32_t id;
    pthread_t a, b;
    target = map(in, SIZE, &id);
    CHECK(target != 0);
    stopped = 0;
    CHECK(!pthread_create(&a, 0, writer, 0) && !pthread_create(&b, 0, reader, 0));
    usleep(300 + i % 7 * 700);
    CHECK(give(in, target, id));
    CHECK(write(go[1], "g", 1) == 1 && read(back[0], &c, 1) == 1);
    CHECK(!pthread_join(a, 0) && !pthread_join(b, 0) && stopped == 2);
  }
  close(go[1]);
  int status;
  CHECK(waitpid(other, &status, 0) == other && status == 0);
  CHECK(gpu(CLOSE, in, 0, 0, 0) == 1);
  printf("FREE %d times under two busy threads\n", rounds);
}

/* Programs end at any point, with some memory given back and some not. */
static void ends(int rounds) {
  for (int i = 0; i < rounds; i++) {
    pid_t p = fork();
    CHECK(p >= 0);
    if (!p) {
      uint64_t in = start();
      uint32_t kept;
      for (int n = 0; n < 8; n++) CHECK(map(in, SIZE, &kept) != 0);
      for (;;) many(in, 1, 0xabcd0000);
    }
    usleep(4000 + i * 1733 % 23000);
    kill(p, SIGKILL);
    int status;
    CHECK(waitpid(p, &status, 0) == p && WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL);
  }
  printf("FREE %d programs ended in the middle\n", rounds);
}

/* A program is killed that has many blocks. How long does another one wait
 * that wants memory at that moment? */
static void hold(int count) {
  uint64_t in = start();
  int ready[2];
  char ok;
  CHECK(!pipe(ready));
  double from = now();
  pid_t p = fork();
  CHECK(p >= 0);
  if (!p) {
    uint64_t own = start();
    uint32_t id;
    for (int n = 0; n < count; n++) {
      uint32_t *at = map(own, 1 << 20, &id);
      CHECK(at != 0);
      *at = n;
    }
    CHECK(write(ready[1], "", 1) == 1);
    for (;;) pause();
  }
  CHECK(read(ready[0], &ok, 1) == 1);
  double got = now() - from, worst = 0;
  kill(p, SIGKILL);
  from = now();
  while (now() - from < 5000) {
    double one = now();
    many(in, 1, 1);
    if (now() - one > worst) worst = now() - one;
  }
  CHECK(waitpid(p, 0, 0) == p);
  printf("FREE hold %d blocks, %.2f ms each, after the end others wait up to %.0f ms\n", count, got / count, worst);
}

/* A program with many blocks is killed and the next one starts at once. */
static void next(int old, int new) {
  int ready[2];
  char ok;
  CHECK(!pipe(ready));
  pid_t p = fork();
  CHECK(p >= 0);
  if (!p) {
    uint64_t own = start();
    uint32_t id;
    for (int n = 0; n < old; n++) CHECK(map(own, 1 << 20, &id) != 0);
    CHECK(write(ready[1], "", 1) == 1);
    for (;;) pause();
  }
  CHECK(read(ready[0], &ok, 1) == 1);
  kill(p, SIGKILL);
  CHECK(waitpid(p, 0, 0) == p);
  double from = now(), worst = 0;
  uint64_t in = start();
  uint32_t id;
  for (int n = 0; n < new; n++) {
    double one = now();
    CHECK(map(in, 1 << 20, &id) != 0);
    if (now() - one > worst) worst = now() - one;
  }
  printf("FREE next: %d blocks after a program with %d, %.0f ms, the slowest %.0f ms\n", new, old, now() - from, worst);
}

int main(int argc, char **argv) {
  CHECK(argc > 1);
  if (argc > 3) {
    next(atoi(argv[2]), atoi(argv[3]));
    return 0;
  }
  if (argc > 2) {
    hold(atoi(argv[2]));
    return 0;
  }
  file = argv[1];
  setvbuf(stdout, 0, _IOLBF, 0);
  signal(SIGSEGV, fault);
  signal(SIGBUS, fault);
  uint64_t in = start();
  files(in, file);
  many(in, 1500, 1);
  printf("FREE 1500 times 4 MiB, %.3f ms to get and %.3f ms to give back\n", mapping / 1500, giving / 1500);
  refused(in);
  parts(in);
  pid_t p = fork();
  CHECK(p >= 0);
  if (!p) { many(start(), 700, 0x20000000); _exit(0); }
  many(in, 700, 0x10000000);
  int status;
  CHECK(waitpid(p, &status, 0) == p && status == 0);
  puts("FREE two programs at the same time");
  race(60);
  file_race(40);
  ends(60);
  many(in, 100, 1);
  puts("FREE PASS");
}
