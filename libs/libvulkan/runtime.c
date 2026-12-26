// SPDX-License-Identifier: MIT
// What the Vulkan driver needs from a C library, on the calls of anyOS.
//
// The driver is compiled with the headers of glibc, so the types here are those
// of glibc. It opens no files and starts no threads. Text functions come from
// libc64, see scripts/build_native_vulkan.py.
#include <errno.h>
#include <linux/futex.h>
#include <pthread.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>

enum { EXIT = 1, WRITE = 2, GETPID = 6, YIELD = 7, SLEEP_US = 36, GPU_VULKAN = 525, WORD = 526, MMAP64 = 631, MUNMAP64 = 632 };
enum { WORD_WAIT, WORD_WAKE };
#define FOREVER 0xffffffffu

static inline long call5(long number, long a, long b, long c, long d, long e) {
  register long r10 __asm__("r10") = b;
  long result = number;
  __asm__ volatile("xchg %%rbx, %[a]\n syscall\n xchg %%rbx, %[a]"
                   : "+a"(result), [a] "+r"(a), "+r"(r10), "+d"(c), "+S"(d), "+D"(e) : : "rcx", "r11", "memory");
  return result;
}

// ---- Errors, text, and things that a library of the system does not have ----

static int last_error;
int *__errno_location(void) { return &last_error; }
char *program_invocation_name = "";
FILE *stderr;

static void say(const char *text, size_t length) { call5(WRITE, 1, (long)text, length, 0, 0); }
int vfprintf(FILE *file, const char *format, va_list values) {
  char line[512];
  int length = vsnprintf(line, sizeof line, format, values);
  if (length > 0) say(line, length < (int)sizeof line ? length : (int)sizeof line - 1);
  return length;
}
int fprintf(FILE *file, const char *format, ...) {
  va_list values; va_start(values, format);
  int length = vfprintf(file, format, values);
  va_end(values);
  return length;
}
int fputs(const char *text, FILE *file) { say(text, strlen(text)); return 0; }
int fputc(int c, FILE *file) { char one = c; say(&one, 1); return c; }
size_t fwrite(const void *data, size_t size, size_t count, FILE *file) { say(data, size * count); return count; }
int fflush(FILE *file) { return 0; }
void abort(void) {
  static const char text[] = "libvulkan: the graphics driver gave up\n";
  say(text, sizeof text - 1);
  for (;;) call5(EXIT, 134, 0, 0, 0, 0);
}
// The library stays until the program ends.
int atexit(void (*function)(void)) { return 0; }
char *getenv(const char *name) { return NULL; }
char *secure_getenv(const char *name) { return NULL; }

// ---- Memory ----
//
// Blocks of fixed sizes from pages of our own, because the heap belongs to the
// program. Large ones are mappings and go back at once.

typedef struct Block { uint64_t size; uint32_t class, offset; } Block;  // in front of every address
_Static_assert(sizeof(Block) == 16, "keeps addresses aligned to 16 bytes");
enum { CLASSES = 24, LARGE = CLASSES, CHUNK = 256 << 10 };
static void *spare[CLASSES];
static char *chunk, *chunk_end;
static pthread_mutex_t heap = PTHREAD_MUTEX_INITIALIZER;

// 32, 48, 64, 96, 128 ... up to 96 KiB, the header included.
static size_t class_size(unsigned class) { return (size_t)(class & 1 ? 48 : 32) << (class / 2); }
static unsigned class_for(size_t size) {
  if (size <= 32) return 0;
  unsigned bit = 63 - __builtin_clzll(size - 1);  // 2^bit < size <= 2^(bit+1)
  return (bit - 5) * 2 + (size <= (size_t)3 << (bit - 1) ? 1 : 2);
}
static void *pages(size_t size) {
  long at = call5(MMAP64, size, 0, 0, 0, 0);
  return at == -1 || !at ? NULL : (void *)at;
}

