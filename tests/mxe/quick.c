// The functions for text, copies, sorting and locks against slow versions that are
// plainly right: every length and place, also at the end of a page.
#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <dlfcn.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; if (failures < 20) printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef unsigned char U;
static uint32_t seed = 7; static uint32_t any(void) { return seed = seed * 1664525u + 1013904223u, seed >> 8; }
static int sign(int x) { return (x > 0) - (x < 0); }
static U *edge(void) { U *p = mmap(0, 32768, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); mprotect(p + 16384, 16384, PROT_NONE); return p + 16384; }
static long compared;
static int ints(const void *a, const void *b) { compared++; int x = *(const int *)a, y = *(const int *)b; return (x > y) - (x < y); }
static int with(void *c, const void *a, const void *b) { return *(int *)c * ints(a, b); }
static int wild(const void *a, const void *b) { return (int)(any() % 3) - 1; }
typedef struct { int key, at; char more[13]; } Odd;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER, again = PTHREAD_RECURSIVE_MUTEX_INITIALIZER; static long total; static pthread_cond_t ready = PTHREAD_COND_INITIALIZER; static int open_now;
static void *add(void *n) { pthread_mutex_lock(&lock); while (!open_now) pthread_cond_wait(&ready, &lock); pthread_mutex_unlock(&lock);
  for (long i = 0; i < (long)n; i++) { if (i % 5 || pthread_mutex_trylock(&lock)) pthread_mutex_lock(&lock); total++; pthread_mutex_unlock(&lock); } return 0; }
static int firsts; static void first(void) { firsts++; }
static void *try(void *l) { int r = pthread_mutex_trylock(l); if (!r) pthread_mutex_unlock(l); return (void *)(long)r; }
// Both stream calls need all four argument registers. A partial last
// element contributes bytes to the buffer but not to the return count.
static void stream_words(void) {
  FILE *f = tmpfile();
  CHECK(f != NULL);
  if (!f) return;
  char out[16] = {0};
  CHECK(fwrite("abcdefghijkl", 3, 4, f) == 4);
  rewind(f);
  CHECK(fread(out, 5, 3, f) == 2 && !memcmp(out, "abcdefghij", 10));
  CHECK(fread(out, 1, 1, f) == 0 && feof(f));
  fclose(f);

  // Keep the call even when the compiler knows that one byte is written.
  size_t (*volatile write_items)(const void *, size_t, size_t, FILE *) = fwrite;
  unsigned char data[] = {0, 0xff, '\n'};
  f = tmpfile();
  CHECK(f != NULL);
  if (!f) return;
  CHECK(write_items(data, 0, 1, f) == 0 && write_items(data, 1, 0, f) == 0);
  for (size_t i = 0; i < sizeof data; ++i) CHECK(write_items(data + i, 1, 1, f) == 1);
  rewind(f);
  CHECK(fread(out, 1, sizeof out, f) == sizeof data && !memcmp(data, out, sizeof data));
  fclose(f);
  f = fmemopen(data, sizeof data, "r");
  CHECK(f != NULL);
  if (!f) return;
  CHECK(write_items(data, 1, 1, f) == 0 && ferror(f));
  fclose(f);
}

