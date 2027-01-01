// Keys that sort words. GLib takes them apart by itself: two numbers, the
// second is the size of everything in bytes, and then weights for strcmp.
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("collate: line %d: %s\n", __LINE__, #x); } } while (0)
enum { TOO_SMALL = -25340, ROOM = 64 };

static void *collator;
static int (*key_of)(void *, const unsigned short *, unsigned long, unsigned long, unsigned long *, unsigned *);

static unsigned long key(const char *word, unsigned *out, unsigned long room, int *result) {
  unsigned short wide[16];
  unsigned long n = 0, used = 0;
  for (; word[n]; n++) wide[n] = (unsigned char)word[n];
  *result = key_of(collator, wide, n, room, &used, out);
  return used;
}

int main(void) {
  void *l = dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", RTLD_NOW);
  int (*create)(void *, unsigned, unsigned, void **) = dlsym(l, "UCCreateCollator"), (*drop)(void **) = dlsym(l, "UCDisposeCollator");
  int (*compare)(const unsigned *, unsigned long, const unsigned *, unsigned long, unsigned char *, int *) = dlsym(l, "UCCompareCollationKeys");
  key_of = dlsym(l, "UCGetCollationKey");
  CHECK(create && drop && compare && key_of && !create(NULL, 0, 0, &collator));
  const char *sorted[] = {"", "a", "A", "ab", "b", "file name", "zebra"};
  enum { N = sizeof sorted / sizeof *sorted };
  unsigned keys[N][ROOM];
  unsigned long used[N];
  for (int i = 0; i < N; i++) {
    int r;
    memset(keys[i], 0xaa, sizeof keys[i]);
    used[i] = key(sorted[i], keys[i], ROOM, &r);
    unsigned long bytes = ((unsigned long *)keys[i])[1];
    CHECK(!r && used[i] >= 4 && bytes == used[i] * 4 && !((char *)keys[i])[bytes - 1]);
    CHECK(key(sorted[i], keys[i], used[i] - 1, &r) == used[i] && r == TOO_SMALL);
  }
  for (int i = 1; i < N; i++) {
    unsigned char same = 9;
    int order = 9;
    CHECK(strcmp((char *)&keys[i - 1][4], (char *)&keys[i][4]) < 0);
    CHECK(!compare(keys[i - 1], used[i - 1], keys[i], used[i], &same, &order) && !same && order == -1);
    CHECK(!compare(keys[i], used[i], keys[i - 1], used[i - 1], &same, &order) && !same && order == 1);
    CHECK(!compare(keys[i], used[i], keys[i], used[i], &same, &order) && same && !order);
  }
  CHECK(!drop(&collator) && !collator);
  printf("collate: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