int posix_memalign(void **out, size_t alignment, size_t size) {
  size_t extra = alignment > 16 ? alignment : 0;
  if (size > (size_t)1 << 46 || extra > 1 << 20) return ENOMEM;
  size_t whole = size + extra + sizeof(Block);
  unsigned class = class_for(whole);
  char *base;
  if (class >= CLASSES) {
    class = LARGE;
    whole = (whole + 4095) & ~(size_t)4095;
    base = pages(whole);
  } else {
    whole = class_size(class);
    pthread_mutex_lock(&heap);
    base = spare[class];
    if (base) {
      spare[class] = *(void **)base;
    } else {
      if ((size_t)(chunk_end - chunk) < whole) {
        chunk = pages(CHUNK);
        chunk_end = chunk ? chunk + CHUNK : NULL;
      }
      base = chunk;
      if (base) chunk += whole;
    }
    pthread_mutex_unlock(&heap);
  }
  if (!base) return ENOMEM;
  uintptr_t at = (uintptr_t)base + sizeof(Block);
  if (extra) at = (at + alignment - 1) & ~(uintptr_t)(alignment - 1);
  ((Block *)at)[-1] = (Block){whole, class, at - (uintptr_t)base};
  *out = (void *)at;
  return 0;
}
void *malloc(size_t size) { void *at; return posix_memalign(&at, 16, size) ? NULL : at; }
void *calloc(size_t count, size_t size) {
  if (__builtin_mul_overflow(count, size, &size)) return NULL;
  void *at = malloc(size);
  // Pages of the kernel are empty already.
  if (at && ((Block *)at)[-1].class != LARGE) memset(at, 0, size);
  return at;
}
void free(void *at) {
  if (!at) return;
  Block block = ((Block *)at)[-1];
  void *base = (char *)at - block.offset;
  if (block.class == LARGE) {
    call5(MUNMAP64, (long)base, block.size, 0, 0, 0);
    return;
  }
  pthread_mutex_lock(&heap);
  *(void **)base = spare[block.class];
  spare[block.class] = base;
  pthread_mutex_unlock(&heap);
}
void *realloc(void *old, size_t size) {
  if (!old) return malloc(size);
  Block block = ((Block *)old)[-1];
  size_t room = block.size - block.offset;
  if (size <= room) return old;
  void *at = malloc(size);
  if (at) { memcpy(at, old, room); free(old); }
  return at;
}

void *memcpy(void *restrict to, const void *restrict from, size_t n) {
  char *t = to; const char *f = from;
  typedef uint64_t __attribute__((may_alias, aligned(1))) Word;
  typedef long long __attribute__((may_alias, aligned(1), vector_size(16))) Wide;
  if (n >= 512) { __asm__ volatile("rep movsb" : "+D"(t), "+S"(f), "+c"(n) : : "memory"); return to; }
  if (n >= 16) {
    for (size_t i = 0; i + 16 <= n; i += 16) *(Wide *)(t + i) = *(const Wide *)(f + i);
    *(Wide *)(t + n - 16) = *(const Wide *)(f + n - 16);
  } else if (n >= 8) {
    Word a = *(const Word *)f, b = *(const Word *)(f + n - 8);
    *(Word *)t = a; *(Word *)(t + n - 8) = b;
  } else {
    while (n--) { *t++ = *f++; __asm__ volatile(""); }
  }
  return to;
}
int bcmp(const void *a, const void *b, size_t n) { return memcmp(a, b, n); }
void *memset(void *to, int value, size_t n) {
  char *t = to;
  if (n >= 64) { __asm__ volatile("rep stosb" : "+D"(t), "+c"(n) : "a"(value) : "memory"); return to; }
  while (n--) { *t++ = value; __asm__ volatile(""); }
  return to;
}

// ---- Time ----

// Cycles per millisecond, from three short waits. An interruption only makes
// one longer, so the shortest is right.
static uint64_t cycles(void) { return __builtin_ia32_rdtsc(); }
static uint64_t per_ms(void) {
  static _Atomic uint64_t known;
  uint64_t best = atomic_load_explicit(&known, memory_order_relaxed);
  if (best) return best;
  best = UINT64_MAX;
  for (int i = 0; i < 3; i++) {
    uint64_t start = cycles();
    call5(SLEEP_US, 500, 0, 0, 0, 0);
    uint64_t took = (cycles() - start) * 2;
    if (took < best) best = took;
  }
  // All threads have to use the same number.
  uint64_t none = 0;
  return atomic_compare_exchange_strong(&known, &none, best) ? best : none;
}
int clock_gettime(clockid_t clock, struct timespec *out) {
  // cycles * 1000000 / rate, with 128 bits in between. The result fits 64 bits.
  uint64_t rate = per_ms(), ns = cycles(), rest = 1000000;
  __asm__("mulq %%rdx\n divq %[rate]" : "+a"(ns), "+d"(rest) : [rate] "r"(rate) : "cc");
  *out = (struct timespec){ns / 1000000000, ns % 1000000000};
  return 0;
}
int clock_nanosleep(clockid_t clock, int flags, const struct timespec *want, struct timespec *left) {
  int64_t ns = want->tv_sec * 1000000000 + want->tv_nsec;
  if (flags & TIMER_ABSTIME) {
    struct timespec now;
    clock_gettime(clock, &now);
    ns -= now.tv_sec * 1000000000 + now.tv_nsec;
  }
  for (int64_t us = (ns + 999) / 1000; us > 0; us -= 1000000000) call5(SLEEP_US, us < 1000000000 ? us : 1000000000, 0, 0, 0, 0);
  return 0;
}
int sched_yield(void) { call5(YIELD, 0, 0, 0, 0, 0); return 0; }

