// Short work of ARM64 programs that costs less than the way to the host and back,
// about 30 ns: small copies, short texts and free locks. The rest goes to the
// host. C++ marks some addresses of names in the upper byte; the marks go first.
#include <arm_neon.h>
#include <stddef.h>
#include <stdint.h>

extern void *mxe_memcpy(void *, const void *, size_t), *mxe_memmove(void *, const void *, size_t), *mxe_memset(void *, int, size_t);
extern int mxe_memcmp(const void *, const void *, size_t), mxe_strncmp(const char *, const char *, size_t);
extern size_t mxe_strlen(const char *);
extern int mxe_mutex_lock(void *), mxe_mutex_trylock(void *), mxe_mutex_unlock(void *);
extern void mxe_mutex_wake(void *);
extern int mxe_once(void *, void (*)(void));
extern const uintptr_t *mxe_first_zone(uintptr_t *);

typedef uint8x16_t Block;
#define INLINE __attribute__((always_inline)) static inline
INLINE const uint8_t *plain(const void *p) { return (const uint8_t *)((uintptr_t)p & (UINTPTR_MAX >> 8)); }
INLINE void part(uint8_t *to, const uint8_t *from, size_t n) { __builtin_memcpy(to, from, n); }

// Everything is read before anything is written, so the pieces may overlap.
INLINE int small(uint8_t *to, const uint8_t *from, size_t n) {
  if (n > 128) return 0;
  if (n >= 16) {
    Block a = vld1q_u8(from), z = vld1q_u8(from + n - 16);
    if (n > 32) {
      Block b = vld1q_u8(from + 16), y = vld1q_u8(from + n - 32);
      if (n > 64) {
        Block c = vld1q_u8(from + 32), d = vld1q_u8(from + 48), w = vld1q_u8(from + n - 64), x = vld1q_u8(from + n - 48);
        vst1q_u8(to + 32, c); vst1q_u8(to + 48, d); vst1q_u8(to + n - 64, w); vst1q_u8(to + n - 48, x);
      }
      vst1q_u8(to + 16, b); vst1q_u8(to + n - 32, y);
    }
    vst1q_u8(to, a); vst1q_u8(to + n - 16, z);
  } else if (n >= 8) { uint64_t a, z; part((void *)&a, from, 8); part((void *)&z, from + n - 8, 8); part(to, (void *)&a, 8); part(to + n - 8, (void *)&z, 8);
  } else if (n >= 4) { uint32_t a, z; part((void *)&a, from, 4); part((void *)&z, from + n - 4, 4); part(to, (void *)&a, 4); part(to + n - 4, (void *)&z, 4);
  } else if (n) { uint8_t a = from[0], m = from[n / 2], z = from[n - 1]; to[0] = a; to[n / 2] = m; to[n - 1] = z; }
  return 1;
}
void *memcpy(void *to, const void *from, size_t n) { return small((uint8_t *)plain(to), plain(from), n) ? to : (mxe_memcpy((void *)plain(to), plain(from), n), to); }
void *memmove(void *to, const void *from, size_t n) { return small((uint8_t *)plain(to), plain(from), n) ? to : (mxe_memmove((void *)plain(to), plain(from), n), to); }

void *memset(void *at, int value, size_t n) {
  if (n > 128) { mxe_memset((void *)plain(at), value, n); return at; }
  uint8_t *to = (uint8_t *)plain(at); Block v = vdupq_n_u8(value);
  if (n >= 16) {
    vst1q_u8(to, v); vst1q_u8(to + n - 16, v);
    if (n > 32) { vst1q_u8(to + 16, v); vst1q_u8(to + n - 32, v); }
    if (n > 64) { vst1q_u8(to + 32, v); vst1q_u8(to + 48, v); vst1q_u8(to + n - 64, v); vst1q_u8(to + n - 48, v); }
  } else if (n >= 8) { uint64_t w = vgetq_lane_u64(vreinterpretq_u64_u8(v), 0); part(to, (void *)&w, 8); part(to + n - 8, (void *)&w, 8);
  } else if (n >= 4) { uint32_t w = vgetq_lane_u32(vreinterpretq_u32_u8(v), 0); part(to, (void *)&w, 4); part(to + n - 4, (void *)&w, 4);
  } else if (n) { to[0] = value; to[n / 2] = value; to[n - 1] = value; }
  return at;
}
void bzero(void *at, size_t n) { memset(at, 0, n); }

