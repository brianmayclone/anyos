// Code that a program writes while it runs, as Java and JavaScript do: every thread runs the
// new code after the program has said that it is new.
//   newcode              the checks
//   newcode time N T     N new functions while T other threads wait, prints the time
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef int (*function)(void);
enum { MOST = 64, PLACES = 64, STEP = 64 };
static unsigned char *code;
static void put(int place, uint16_t value) {  // return value;
  unsigned char *at = code + place * STEP;
#ifdef __aarch64__
  uint32_t words[2] = {0x52800000u | (uint32_t)value << 5, 0xd65f03c0u};
  memcpy(at, words, sizeof words);
#else
  unsigned char bytes[6] = {0xb8, (unsigned char)value, (unsigned char)(value >> 8), 0, 0, 0xc3};
  memcpy(at, bytes, sizeof bytes);
#endif
  __builtin___clear_cache((char *)at, (char *)at + STEP);
}
static int call(int place) { return ((function)(void *)(code + place * STEP))(); }

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t more = PTHREAD_COND_INITIALIZER, done = PTHREAD_COND_INITIALIZER;
static int turn, answered, wrong, expected, end;
static void *other(void *unused) {
  (void)unused; int seen = 0;
  pthread_mutex_lock(&lock);
  for (;;) {
    while (turn == seen && !end) pthread_cond_wait(&more, &lock);
    if (end) break;
    seen = turn; int want = expected; pthread_mutex_unlock(&lock);
    int bad = 0; for (int i = 0; i < PLACES; i++) bad += call(i) != want + i;
    pthread_mutex_lock(&lock); wrong += bad; answered++; pthread_cond_signal(&done);
  }
  pthread_mutex_unlock(&lock); return NULL;
}
static void everybody(int threads, int base) {
  pthread_mutex_lock(&lock); expected = base; answered = 0; turn++; pthread_cond_broadcast(&more);
  while (answered < threads) pthread_cond_wait(&done, &lock);
  pthread_mutex_unlock(&lock);
}

// One thread stays in a loop over the function while another changes it.
static volatile int running, last;
static void *looping(void *unused) { (void)unused; while (running) last = call(0); return NULL; }

int main(int argc, char **argv) {
  int timed = argc == 4 && !strcmp(argv[1], "time"), count = timed ? atoi(argv[2]) : 2000, threads = timed ? atoi(argv[3]) : 8;
  if (threads < 0 || threads > MOST) return 2;
  code = mmap(NULL, PLACES * STEP, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANON | MAP_JIT, -1, 0);
  if (code == MAP_FAILED) { perror("mmap"); return 1; }
  pthread_t thread[MOST], loop;
  for (int i = 0; i < PLACES; i++) put(i, (uint16_t)i);
  for (int i = 0; i < threads; i++) if (pthread_create(&thread[i], NULL, other, NULL)) return 1;
  everybody(threads, 0); CHECK(wrong == 0);

  struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
  int bad = 0;
  for (int i = 0; i < count; i++) { int value = (i * 7 + 1) & 0xffff; put(i % PLACES, (uint16_t)value); bad += call(i % PLACES) != value; }
  clock_gettime(CLOCK_MONOTONIC, &b); CHECK(bad == 0);
  if (timed) printf("%d functions, %d threads wait: %.2f s\n", count, threads, (double)(b.tv_sec - a.tv_sec) + (double)(b.tv_nsec - a.tv_nsec) / 1e9);

  // The others have run the old code at these places.
  for (int round = 1; round <= 50; round++) { for (int i = 0; i < PLACES; i++) put(i, (uint16_t)(round * 100 + i)); everybody(threads, round * 100); }
  CHECK(wrong == 0);

  running = 1; put(0, 1);
  if (pthread_create(&loop, NULL, looping, NULL)) return 1;
  int late = 0;
  for (int value = 2; value < 300; value++) {
    put(0, (uint16_t)value);
    for (int wait = 0; last != value; wait++) { if (wait == 5000) { late++; break; } struct timespec t = {0, 1000000}; nanosleep(&t, NULL); }
  }
  CHECK(late == 0); running = 0; pthread_join(loop, NULL);

  pthread_mutex_lock(&lock); end = 1; pthread_cond_broadcast(&more); pthread_mutex_unlock(&lock);
  for (int i = 0; i < threads; i++) pthread_join(thread[i], NULL);
  // The first threads are gone, new code still has to arrive.
  put(3, 4711); CHECK(call(3) == 4711);
  printf("%d checks, %d failures\n", checks, failures); return failures != 0;
}
