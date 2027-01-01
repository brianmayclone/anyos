/* The Vulkan test as a native program of anyOS: opens /Libraries/libvulkan.so
 * the way libs/dynlink does and hands its one function to vulkan_probe/probe.c.
 * Before that it checks sleeping on a word in memory (call 526). */
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

long _syscall(long number, long a, long b, long c, long d, long e);
enum { DLL_LOAD = 80, UPTIME_MS = 35, SLEEP = 8, WORD = 526, WAIT = 0, WAKE = 1, CHANGED = 0, TIME_OVER = 1 };
#define FOREVER 0xffffffffL

static uint64_t cycles(void) { return __builtin_ia32_rdtsc(); }
int clock_gettime(clockid_t clock, struct timespec *out) {
  static double rate;
  if (!rate) {
    uint32_t from = _syscall(UPTIME_MS, 0, 0, 0, 0, 0);
    uint64_t start = cycles();
    _syscall(SLEEP, 100, 0, 0, 0, 0);
    rate = (double)(cycles() - start) / ((uint32_t)_syscall(UPTIME_MS, 0, 0, 0, 0, 0) - from);
  }
  double ms = cycles() / rate;
  out->tv_sec = (long)(ms / 1000);
  out->tv_nsec = (long)((ms - out->tv_sec * 1000.0) * 1e6);
  return 0;
}
static double now(void) {
  struct timespec t;
  clock_gettime(0, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

/* The console of the small test image must not end. With an argument, the
 * program runs in a terminal and ends. */
static int in_terminal;
static void finish(int code) {
  if (in_terminal) exit(code);
  for (;;) _syscall(SLEEP, 1000, 0, 0, 0, 0);
}

static void fail(const char *what, long code) {
  printf("PROBE FAIL %s (%ld)\n", what, code);
  finish(1);
}

/* ---- A word in memory ---- */

static uint32_t turn;
enum { TURNS = 20000 };
static long word(void *at, long op, long value, long ms) { return _syscall(WORD, (long)at, op, value, ms, 0); }
static void take_turns(uint32_t mine) {
  for (int i = 0; i < TURNS; i++) {
    uint32_t seen;
    while (((seen = __atomic_load_n(&turn, __ATOMIC_ACQUIRE)) & 1) != mine) word(&turn, WAIT, seen, FOREVER);
    __atomic_store_n(&turn, seen + 1, __ATOMIC_RELEASE);
    word(&turn, WAKE, 1, 0);
  }
}
static void *other(void *unused) { take_turns(1); return 0; }

/* Threads that end at once, which each have to do their work once. */
static uint32_t done;
static void *count(void *unused) { __atomic_fetch_add(&done, 1, __ATOMIC_RELAXED); return 0; }
static void *starter(void *unused) {
  for (int i = 0; i < 100; i++) {
    pthread_t threads[4];
    for (int t = 0; t < 4; t++) if (pthread_create(&threads[t], 0, count, 0)) fail("one of many threads", i);
    for (int t = 0; t < 4; t++) pthread_join(threads[t], 0);
  }
  return 0;
}
static void threads(void) {
  pthread_t second;
  if (pthread_create(&second, 0, starter, 0)) fail("second starter", 0);
  starter(0);
  pthread_join(second, 0);
  if (done != 800) fail("threads that did their work", done);
  puts("PROBE 800 threads");
}

static void words(void) {
  uint32_t one = 7;
  if (word(&one, WAIT, 8, FOREVER) != CHANGED) fail("a word with another value must not wait", 0);
  double from = now();
  if (word(&one, WAIT, 7, 50) != TIME_OVER) fail("the time must run out", 0);
  double took = now() - from;
  if (took < 48 || took > 250) fail("50 ms took so many", took);
  if (word(&one, WAKE, 1, 0) != 0) fail("nobody waits", 0);
  if (word((char *)&one + 1, WAIT, 7, 1) != -1 || word(0, WAIT, 0, 1) != -1 || word(0, WAKE, 1, 0) != -1 ||
      word((void *)0xffffffff80000000, WAIT, 0, 1) != -1 || word((void *)0xffffffff80000000, WAKE, 1, 0) != -1 ||
      word(&one, 2, 0, 0) != -1 || word(&one, WAIT, 1L << 32, 1) != -1 || word(&one, WAIT, 7, 1L << 32) != -1)
    fail("a wrong call must be refused", 0);
  pthread_t thread;
  if (pthread_create(&thread, 0, other, 0)) fail("thread", 0);
  from = now();
  take_turns(0);
  pthread_join(thread, 0);
  if (turn != 2 * TURNS) fail("turns", turn);
  printf("PROBE words: %d turns, %.2f us each, 50 ms took %.1f\n", 2 * TURNS, (now() - from) * 1000 / (2 * TURNS), took);
}

/* ---- The library ---- */

typedef void (*Function)(void);
static Function (*get)(void *, const char *);
Function vk_icdGetInstanceProcAddr(void *instance, const char *name) { return get(instance, name); }

static void *find(const char *path, const char *name) {
  uint64_t base = (uint32_t)_syscall(DLL_LOAD, (long)path, strlen(path), 0, 0, 0);
  if (!base) return 0;
  uint64_t headers = base + *(uint64_t *)(base + 32), *dynamic = 0, symbols = 0, text = 0;
  uint32_t *hash = 0;
  for (int i = 0; i < *(uint16_t *)(base + 56); i++)
    if (*(uint32_t *)(headers + i * 56) == 2) dynamic = (uint64_t *)(base + *(uint64_t *)(headers + i * 56 + 16));
  if (!dynamic) return 0;
  for (; dynamic[0]; dynamic += 2) {
    if (dynamic[0] == 4) hash = (uint32_t *)dynamic[1];
    if (dynamic[0] == 5) text = dynamic[1];
    if (dynamic[0] == 6) symbols = dynamic[1];
  }
  for (uint32_t i = 1; i < hash[1]; i++)
    if (!strcmp((char *)text + *(uint32_t *)(symbols + i * 24), name)) return (void *)*(uint64_t *)(symbols + i * 24 + 8); /* the kernel has added the base */
  return 0;
}

int probe(int argc, char **argv);
int main(int argc, char **argv) {
  in_terminal = argc > 1;
  _syscall(283, 1, 0, 0, 0, 0); /* what programs print goes to the serial port */
  threads();
  words();
  double from = now();
  get = find("/Libraries/libvulkan.so", "vkGetInstanceProcAddr");
  if (!get) fail("/Libraries/libvulkan.so does not open", 0);
  printf("PROBE library open after %.0f ms\n", now() - from);
  /* A number in the command line is how often it draws. */
  char *arguments[] = {"probe", argc > 1 && atoi(argv[1]) > 0 ? argv[1] : "200", "50", "200", 0};
  finish(probe(4, arguments));
}
