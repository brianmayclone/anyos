// Signed pointers (ARMv8.3): signing and checking gives the pointer back, and
// calls, jumps, returns and loads with a check do what those without one do.
typedef unsigned long u64;
#ifndef PHYSICAL
#define PHYSICAL "S3_3_C14_C0_5" // CNTPCTSS_EL0. Programs of macOS may read it, those of Linux and so QEMU may not.
#endif
static long sys(long n, long a, long b, long c) {
    register long x8 asm("x8") = n, x0 asm("x0") = a, x1 asm("x1") = b, x2 asm("x2") = c;
    asm volatile("svc 0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2) : "memory");
    return x0;
}
asm(".arch armv8.3-a\n"
    "plus_a: pacia x30, sp\n add x0, x0, #1\n retaa\n"
    "plus_b: pacib x30, sp\n add x0, x0, #2\n retab\n"
    // call(function, number, modifier): with key A, then B, then without a modifier
    "call: stp x29, x30, [sp, #-32]!\n str x19, [sp, #16]\n mov x19, x0\n mov x0, x1\n mov x9, x2\n"
    " mov x10, x19\n pacia x10, x9\n blraa x10, x9\n mov x10, x19\n pacib x10, x9\n blrab x10, x9\n"
    " mov x10, x19\n paciza x10\n blraaz x10\n mov x10, x19\n pacizb x10\n blrabz x10\n"
    " adr x10, 1f\n pacia x10, x9\n braa x10, x9\n mov x0, #0\n1: adr x10, 2f\n pacizb x10\n brabz x10\n mov x0, #0\n2: ldr x19, [sp, #16]\n ldp x29, x30, [sp], #32\n ret\n");
u64 call(void (*)(void), u64, u64);
void plus_a(void), plus_b(void);
#define SAME(sign, check) do { u64 p = (u64)&data[3], q = p; asm(".arch armv8.3-a\n" sign " %0, %1\n" check " %0, %1" : "+r"(q) : "r"(77ul)); good &= q == p; } while (0)
void _start(void) {
    static u64 data[1200];
    int good = 1;
    for (int i = 0; i < 1200; i++) data[i] = i * 3;
    SAME("pacia", "autia"); SAME("pacib", "autib"); SAME("pacda", "autda"); SAME("pacdb", "autdb");
    u64 p = (u64)&data[3], q = p, a, b, c;
    asm(".arch armv8.3-a\npacia %0, %1\nxpaci %0\npacda %0, %1\nxpacd %0" : "+r"(q) : "r"(5ul));
    good &= q == p;
    good = good && call(plus_a, 10, 5) == 14 && call(plus_b, 10, 9) == 18;
    u64 *base = data + 600;
    asm(".arch armv8.3-a\npacdza %0" : "+r"(base));
    asm(".arch armv8.3-a\nldraa %0, [%3]\nldraa %1, [%3, #4088]\nldraa %2, [%3, #-4096]" : "=&r"(a), "=&r"(b), "=&r"(c) : "r"(base));
    good = good && a == 600 * 3 && b == 1111 * 3 && c == 88 * 3;
    base = data + 600;
    asm(".arch armv8.3-a\npacdzb %1\nldrab %0, [%1, #16]!" : "=&r"(a), "+r"(base));
    good = good && a == 602 * 3 && base == data + 602;
    asm(".arch armv8.3-a\npacga %0, %3, %4\npacga %1, %3, %4\npacga %2, %4, %3" : "=&r"(a), "=&r"(b), "=&r"(c) : "r"(1234567ul), "r"(99ul));
    good = good && a == b && a != c && !(a << 32);
    // The counters of the time show one clock that only goes forward.
    u64 t[4];
    asm("isb\n mrs %0, cntvct_el0\n isb\n mrs %1, S3_3_C14_C0_6\n mrs %2, " PHYSICAL "\n isb\n mrs %3, cntvct_el0"
        : "=&r"(t[0]), "=&r"(t[1]), "=&r"(t[2]), "=&r"(t[3]));
    good = good && t[0] && t[0] <= t[1] && t[2] && t[0] <= t[3];
    sys(64, 1, (long)(good ? "good\n" : "wrong\n"), good ? 5 : 6);
    sys(93, !good, 0, 0);
}
