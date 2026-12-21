// SPDX-License-Identifier: MIT
// Linux i386 raw INT 0x80 layouts without a host multilib dependency.
typedef unsigned U32;
typedef unsigned long long U64;
typedef struct { U32 base, flags, size; } Stack;
typedef struct { U32 fn, flags, restorer; U64 mask; } Action;
typedef struct { U32 flags, link; Stack stack; U32 regs[22]; U64 mask; } Context;
_Static_assert(sizeof(Action) == 20 && sizeof(Context) == 116, "i386 signal ABI");
enum { EXIT = 1, WRITE = 4, GETPID = 20, KILL = 37, OLD_MASK = 126, ACTION = 174,
       MASK = 175, SUSPEND = 179, ALTSTACK = 186, ILL = 4, USR1 = 10, SEGV = 11, USR2 = 12 };
enum { INFO = 4, RESTORER = 0x04000000, ONSTACK = 0x08000000 };
#define BIT(sig) (1u << ((sig) - 1))
#define CALL(n,a,b,c,d) call(n,(U32)(a),(U32)(b),(U32)(c),(U32)(d))
#define CHECK(test) do { if (!(test)) finish(__LINE__); } while (0)
#define GUARD 0xa53c4175u

static unsigned char alt[32768] __attribute__((aligned(64)));
static volatile int caught, faults;
static U32 pid;

static int call(U32 n, U32 a, U32 b, U32 c, U32 d) {
    __asm__ volatile ("int $0x80" : "+a"(n) : "b"(a), "c"(b), "d"(c), "S"(d) : "memory", "cc");
    return (int)n;
}
__attribute__((noreturn)) static void finish(int code) {
    CALL(EXIT, code, 0, 0, 0);
    __builtin_unreachable();
}
__attribute__((naked)) static void restore(void) {
    __asm__ volatile ("mov $173, %eax; int $0x80");
}

static void handler(int sig, U32 *info, Context *ctx) {
    U64 mask = 0;
    Stack old;
    CHECK((U32)&mask - (U32)alt < sizeof(alt));
    CHECK(CALL(ALTSTACK, 0, &old, 0, 0) == 0 && old.flags == 1);
    CHECK(CALL(ALTSTACK, &old, 0, 0, 0) == -1);
    CHECK(ctx->stack.base == (U32)alt && ctx->stack.size == sizeof(alt));
    unsigned short cs, ss;
    __asm__ volatile ("mov %%cs,%0; mov %%ss,%1" : "=r"(cs), "=r"(ss));
    CHECK(info[0] == (U32)sig && ctx->regs[15] == cs && ctx->regs[18] == ss);
    CHECK(ctx->regs[19] != 0 && CALL(MASK, 2, 0, &mask, 8) == 0);
    CHECK(mask & BIT(sig));
    if (sig == ILL) {
        CHECK(info[2] == 2 && info[3] == ctx->regs[14]);
        CHECK(ctx->regs[12] == 6 && !ctx->regs[13]);
        ctx->regs[14] += 2; // skip UD2
        ++faults;
        return;
    }
    if (sig == SEGV) {
        CHECK(!faults++ && info[2] == 1 && info[3] == 0);
        CHECK(ctx->regs[12] == 14 && !ctx->regs[21]);
        U32 *fp = (U32 *)ctx->regs[19];
        CHECK((fp[2] & 0xffff) == 0x1fff); // ST(0) = zero, ST(1) = one
        fp[0] |= 0x400;
        ctx->regs[11] = 123;
        ctx->regs[14] += 2;  // skip the faulting mov (%eax),%eax
        __asm__ volatile ("fninit; pxor %%xmm0, %%xmm0" ::: "xmm0");
        return;
    }
    CHECK(sig == USR1 && info[3] == pid && (mask & BIT(USR2)));
    ++caught;
}

void _start(void) {
    pid = CALL(GETPID, 0, 0, 0, 0);
    struct { Stack stack; U32 end; } old = {{0}, GUARD};
    Stack stack = {(U32)alt, 0, sizeof(alt)}, disable = {0, 2, 0};
    CHECK(!CALL(ALTSTACK, &stack, &old, 0, 0) && old.stack.flags == 2 && old.end == GUARD);
    struct { Action action; U32 end; } prev = {{0}, GUARD};
    Action a = {(U32)handler, INFO | ONSTACK, 0, BIT(USR2)};
    CHECK(CALL(ACTION, USR1, &a, 0, 4) == -22);
    CHECK(CALL(ACTION, USR1, 0, -4, 8) == -14);
    CHECK(!CALL(ACTION, USR1, &a, &prev, 8) && !prev.action.fn && prev.end == GUARD);
    CHECK(!CALL(ACTION, USR1, 0, &prev, 8));
    CHECK(prev.action.fn == a.fn && prev.action.mask == a.mask && prev.end == GUARD);
    struct { U32 low, end; } block = {BIT(USR1), GUARD}, mask = {0, GUARD};
    CHECK(!CALL(OLD_MASK, 0, &block, &mask, 0) && mask.end == GUARD);
    CHECK(!CALL(KILL, pid, USR1, 0, 0) && !caught);
    CHECK(!CALL(OLD_MASK, 1, &block, &mask, 0) && caught == 1);
    CHECK((mask.low & BIT(USR1)) && mask.end == GUARD);
    CHECK(!CALL(OLD_MASK, 2, 0, &mask, 0) && !mask.low && mask.end == GUARD);
    U64 empty = 0;
    CHECK(!CALL(OLD_MASK, 0, &block, 0, 0));
    CHECK(!CALL(KILL, pid, USR1, 0, 0) && caught == 1);
    CHECK(CALL(SUSPEND, &empty, 8, 0, 0) == -4 && caught == 2);
    CHECK(!CALL(OLD_MASK, 1, &block, &mask, 0) && (mask.low & BIT(USR1)));
    a.flags |= RESTORER;
    a.restorer = (U32)restore;
    CHECK(!CALL(ACTION, SEGV, &a, 0, 8));
    int value, simd;
    __asm__ volatile ("fninit; fld1; fldz");
    __asm__ volatile ("movd %2, %%xmm0; xor %%eax, %%eax; mov (%%eax), %%eax; movd %%xmm0, %1"
                      : "=a"(value), "=r"(simd) : "r"(99) : "xmm0", "memory", "cc");
    CHECK(value == 123 && simd == 99 && faults == 1);
    int zero, one;
    unsigned short control;
    __asm__ volatile ("fnstcw %0; fistpl %1; fistpl %2; fninit"
                      : "=m"(control), "=m"(zero), "=m"(one));
    CHECK((control & 0x400) && !zero && one == 1);
    CHECK(!CALL(ACTION, ILL, &a, 0, 8));
    __asm__ volatile ("ud2; ud2" ::: "memory");
    CHECK(faults == 3);
    CHECK(!CALL(ALTSTACK, &disable, &old, 0, 0) && old.stack.flags == 0);
    CHECK(old.stack.base == (U32)alt && old.stack.size == sizeof(alt) && old.end == GUARD);
    static const char ok[] = "LXE_SIGNAL32_OK\n";
    CALL(WRITE, 1, ok, sizeof(ok) - 1, 0);
    finish(0);
}
