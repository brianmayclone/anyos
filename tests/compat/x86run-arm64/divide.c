/* Divisions of the guest. The host looks at those that fail and goes on
 * behind them, at the address in EBX. */
#include "tasks.h"

#define RUN(before, instruction, divisor) \
    __asm__ volatile("mov $1f, %%ebx;" before instruction " " divisor "; 1:" : "+a"(low), "+d"(high) : "c"(by) : "ebx", "cc")
#define EACH(size, instruction, divisor, zero, sign) \
    case size: RUN("", "div" instruction, divisor); break; \
    case size | SIGNED: RUN("", "idiv" instruction, divisor); break; \
    case size | SHORT: RUN(zero, "div" instruction, divisor); break; \
    case size | SIGNED | SHORT: RUN(sign, "idiv" instruction, divisor); break

void divide(struct task *t) {
    struct division *d = (struct division *)t->cells;
    for (u32 i = 0; i < t->rounds; i++) {
        long low = d[i].low, high = d[i].high, by = d[i].by;
        t->result = i;
        __asm__ volatile("" ::: "memory");
        switch (d[i].kind) {
            EACH(0, "b", "%%cl", "", "");
            EACH(1, "w", "%%cx", "xor %%edx, %%edx;", "cwtd;");
            EACH(2, "l", "%%ecx", "xor %%edx, %%edx;", "cltd;");
#ifndef __i386__
            EACH(3, "q", "%%rcx", "xor %%edx, %%edx;", "cqto;");
#endif
        }
        d[i].low = (unsigned long)low, d[i].high = (unsigned long)high;
    }
}