INLINE uint64_t word(const uint8_t *p) { uint64_t v; __builtin_memcpy(&v, p, 8); return v; }
int memcmp(const void *va, const void *vb, size_t n) {
  if (n > 64) return mxe_memcmp(plain(va), plain(vb), n);
  const uint8_t *a = plain(va), *b = plain(vb);
  for (; n >= 8; a += 8, b += 8, n -= 8) {
    uint64_t x = word(a), y = word(b);
    if (x != y) { int bit = __builtin_ctzll(x ^ y) & 56; return (int)(x >> bit & 255) - (int)(y >> bit & 255); }
  }
  for (; n; a++, b++, n--) if (*a != *b) return *a - *b;
  return 0;
}
int bcmp(const void *a, const void *b, size_t n) { return memcmp(a, b, n); }

// The first zero byte of a word, as a mark in the top bit of the byte.
#define ONES 0x0101010101010101u
INLINE uint64_t ends(uint64_t v) { return (v - ONES) & ~v & ONES << 7; }
size_t strlen(const char *text) {
  const uint8_t *s = plain(text), *p = (const uint8_t *)((uintptr_t)s & ~7ull); unsigned skip = ((uintptr_t)s & 7) * 8;
  uint64_t hit = ends(word(p) | ((1ull << skip) - 1));
  for (int i = 0; !hit; i++) { if (i == 8) return (p + 8 - s) + mxe_strlen((const char *)p + 8); p += 8; hit = ends(word(p)); }
  return p - s + (__builtin_ctzll(hit) >> 3);
}
int strncmp(const char *ta, const char *tb, size_t n) {
  const uint8_t *a = plain(ta), *b = plain(tb);
  for (int i = 0; i < 64; i++, a++, b++, n--) { if (!n) return 0; if (*a != *b || !*a) return *a - *b; }
  return mxe_strncmp((const char *)a, (const char *)b, n);
}
int strcmp(const char *a, const char *b) { return strncmp(a, b, SIZE_MAX); }

// A lock as the host keeps it: the mark of macOS, then the kind, the state and how
// many wait. A free lock of the normal kind is taken with one atomic step.
typedef struct { uint64_t mark; int kind, state, waiting; } Lock;
enum { TAKEN = 16 };
INLINE int normal(Lock *l) { return l->mark == 0x32AAABA7 && !l->kind; }
INLINE int take(Lock *l) { int none = 0; return normal(l) && __atomic_compare_exchange_n(&l->state, &none, TAKEN, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED); }
int pthread_mutex_lock(void *l) { return take(l) ? 0 : mxe_mutex_lock(l); }
int pthread_mutex_trylock(void *l) { return take(l) ? 0 : mxe_mutex_trylock(l); }
int pthread_mutex_unlock(void *at) {
  Lock *l = at;
  if (!normal(l) || __atomic_load_n(&l->waiting, __ATOMIC_RELAXED)) return mxe_mutex_unlock(l);
  // Whoever came meanwhile has marked the state and sleeps. The lock may be gone by now, the host only wakes at its address.
  if (__atomic_exchange_n(&l->state, 0, __ATOMIC_RELEASE) < 0) mxe_mutex_wake(l);
  return 0;
}

// Values of the thread: TPIDRRO_EL0 points to them, and to the thread itself.
// As in pthread.rs.
enum { FIRST_FIXED = 10, SLOTS = 768 };
INLINE uintptr_t *block(void) { uintptr_t *p; __asm__("mrs %0, TPIDRRO_EL0" : "=r"(p)); return p; }
void *pthread_self(void) { return block(); }
void *pthread_getspecific(unsigned long key) { return key < SLOTS ? (void *)block()[key] : 0; }
int pthread_setspecific(unsigned long key, const void *value) { if (key < FIRST_FIXED || key >= SLOTS) return 22; block()[key] = (uintptr_t)value; return 0; }
// musl writes 2 behind the mark of macOS when the function has run.
int pthread_once(void *once, void (*f)(void)) { return __atomic_load_n((int *)once + 2, __ATOMIC_ACQUIRE) == 2 ? 0 : mxe_once(once, f); }

// A program may put a zone of its own first.
void *malloc_default_zone(void) {
  static const uintptr_t *at; static uintptr_t own;
  const uintptr_t *first = __atomic_load_n(&at, __ATOMIC_ACQUIRE);
  if (!first) { uintptr_t zone; first = mxe_first_zone(&zone); __atomic_store_n(&own, zone, __ATOMIC_RELAXED); __atomic_store_n(&at, first, __ATOMIC_RELEASE); }
  uintptr_t zone = __atomic_load_n(first, __ATOMIC_ACQUIRE); return (void *)(zone ? zone : own);
}
size_t malloc_good_size(size_t n) { return (n + 15) & ~(size_t)15; }