int main(void) {
  stream_words();
  U *a = edge(), *b = edge(), keep[700], *volatile pa = a, *volatile pb = b; int (*volatile compare)(const void *, const void *, size_t) = memcmp;
  for (int n = 0; n < 300; n++) for (int back = 0; back < 34; back += n < 70 ? 1 : 11) {
    char *s = (char *)pa - n - 1 - back, *t = (char *)pb - n - 1 - (back * 7 & 31); int bad = 0;
    memset(s, 'x', n + 1 + back); s[n] = 0; memset(pb - 400, 'x', 400); t[n] = 0;
    bad |= strlen(s) != n; bad |= strcmp(s, t) != 0; bad |= strnlen(s, n / 2) != n / 2 || strnlen(s, n + 9) != n; bad |= strchr(s, 0) != s + n || strchr(s, 'q') != 0;
    bad |= memchr(s, 0, n + 1) != s + n || memchr(s, 0, n) != 0; bad |= strncmp(s, t, n + 1) != 0 || compare(s, t, n + 1) != 0;
    if (n) { int k = any() % n; t[k] = 'y'; bad |= sign(strcmp(s, t)) != -1 || sign(strcmp(t, s)) != 1 || strncmp(s, t, k) != 0 || strncmp(s, t, k + 1) >= 0 || compare(s, t, n) >= 0 || compare(s, t, k) != 0; bad |= strchr(t, 'y') != t + k || memchr(t, 'y', n) != t + k || memchr(t, 'y', k) != 0;
      t[k] = (char)0xf0; bad |= strcmp(s, t) >= 0 || compare(t, s, n) <= 0; t[k] = 0; bad |= strlen(t) != k || strcmp(s, t) <= 0; }
    CHECK(!bad); }
  void *(*volatile copy)(void *, const void *, size_t) = memcpy, *(*volatile move)(void *, const void *, size_t) = memmove, *(*volatile fill)(void *, int, size_t) = memset;
  for (int n = 0; n < 300; n++) for (int way = -40; way <= 40; way += 8 + n % 3) {
    U *s = pa - 700; for (int i = 0; i < 700; i++) s[i] = keep[i] = any(); int from = 200, to = 200 + way, bad = 0;
    bad |= move(s + to, s + from, n) != s + to; for (int i = 0; i < 700; i++) bad |= s[i] != (i >= to && i < to + n ? keep[from + i - to] : keep[i]);
    memset(pb - 400, 1, 400); bad |= copy(pb - n, keep + 3, n) != pb - n; for (int i = 0; i < n; i++) bad |= pb[i - n] != keep[3 + i]; bad |= pb[-n - 1] != 1;
    bad |= fill(pb - n, 0x1fe, n) != pb - n; for (int i = 0; i < n; i++) bad |= pb[i - n] != 0xfe; bad |= pb[-n - 1] != 1; CHECK(!bad); }
  for (int n = 0; n < 400; n += n < 40 ? 1 : 37) for (int kind = 0; kind < 4; kind++) {
    int v[400], w[400], down = -1, bad = 0; long sum = 0, after = 0; Odd o[400], h[400];
    for (int i = 0; i < n; i++) { v[i] = kind == 0 ? any() % 1000 : kind == 1 ? i : kind == 2 ? -i : any() % 4; w[i] = v[i]; sum += v[i]; o[i].key = v[i]; o[i].at = i; memset(o[i].more, i, 13); } memcpy(h, o, sizeof h);
    qsort(v, n, 4, ints); qsort_r(w, n, 4, &down, with); qsort(o, n, sizeof *o, ints); CHECK(!heapsort(h, n, sizeof *h, ints));
    for (int i = 0; i < n; i++) { after += v[i]; bad |= i && v[i - 1] > v[i]; bad |= w[n - 1 - i] != v[i]; bad |= i && (o[i - 1].key > o[i].key || (o[i - 1].key == o[i].key && o[i - 1].at > o[i].at)) || o[i].more[12] != (char)o[i].at; bad |= h[i].key != v[i] || h[i].more[5] != (char)h[i].at;
      int *f = bsearch(&v[i], v, n, 4, ints); bad |= !f || *f != v[i]; } int none = 5000; bad |= bsearch(&none, v, n, 4, ints) != 0; CHECK(!bad && sum == after); }
  { int v[300]; long sum = 0; for (int i = 0; i < 300; i++) sum += v[i] = i; qsort(v, 300, 4, wild); for (int i = 0; i < 300; i++) sum -= v[i]; CHECK(!sum); compared = 0; qsort(v, 300, 4, ints); compared = 0; qsort(v, 300, 4, ints); CHECK(compared < 600);
    errno = 0; CHECK(mergesort(v, 300, 3, ints) == -1 && errno == EINVAL); CHECK(!mergesort(v, 300, 4, ints)); }
  pthread_t t[6]; for (int i = 0; i < 6; i++) pthread_create(&t[i], 0, add, (void *)40000L); pthread_mutex_lock(&lock); open_now = 1; pthread_cond_broadcast(&ready); pthread_mutex_unlock(&lock);
  for (int i = 0; i < 6; i++) pthread_join(t[i], 0); CHECK(total == 240000); void *r;
  pthread_mutex_lock(&lock); pthread_create(t, 0, try, &lock); pthread_join(*t, &r); CHECK((long)r == EBUSY); pthread_mutex_unlock(&lock); pthread_create(t, 0, try, &lock); pthread_join(*t, &r); CHECK(!r);
  pthread_mutex_lock(&again); CHECK(!pthread_mutex_lock(&again)); pthread_mutex_unlock(&again); pthread_create(t, 0, try, &again); pthread_join(*t, &r); CHECK((long)r == EBUSY); pthread_mutex_unlock(&again); pthread_create(t, 0, try, &again); pthread_join(*t, &r); CHECK(!r);
  { pthread_mutexattr_t k; pthread_mutex_t e; pthread_mutexattr_init(&k); pthread_mutexattr_settype(&k, PTHREAD_MUTEX_ERRORCHECK); pthread_mutex_init(&e, &k); pthread_mutex_lock(&e); CHECK(pthread_mutex_lock(&e) == EDEADLK); CHECK(!pthread_mutex_unlock(&e)); CHECK(pthread_mutex_unlock(&e) == EPERM); CHECK(!pthread_mutex_destroy(&e)); }
  { void (*sort)(void *, size_t, size_t, int (*)(const void *, const void *)) = dlsym(RTLD_DEFAULT, "qsort"); size_t (*length)(const char *) = dlsym(RTLD_DEFAULT, "strlen"); int v[3] = {3, 1, 2}; CHECK(sort && length); if (sort && length) { sort(v, 3, 4, ints); CHECK(v[0] == 1 && v[2] == 3 && length("four") == 4); } }
#ifdef __aarch64__
  { char *m = (char *)((uintptr_t)strcpy((char *)pa - 600, "marked name") | 1ull << 63); CHECK(strlen(m) == 11 && !strcmp(m, "marked name") && memcpy(pb - 600, m, 12) && !memcmp(pb - 600, "marked name", 12)); }
#endif
  { pthread_key_t key; CHECK(!pthread_key_create(&key, 0)); CHECK(!pthread_getspecific(key)); CHECK(!pthread_setspecific(key, &key) && pthread_getspecific(key) == &key); CHECK(pthread_setspecific(100000, 0) == EINVAL && !pthread_getspecific(100000)); CHECK(pthread_equal(pthread_self(), pthread_self()) && pthread_self());
    static pthread_once_t once = PTHREAD_ONCE_INIT; for (int i = 0; i < 3; i++) CHECK(!pthread_once(&once, first)); CHECK(firsts == 1); }
  printf("%d checks, %d failures\n", checks, failures); return failures != 0;
}
