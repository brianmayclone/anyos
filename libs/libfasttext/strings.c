// The functions for text that musl does byte by byte, sixteen bytes at a time.
// An aligned load never leaves the page of its first byte, so nothing behind the
// end is touched. FAST_TEXT(name) gives the names: with `__wrap_##name` and the
// option --wrap=name of the linker, a whole program uses them instead of its own.
#include <emmintrin.h>
#include <stddef.h>
#include <stdint.h>

#ifndef FAST_TEXT
#define FAST_TEXT(name) name
#endif
static inline unsigned equal(const void *aligned, __m128i to) { return _mm_movemask_epi8(_mm_cmpeq_epi8(_mm_load_si128(aligned), to)); }
static inline const char *block(const void *p) { return (const char *)((uintptr_t)p & ~(uintptr_t)15); }

size_t FAST_TEXT(strlen)(const char *s) {
  const __m128i zero = _mm_setzero_si128(); const char *p = block(s);
  unsigned hit = equal(p, zero) >> (s - p);
  if (hit) return __builtin_ctz(hit);
  do p += 16; while (!(hit = equal(p, zero)));
  return p - s + __builtin_ctz(hit);
}

void *FAST_TEXT(memchr)(const void *s, int c, size_t n) {
  if (!n) return 0;
  const __m128i to = _mm_set1_epi8((char)c); const char *p = block(s), *from = s;
  uintptr_t end = (uintptr_t)s + n; if (end < (uintptr_t)s) end = UINTPTR_MAX;
  unsigned hit = equal(p, to) >> (from - p) << (from - p);
  while (!hit) { p += 16; if ((uintptr_t)p >= end || (uintptr_t)p < 16) return 0; hit = equal(p, to); }
  p += __builtin_ctz(hit);
  return (uintptr_t)p < end ? (void *)p : 0;
}

size_t FAST_TEXT(strnlen)(const char *s, size_t n) { const char *end = FAST_TEXT(memchr)(s, 0, n); return end ? (size_t)(end - s) : n; }

// The first c or the end of the text.
char *FAST_TEXT(strchrnul)(const char *s, int c) {
  const __m128i zero = _mm_setzero_si128(), to = _mm_set1_epi8((char)c); const char *p = block(s);
  unsigned hit = (equal(p, zero) | equal(p, to)) >> (s - p) << (s - p);
  while (!hit) { p += 16; hit = equal(p, zero) | equal(p, to); }
  return (char *)p + __builtin_ctz(hit);
}
char *FAST_TEXT(strchr)(const char *s, int c) { char *p = FAST_TEXT(strchrnul)(s, c); return *(unsigned char *)p == (unsigned char)c ? p : 0; }

static inline int crosses(const void *p) { return ((uintptr_t)p & 4095) > 4080; }

int FAST_TEXT(strncmp)(const char *a, const char *b, size_t n) {
  const __m128i zero = _mm_setzero_si128();
  for (;;) {
    if (n < 16 || crosses(a) || crosses(b)) {
      for (int i = 0; i < 16; i++, a++, b++, n--) {
        if (!n) return 0;
        if (*a != *b || !*a) return *(unsigned char *)a - *(unsigned char *)b;
      }
      continue;
    }
    const __m128i x = _mm_loadu_si128((const void *)a), y = _mm_loadu_si128((const void *)b);
    // 0xff where both are the same and not the end
    const unsigned stop = _mm_movemask_epi8(_mm_andnot_si128(_mm_cmpeq_epi8(x, zero), _mm_cmpeq_epi8(x, y))) ^ 0xffff;
    if (stop) { const int i = __builtin_ctz(stop); return ((unsigned char *)a)[i] - ((unsigned char *)b)[i]; }
    a += 16; b += 16; n -= 16;
  }
}
int FAST_TEXT(strcmp)(const char *a, const char *b) { return FAST_TEXT(strncmp)(a, b, SIZE_MAX); }

int FAST_TEXT(memcmp)(const void *va, const void *vb, size_t n) {
  const unsigned char *a = va, *b = vb;
#define PART(at) do { const unsigned differ = _mm_movemask_epi8(_mm_cmpeq_epi8(_mm_loadu_si128((const void *)(a + (at))), _mm_loadu_si128((const void *)(b + (at))))) ^ 0xffff; \
    if (differ) { const size_t place = (at) + __builtin_ctz(differ); return a[place] - b[place]; } } while (0)
  if (n >= 16) {
    size_t i = 0;
    for (; i + 16 <= n; i += 16) PART(i);
    if (i < n) PART(n - 16);
    return 0;
  }
  for (size_t i = 0; i < n; i++) if (a[i] != b[i]) return a[i] - b[i];
  return 0;
}
