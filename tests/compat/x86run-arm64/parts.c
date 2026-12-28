/* Calculations for all sides: the translated guest, the host itself and a
 * Windows program for the comparison with another translator. */
#include "tasks.h"

static u8 sieve[1 << 16];

static __attribute__((noinline)) u64 primes(void) {
    u64 found = 0;
    for (u32 i = 0; i < sizeof sieve; i++) sieve[i] = 0;
    for (u32 i = 2; i < sizeof sieve; i++) {
        if (sieve[i]) continue;
        found++;
        for (u64 j = (u64)i * i; j < sizeof sieve; j += i) sieve[j] = 1;
    }
    return found;
}

static __attribute__((noinline)) u64 mix(u32 rounds) {
    u64 x = 88172645463325252ull, sum = 0;
    while (rounds--) {
        x ^= x << 13, x ^= x >> 7, x ^= x << 17;
        sum += (u32)(x >> 32) % 1000003u;
    }
    return sum;
}

static __attribute__((noinline)) double series(u32 rounds) {
    double sum = 0, sign = 1;
    for (u32 i = 0; i < rounds; i++) sum += sign / (2.0 * (int)i + 1), sign = -sign;
    return 4 * sum;
}

/* Follows a ring of pointers through much memory and writes on the way. */
static __attribute__((noinline)) u64 memory(struct task *t) {
    u32 *cells = t->cells, at = 0, sum = 0;
    for (u32 i = 0; i < CELLS; i++) cells[i] = (i * 40503u + 12345u) % CELLS;
    for (u32 i = 0; i < t->rounds; i++) {
        u32 next = cells[at];
        cells[(at + 7) % CELLS] ^= 0;
        sum += next, at = (next + i) % CELLS;
    }
    return sum;
}

/* Loads and stores one word after the other. */
static __attribute__((noinline)) u64 copies(struct task *t) {
    volatile u32 *cells = t->cells;
    for (u32 i = 0; i < t->rounds; i++) cells[i % (CELLS / 2)] = cells[i % (CELLS / 2) + CELLS / 2] + i;
    return cells[1];
}

/* Each side of that alone. */
static __attribute__((noinline)) u64 loads(struct task *t) {
    volatile u32 *cells = t->cells;
    u64 sum = 0;
    for (u32 i = 0; i < t->rounds; i++) sum += cells[i % CELLS];
    return sum;
}

static __attribute__((noinline)) u64 stores(struct task *t) {
    volatile u32 *cells = t->cells;
    for (u32 i = 0; i < t->rounds; i++) cells[i % CELLS] = i;
    return cells[1];
}

/* Words at odd addresses. One of four lies across a 16 byte boundary. */
static __attribute__((noinline)) u64 unaligned(struct task *t) {
    volatile struct __attribute__((packed)) { u8 first; u32 cells[CELLS - 1]; } *odd = (void *)t->cells;
    for (u32 i = 0; i < t->rounds; i++) odd->cells[i % (CELLS / 2)] = odd->cells[i % (CELLS / 2) + CELLS / 2 - 1] + i;
    return odd->cells[1];
}

/* The shortest loop, all of it is overhead. */
static __attribute__((noinline)) u64 empty(u32 rounds) {
    for (u32 i = 0; i < rounds; i++) __asm__ volatile("");
    return rounds;
}

void part(struct task *t, int number) {
    switch (number) {
    case 0: t->result = primes(); break;
    case 1: t->result = mix(t->rounds); break;
    case 2: t->real = series(t->rounds); break;
    case 3: t->result = memory(t); break;
    case 4: t->result = copies(t); break;
    case 5: t->result = loads(t); break;
    case 6: t->result = stores(t); break;
    case UNALIGNED: t->result = unaligned(t); break;
    case 8: t->result = empty(t->rounds); break;
    }
}

void calculate(struct task *t) {
    t->result = primes() + mix(t->rounds);
    t->real = series(t->rounds);
    t->memory = memory(t);
}