// ---- Calls that the driver makes itself ----

static void wait_for_change(const void *word, uint32_t value, uint32_t ms) { call5(WORD, (long)word, WORD_WAIT, value, ms, 0); }
static void wake(const void *word, uint32_t count) { call5(WORD, (long)word, WORD_WAKE, count, 0, 0); }

long syscall(long number, ...) {
  va_list values; va_start(values, number);
  long v[5];
  for (int i = 0; i < 5; i++) v[i] = va_arg(values, long);
  va_end(values);
  switch (number) {
    case 0x4159564e: return call5(GPU_VULKAN, v[0], v[1], v[2], v[3], v[4]);
    case SYS_futex: {  // in vn_ring.c
      const struct timespec *limit = (const void *)v[3];
      if ((int)v[1] == FUTEX_WAIT) wait_for_change((void *)v[0], v[2], limit ? limit->tv_sec * 1000 + (limit->tv_nsec + 999999) / 1000000 : FOREVER);
      else if ((int)v[1] == FUTEX_WAKE) wake((void *)v[0], v[2]);
      return 0;
    }
  }
  last_error = ENOSYS;
  return -1;
}

// ---- Locks ----
//
// glibc's types and their empty state: all zero, only the kind of a lock is at
// its place in glibc. The state is 0 for free, 1 for taken, 2 if others wait.

enum { STATE, OWNER, DEPTH, KIND = 4 };
_Static_assert(offsetof(pthread_mutex_t, __data.__kind) == KIND * 4, "place of glibc");
#define WORDS(object) ((_Atomic uint32_t *)(object))
static uint32_t thread(void) { return call5(GETPID, 0, 0, 0, 0, 0); }

static int take(pthread_mutex_t *m, int try) {
  _Atomic uint32_t *w = WORDS(m);
  uint32_t me = 0, state = 0;
  if (w[KIND] == PTHREAD_MUTEX_RECURSIVE) {
    me = thread();
    if (atomic_load(&w[OWNER]) == me) { w[DEPTH]++; return 0; }
  }
  if (!atomic_compare_exchange_strong(&w[STATE], &state, 1)) {
    if (try) return EBUSY;
    for (int i = 0; i < 100 && state; i++) { __builtin_ia32_pause(); state = atomic_load(&w[STATE]); }
    while (atomic_exchange(&w[STATE], 2)) wait_for_change(w, 2, FOREVER);
  }
  if (me) w[OWNER] = me;
  return 0;
}
int pthread_mutex_lock(pthread_mutex_t *m) { return take(m, 0); }
int pthread_mutex_trylock(pthread_mutex_t *m) { return take(m, 1); }
int pthread_mutex_unlock(pthread_mutex_t *m) {
  _Atomic uint32_t *w = WORDS(m);
  if (w[KIND] == PTHREAD_MUTEX_RECURSIVE) {
    if (w[DEPTH]) { w[DEPTH]--; return 0; }
    w[OWNER] = 0;
  }
  if (atomic_exchange(&w[STATE], 0) == 2) wake(w, 1);
  return 0;
}
int pthread_mutexattr_init(pthread_mutexattr_t *a) { *(int *)a = PTHREAD_MUTEX_NORMAL; return 0; }
int pthread_mutexattr_settype(pthread_mutexattr_t *a, int kind) { *(int *)a = kind; return 0; }
int pthread_mutexattr_destroy(pthread_mutexattr_t *a) { return 0; }
int pthread_mutex_init(pthread_mutex_t *m, const pthread_mutexattr_t *a) {
  memset(m, 0, sizeof *m);
  if (a) WORDS(m)[KIND] = *(const int *)a;
  return 0;
}
int pthread_mutex_destroy(pthread_mutex_t *m) { return 0; }

