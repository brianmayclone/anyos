/* Test program for libx86run, without libraries. check.py builds it for x86-64
 * and i386, and its calculations also for the host to compare the results. */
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
    case 5: t->result = empty(t->rounds); break;
    }
}

void calculate(struct task *t) {
    t->result = primes() + mix(t->rounds);
    t->real = series(t->rounds);
    t->memory = memory(t);
}

#if defined __x86_64__ || defined __i386__
static long call(long number, long a) {
    long result;
#ifdef __i386__
    __asm__ volatile("int $0x80" : "=a"(result) : "a"(number), "b"(a) : "memory");
#else
    __asm__ volatile("syscall" : "=a"(result) : "a"(number), "D"(a) : "rcx", "r11", "memory");
#endif
    return result;
}

/* Another thread writes the data and then the flag. x86 keeps this order. */
static void messages(struct task *t, int writer) {
    volatile u32 *data = t->cells, *flag = t->cells + 1024;
    for (u32 i = 1; i <= t->rounds; i++) {
        if (writer) {
            while (flag[1024] != i - 1) __builtin_ia32_pause();
            data[0] = i, flag[0] = i;
        } else {
            while (flag[0] != i) __builtin_ia32_pause();
            if (data[0] != i) t->result++;
            flag[1024] = i;
        }
    }
}

static u32 (*volatile changed)(void);

#ifdef __i386__
__attribute__((regparm(3)))
#endif
__attribute__((section(".text.start"), noreturn)) void
_start(struct task *t, int test) {
    switch (test) {
    case CALCULATE: calculate(t); break;
    case CALLS:
        for (u32 i = 0; i < t->rounds; i++) t->result += call(CALL_ADD, i);
        break;
    case TRAP: __asm__ volatile("mov $1f, %%edx; mov $0x1234567, %%ecx; int3; 1:" ::: "ecx", "edx"); break;
    case REPAIR: { /* the host adds the memory when the access fails */
        u32 value;
        __asm__ volatile("mov $77, %%ecx; mov (%1), %0; add %%ecx, %0" : "=r"(value) : "r"(t->hole) : "ecx");
        t->result = value;
        break;
    }
    case ODD: { /* atomic, but across the end of a cache line */
        u32 *odd = (u32 *)((u8 *)t->cells + 62);
        for (u32 i = 0; i < t->rounds; i++) __asm__ volatile("lock; addl $1, %0" : "+m"(*odd));
        t->result = *(volatile u32 *)odd;
        break;
    }
    case CHANGE: { /* mov $i, %eax; ret */
        u8 *code = (u8 *)t->cells;
        for (u32 i = 0; i < t->rounds; i++) {
            code[0] = 0xb8, *(u32 *)(code + 1) = i, code[5] = 0xc3;
            call(CALL_FORGET, (long)code);
            changed = (u32(*)(void))code;
            t->result += changed();
        }
        break;
    }
    case SEGMENT: {
        long value;
#ifdef __i386__
        __asm__("mov %%fs:8, %0" : "=r"(value));
#else
        __asm__("mov %%gs:8, %0" : "=r"(value));
#endif
        t->result = value;
        break;
    }
    case WRITE: messages(t, 1); break;
    case READ: messages(t, 0); break;
    case COUNT:
        for (u32 i = 0; i < t->rounds; i++) __asm__ volatile("lock; incl %0" : "+m"(t->cells[0]));
        break;
    default: part(t, test - PART); break;
    }
    call(CALL_EXIT, 0);
    __builtin_unreachable();
}
#endif
