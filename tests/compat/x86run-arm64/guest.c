/* Test program for libx86run, without libraries. check.py builds it for x86-64
 * and i386 together with the calculations in parts.c. */
#include "tasks.h"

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

/* Nobody waits here. The writer always stores the same number at two places,
 * and whoever loads them the other way round never sees an older first one. */
static void stream(struct task *t, int writer) {
    volatile u32 *first = t->cells, *second = t->cells + CELLS / 2, *end = t->cells + CELLS - 1;
    if (writer) {
        for (u32 i = 1; !*end; i++) first[(i & 7) * 64] = i, second[(i & 7) * 64 + 32] = i;
        return;
    }
    while (!second[32]) __builtin_ia32_pause();
    for (u32 i = 0; i < t->rounds; i++) {
        u32 late = second[(i & 7) * 64 + 32], early = first[(i & 7) * 64];
        if ((int)(early - late) < 0) t->result++;
    }
    *end = 1;
}

static u32 (*volatile changed)(void);

/* One access to memory that the program must not touch. */
static void wrong(struct task *t) {
    void *hole = (void *)(long)t->hole, *from = t->cells, *to = t->cells + 4096;
    long count = 4096;
#ifdef __i386__
    u64 nothing = 0;
#else
    unsigned __int128 nothing = 0;
#endif
    u32 value = 1;
    switch (t->rounds) {
    case JUMP: ((void (*)(void))hole)(); break;
    case LOAD: __asm__ volatile("mov (%1), %0" : "=r"(value) : "r"(hole)); break;
    case STORE: __asm__ volatile("mov %0, (%1)" :: "r"(value), "r"(hole)); break;
    case LOAD80: __asm__ volatile("fldt (%1); fstpl %0" : "=m"(t->real) : "r"(hole)); break;
    case STORE80: __asm__ volatile("fld1; fstpt (%0)" :: "r"(hole) : "memory"); break;
    case COPY_FROM: from = hole; __asm__ volatile("rep movsb" : "+S"(from), "+D"(to), "+c"(count) :: "memory"); break;
    case COPY_TO: to = hole; __asm__ volatile("rep movsb" : "+S"(from), "+D"(to), "+c"(count) :: "memory"); break;
    case FILL: to = hole; __asm__ volatile("rep stosb" : "+D"(to), "+c"(count) : "a"(0) : "memory"); break;
    case SAVE: __asm__ volatile("fxsave (%0)" :: "r"(hole) : "memory"); break;
    case LOAD16: __asm__ volatile("movaps (%0), %%xmm0" :: "r"(hole) : "xmm0"); break;
    case ACROSS: __asm__ volatile("lock; addl $1, (%0)" :: "r"((u8 *)hole - 2) : "memory"); break;
    case TEST_IT: __asm__ volatile("test %%eax, (%0); xor %%eax, %%eax" :: "r"(hole) : "eax"); break;
    case COMPARE: __asm__ volatile("cmp %%ecx, (%0); xor %%eax, %%eax" :: "r"(hole) : "eax"); break;
    case FORGET: __asm__ volatile("mov (%0), %%eax; mov $1, %%eax" :: "r"(hole) : "eax"); break;
    case FORGET16: __asm__ volatile("movaps (%0), %%xmm0; xorps %%xmm0, %%xmm0" :: "r"(hole) : "xmm0"); break;
    case FORGET80: __asm__ volatile("fldt (%0); fstp %%st(0)" :: "r"(hole)); break;
    case PROBE: /* like programs for Windows touch each page of a large frame */
        hole = (u8 *)hole - 4096;
        __asm__ volatile("1: test %%eax, (%0); add $4096, %0; dec %1; jnz 1b" : "+r"(hole), "+r"(value) :: "cc");
        value = 2;
        __asm__ volatile("1: test %%eax, (%0); add $4096, %0; dec %1; jnz 1b" : "+r"(hole), "+r"(value) :: "cc");
        break;
    case LOCKED: __asm__ volatile("lock; cmpxchg8b (%1)" : "+A"(nothing) : "r"(hole) : "memory"); break;
    }
}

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
    case STREAM: stream(t, 1); break;
    case WATCH: stream(t, 0); break;
    case COUNT:
        for (u32 i = 0; i < t->rounds; i++) __asm__ volatile("lock; incl %0" : "+m"(t->cells[0]));
        break;
    case WRONG: wrong(t); break;
    case DIVIDE: divide(t); break;
    default: part(t, test - PART); break;
    }
    call(CALL_EXIT, 0);
    __builtin_unreachable();
}