int pthread_condattr_init(pthread_condattr_t *a) { return 0; }
int pthread_condattr_setclock(pthread_condattr_t *a, clockid_t clock) { return 0; }
int pthread_condattr_destroy(pthread_condattr_t *a) { return 0; }
int pthread_cond_init(pthread_cond_t *c, const pthread_condattr_t *a) { memset(c, 0, sizeof *c); return 0; }
int pthread_cond_destroy(pthread_cond_t *c) { return 0; }
int pthread_cond_wait(pthread_cond_t *c, pthread_mutex_t *m) {
  uint32_t seen = atomic_load(WORDS(c));
  pthread_mutex_unlock(m);
  wait_for_change(c, seen, FOREVER);
  return pthread_mutex_lock(m);
}
int pthread_cond_signal(pthread_cond_t *c) { atomic_fetch_add(WORDS(c), 1); wake(c, 1); return 0; }
int pthread_cond_broadcast(pthread_cond_t *c) { atomic_fetch_add(WORDS(c), 1); wake(c, INT32_MAX); return 0; }

int pthread_once(pthread_once_t *once, void (*function)(void)) {
  _Atomic uint32_t *w = WORDS(once);
  uint32_t state = 0;
  if (atomic_load(w) == 2) return 0;
  if (atomic_compare_exchange_strong(w, &state, 1)) {
    function();
    atomic_store(w, 2);
    wake(w, INT32_MAX);
  } else {
    while (atomic_load(w) != 2) wait_for_change(w, 1, FOREVER);
  }
  return 0;
}

int pthread_create(pthread_t *thread, const pthread_attr_t *a, void *(*function)(void *), void *value) { return EAGAIN; }
int pthread_join(pthread_t thread, void **result) { return ESRCH; }

// ---- Values per thread ----
//
// The driver keeps the ring of each thread here. Nothing tells us when a thread
// has ended. If its number returns, the new thread goes on with the old ring,
// which nobody uses any more, and the instance frees all of them at its end.

enum { KEYS = 8, THREADS = 1024 };
static struct { _Atomic uint32_t thread; void *value; } values[KEYS][THREADS];
static _Atomic uint32_t keys;
int pthread_key_create(pthread_key_t *key, void (*end)(void *)) {
  uint32_t next = atomic_fetch_add(&keys, 1);
  if (next >= KEYS) return EAGAIN;
  *key = next;
  return 0;
}
void *pthread_getspecific(pthread_key_t key) {
  uint32_t me = thread();
  for (uint32_t i = 0; i < THREADS; i++) {
    uint32_t at = (me + i) % THREADS, owner = atomic_load(&values[key][at].thread);
    if (owner == me) return values[key][at].value;
    if (!owner) break;
  }
  return NULL;
}
int pthread_setspecific(pthread_key_t key, const void *value) {
  uint32_t me = thread();
  for (uint32_t i = 0; i < THREADS; i++) {
    uint32_t at = (me + i) % THREADS, owner = 0;
    if (atomic_compare_exchange_strong(&values[key][at].thread, &owner, me) || owner == me) {
      values[key][at].value = (void *)value;
      return 0;
    }
  }
  return ENOMEM;
}

// ---- The driver asks for files and users only for settings ----

#define ABSENT(name) long name(void) { last_error = ENOSYS; return -1; }
ABSENT(access) ABSENT(close) ABSENT(fstat64) ABSENT(ioctl) ABSENT(open64) ABSENT(poll) ABSENT(read) ABSENT(readlink) ABSENT(unlink)
ABSENT(regcomp) ABSENT(regexec)
#define EMPTY(name) long name(void) { return 0; }
EMPTY(regfree) EMPTY(openlog) EMPTY(syslog)
FILE *fopen64(const char *restrict name, const char *restrict mode) { return NULL; }
char *realpath(const char *restrict name, char *restrict out) { return NULL; }
EMPTY(getuid) EMPTY(geteuid) EMPTY(getgid) EMPTY(getegid)
// Without libdrm Venus knows only the way of its own tests. Ours has the name of
// the other one, see scripts/lxe-mesa/vn_renderer_lxe.c.
int vn_renderer_create_virtgpu(void *instance, const void *alloc, void *out);
int vn_renderer_create_vtest(void *instance, const void *alloc, void *out) { return vn_renderer_create_virtgpu(instance, alloc, out); }

// ---- What programs see ----

typedef void (*Function)(void);
Function vk_icdGetInstanceProcAddr(void *instance, const char *name);
__attribute__((visibility("default"))) Function vkGetInstanceProcAddr(void *instance, const char *name) {
  return vk_icdGetInstanceProcAddr(instance, name);
}
