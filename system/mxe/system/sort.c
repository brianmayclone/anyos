#include "sort.h"
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// A merge sort: few comparisons, and one that contradicts itself does no harm.
// Equal elements keep their order, more than macOS promises.
typedef struct { Compare plain; CompareWith with; void *context; } Order;
__attribute__((always_inline)) static inline int compare(const Order *o, const char *a, const char *b) { return o->plain ? o->plain(a, b) : o->with(o->context, a, b); }
__attribute__((always_inline)) static inline void put(char *to, const char *from, size_t width) {
  if (width == 4) __builtin_memcpy(to, from, 4);
  else if (width == 8) __builtin_memcpy(to, from, 8);
  else if (width == 16) __builtin_memcpy(to, from, 16);
  else memcpy(to, from, width);
}

enum { RUN = 6 };
__attribute__((always_inline)) static inline void sorted(char *base, size_t count, size_t width, const Order *o, char *room) {
  char *one = room + count * width;
  for (size_t from = 0; from < count; from += RUN) {
    size_t to = from + RUN < count ? from + RUN : count;
    for (size_t i = from + 1; i < to; i++) {
      size_t at = i; while (at > from && compare(o, base + (at - 1) * width, base + i * width) > 0) at--;
      if (at == i) continue;
      put(one, base + i * width, width);
      for (size_t k = i; k > at; k--) put(base + k * width, base + (k - 1) * width, width);
      put(base + at * width, one, width);
    }
  }
  // Only the left half is taken away, and only where the halves are not in order yet.
  for (size_t run = RUN; run < count; run *= 2)
    for (size_t from = 0; count - from > run; from += 2 * run) {
      char *left = base + from * width, *right = left + run * width, *end = base + (count - from > 2 * run ? from + 2 * run : count) * width;
      if (compare(o, right - width, right) <= 0) { if (count - from <= 2 * run) break; continue; }
      memcpy(room, left, run * width);
      char *a = room, *a_end = room + run * width, *out = left;
      while (a < a_end && right < end) {
        if (compare(o, a, right) <= 0) { put(out, a, width); a += width; } else { put(out, right, width); right += width; }
        out += width;
      }
      memcpy(out, a, a_end - a);
      if (count - from <= 2 * run) break;
    }
}

static int sort(void *base, size_t count, size_t width, const Order *o) {
  if (count < 2 || !width) return 0;
  char near[1024] __attribute__((aligned(16))), *room = near; size_t bytes;
  if (__builtin_mul_overflow(count, width, &bytes) || __builtin_add_overflow(bytes, width, &bytes)) { errno = ENOMEM; return -1; }
  if (bytes > sizeof near && !(room = malloc(bytes))) return -1;
  if (width == 4) sorted(base, count, 4, o, room);
  else if (width == 8) sorted(base, count, 8, o, room);
  else if (width == 16) sorted(base, count, 16, o, room);
  else sorted(base, count, width, o, room);
  if (room != near) free(room);
  return 0;
}

static void swap(char *a, char *b, size_t width) { while (width--) { char c = *a; *a++ = *b; *b++ = c; } }
static void sink(char *base, size_t at, size_t count, size_t width, const Order *o) {
  for (size_t child; (child = 2 * at + 1) < count; at = child) {
    if (child + 1 < count && compare(o, base + child * width, base + (child + 1) * width) < 0) child++;
    if (compare(o, base + at * width, base + child * width) >= 0) return;
    swap(base + at * width, base + child * width, width);
  }
}
static void heap(char *base, size_t count, size_t width, const Order *o) {
  for (size_t i = count / 2; i--;) sink(base, i, count, width, o);
  for (size_t i = count; i-- > 1;) { swap(base, base + i * width, width); sink(base, 0, i, width, o); }
}

// Without memory for the second half qsort still has to sort.
static void always(void *base, size_t count, size_t width, const Order *o) { int before = errno; if (sort(base, count, width, o)) { heap(base, count, width, o); errno = before; } }
void qsort(void *base, size_t count, size_t width, Compare f) { always(base, count, width, &(Order){f, 0, 0}); }
void qsort_r(void *base, size_t count, size_t width, void *context, CompareWith f) { always(base, count, width, &(Order){0, f, context}); }
int mergesort(void *base, size_t count, size_t width, Compare f) {
  if (width < sizeof(void *) / 2) { errno = EINVAL; return -1; }
  return sort(base, count, width, &(Order){f, 0, 0});
}
int heapsort(void *base, size_t count, size_t width, Compare f) {
  if (!width) { errno = EINVAL; return -1; }
  if (count > 1) heap(base, count, width, &(Order){f, 0, 0});
  return 0;
}
void *bsearch(const void *key, const void *base, size_t count, size_t width, Compare f) {
  for (const char *from = base; count; count >>= 1) {
    const char *middle = from + (count >> 1) * width; int way = f(key, middle);
    if (!way) return (void *)middle;
    if (way > 0) { from = middle + width; count--; }
  }
  return 0;
}
