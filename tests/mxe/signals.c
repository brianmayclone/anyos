/* Signals that arrive while a macOS program computes and calls nothing.
 * Registers, flags, vector registers, the 128 bytes below the stack pointer
 * and the thread's own data must survive. */
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <sys/ucontext.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
static volatile sig_atomic_t ticks, wrong, stop;
static volatile int ready;
static _Thread_local volatile long own;
static pthread_key_t key;

#if defined(__x86_64__)
static unsigned long gs_self(void) { unsigned long v; __asm__("mov %%gs:0, %0" : "=r"(v)); return v; }
static int has_avx(void) {
    unsigned a = 1, b, c = 0, d;
    __asm__("cpuid" : "+a"(a), "=b"(b), "+c"(c), "=d"(d));
    return (c >> 27 & 3) == 3;
}
static int avx;
#define CLOBBER() do { if (avx) __asm__ volatile("vzeroall" ::: "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9", "xmm10", "xmm11", "xmm12", "xmm13", "xmm14", "xmm15"); } while (0)
#else
static const int avx = 0;
#define CLOBBER() __asm__ volatile("movi v7.2d, #0\nmovi v16.2d, #0\nmovi v31.2d, #0\nmov x3, #0\nmov x9, #0\nmov x15, #0\nadds xzr, xzr, xzr" ::: "v7", "v16", "v31", "x3", "x9", "x15", "cc")
#endif

#if defined(__x86_64__)
#define PAUSE() __asm__ volatile("pause")
#else
#define PAUSE() __asm__ volatile("yield")
#endif
static void on_tick(int n) {
    ticks++;
    /* Uses what the interrupted code uses. */
    if (own == 0 || pthread_getspecific(key) != (void *)own) wrong++;
    char text[64];
    snprintf(text, sizeof text, "%d %.3f", n, 1.5 * ticks);
    CLOBBER();
    errno = 99;
}

/* Returns the number of rounds that went wrong. */
#if defined(__x86_64__)
static long compute(int rounds) {
    long bad = 0;
    for (int r = 0; r < rounds; r++) {
        unsigned long a = 0x1122334455667788, n = 20000000, sum = 0, diff = 0;
        double x = 1.5, y = 0;
        unsigned long upper[4] = {a, a + 1, a + 2, a + 3}, after[4] = {a, a + 1, a + 2, a + 3};
        unsigned long self = gs_self();
        if (avx) __asm__ volatile("vmovdqu %0, %%ymm9" : : "m"(upper) : "xmm9");
        __asm__ volatile(
            "movq %[x], %%xmm7; pxor %%xmm15, %%xmm15; mov %[a], %%rcx; mov %[a], %%r11; mov %[a], %%rax\n"
            "mov %[a], -8(%%rsp); mov %[a], -128(%%rsp); stc\n"
            /* The carry flag stays set through the whole loop. */
            "1: addsd %%xmm7, %%xmm15; lea 1(%[sum]), %[sum]; dec %[n]; jnz 1b\n"
            "sbb %[d], %[d]; not %[d]\n"
            "xor %[a], %%rcx; xor %[a], %%r11; xor %[a], %%rax; or %%rcx, %[d]; or %%r11, %[d]; or %%rax, %[d]\n"
            "mov -8(%%rsp), %%rax; xor %[a], %%rax; or %%rax, %[d]; mov -128(%%rsp), %%rax; xor %[a], %%rax; or %%rax, %[d]\n"
            "movq %%xmm15, %[y]\n"
            : [n] "+r"(n), [sum] "+r"(sum), [d] "+r"(diff), [y] "=r"(y)
            : [a] "r"(a), [x] "r"(x) : "rax", "rcx", "r11", "xmm7", "xmm15", "cc", "memory");
        if (avx) __asm__ volatile("vmovdqu %%ymm9, %0; vzeroupper" : "=m"(after));
        bad += diff != 0 || sum != 20000000 || y != 30000000.0 || memcmp(upper, after, sizeof upper) || self != gs_self() ||
               pthread_getspecific(key) != (void *)own;
    }
    return bad;
}
#else
static long compute(int rounds) {
    long bad = 0;
    for (int r = 0; r < rounds; r++) {
        unsigned long a = 0x1122334455667788, n = 20000000, sum = 0, diff = 0;
        double x = 1.5, y = 0;
        __asm__ volatile(
            "fmov d7, %[x]\nmovi v16.2d, #0\ndup v31.2d, %[a]\nmov x3, %[a]\nmov x9, %[a]\nmov x15, %[a]\n"
            "stur %[a], [sp, #-8]\nstur %[a], [sp, #-128]\ncmp xzr, xzr\n"
            /* The carry flag stays set through the whole loop. */
            "1: fadd d16, d16, d7\nadd %[sum], %[sum], #1\nsub %[n], %[n], #1\ncbnz %[n], 1b\n"
            "cset %[d], cc\n"
            "eor x3, x3, %[a]\neor x9, x9, %[a]\neor x15, x15, %[a]\norr %[d], %[d], x3\norr %[d], %[d], x9\norr %[d], %[d], x15\n"
            "ldur x3, [sp, #-8]\neor x3, x3, %[a]\norr %[d], %[d], x3\nldur x3, [sp, #-128]\neor x3, x3, %[a]\norr %[d], %[d], x3\n"
            "mov x3, v31.d[1]\neor x3, x3, %[a]\norr %[d], %[d], x3\nfmov %[y], d16\n"
            : [n] "+r"(n), [sum] "+r"(sum), [d] "+r"(diff), [y] "=r"(y)
            : [a] "r"(a), [x] "r"(x) : "x3", "x9", "x15", "v7", "v16", "v31", "cc", "memory");
        bad += diff != 0 || sum != 20000000 || y != 30000000.0 || pthread_getspecific(key) != (void *)own;
    }
    return bad;
}
#endif

static void *thread(void *p) {
    own = (long)p;
    pthread_setspecific(key, p);
    __atomic_add_fetch(&ready, 1, __ATOMIC_SEQ_CST);
    sigset_t tick;
    sigemptyset(&tick);
    sigaddset(&tick, SIGALRM);
    pthread_sigmask(SIG_UNBLOCK, &tick, NULL);
    return (void *)compute(30);
}
static void on_stop(int n) { (void)n; stop = 1; }

/* Results of functions of the system, while signals arrive around them. */
static volatile int calls_seen;
static void on_call(int n) { char b[32]; (void)n; snprintf(b, sizeof b, "%d %g", 77, 7.5); calls_seen += (int)strlen(b) == 6; }
static int results(void) {
    int bad = 0; pid_t me = getpid();
    struct timespec from, now; clock_gettime(CLOCK_MONOTONIC, &from);
    /* Each alarm is set after the one before it, so slow ones cannot keep the
       program from getting anywhere. */
    struct itimerval once = {{0, 0}, {0, 150}};
    int seen = -1;
    do for (int i = 0; i < 1000; i++) {
        if (seen != calls_seen) { seen = calls_seen; setitimer(ITIMER_REAL, &once, NULL); }
        bad += getpid() != me; bad += atoi("1234") != 1234; bad += strtod("2.25", NULL) != 2.25; bad += strlen("seven..") != 7;
        clock_gettime(CLOCK_MONOTONIC, &now);
    } while (now.tv_sec - from.tv_sec < 2);
    return bad;
}
static char *volatile where; static volatile int told;
static void on_other(int s) { char here; stack_t now; sigaltstack(NULL, &now); told = now.ss_flags; where = &here; }
/* Returns its argument + 7, but only after a signal. */
long endless(long n);
extern char endless_out[];
#ifdef __aarch64__
__asm__(".globl _endless\n.p2align 2\n_endless: mov x9, x0\n mov x10, #0\n1: add x10, x10, #1\n str x9, [sp, #-16]\n b 1b\n"
        ".globl _endless_out\n_endless_out: ldr x11, [sp, #-16]\n cmp x11, x9\n csel x9, x9, xzr, eq\n add x0, x9, x10\n ret\n");
static void on_away(int s, siginfo_t *i, void *p) {
    ucontext_t *u = p;
    u->uc_mcontext->__ss.__pc = (unsigned long)endless_out;
    u->uc_mcontext->__ss.__x[10] = 7;
}
#else
__asm__(".globl _endless\n_endless: xor %eax, %eax\n1: inc %rax\n mov %rdi, -16(%rsp)\n jmp 1b\n"
        ".globl _endless_out\n_endless_out: cmp -16(%rsp), %rdi\n jne 2f\n add %rdi, %rax\n2: ret\n");
static void on_away(int s, siginfo_t *i, void *p) {
    ucontext_t *u = p;
    u->uc_mcontext->__ss.__rip = (unsigned long)endless_out;
    u->uc_mcontext->__ss.__rax = 7;
}
#endif
int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
#if defined(__x86_64__)
    avx = has_avx();
#endif
    pthread_key_create(&key, NULL);
    own = 1;
    pthread_setspecific(key, (void *)1);
    struct sigaction a = {0};
    a.sa_handler = on_tick;
    a.sa_flags = SA_RESTART;
    sigaction(SIGALRM, &a, NULL);
    struct itimerval every = {{0, 20000}, {0, 20000}}, off = {{0, 0}, {0, 0}};
    setitimer(ITIMER_REAL, &every, NULL);
    CHECK(compute(40) == 0);
    int alone = ticks;
    CHECK(alone >= 5);

    /* The handler looks at values that a new thread has yet to set. */
    pthread_t t[4];
    sigset_t tick, before;
    sigemptyset(&tick);
    sigaddset(&tick, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &tick, &before);
    for (long i = 0; i < 4; i++) pthread_create(&t[i], NULL, thread, (void *)(i + 2));
    while (ready < 4) usleep(1000);
    pthread_sigmask(SIG_SETMASK, &before, NULL);
    /* Some of the signals go to a certain thread. */
    for (int i = 0; i < 20; i++) { pthread_kill(t[i % 4], SIGALRM); struct timespec w = {0, 5000000}; nanosleep(&w, NULL); }
    long bad = 0;
    for (int i = 0; i < 4; i++) { void *r; pthread_join(t[i], &r); bad += (long)r; }
    CHECK(bad == 0);
    CHECK(ticks > alone);
    setitimer(ITIMER_REAL, &off, NULL);
    CHECK(wrong == 0);

    signal(SIGALRM, on_call);
    int bad_results = results();
    setitimer(ITIMER_REAL, &off, NULL);
    if (bad_results) printf("%d of the results are wrong\n", bad_results);
    CHECK(bad_results == 0);
    CHECK(calls_seen > 100);

    /* A loop that only a signal can end. */
    signal(SIGALRM, on_stop);
    alarm(1);
    while (!stop) PAUSE();
    CHECK(stop);

    /* A handler that asks for it runs on the other stack, in a loop and in a call. */
    static char other[65536] __attribute__((aligned(16)));
    stack_t stack = {other, sizeof other, 0}, none = {0, 0, SS_DISABLE};
    CHECK(!sigaltstack(&stack, NULL));
    struct sigaction there = {0};
    there.sa_handler = on_other; there.sa_flags = SA_ONSTACK;
    sigaction(SIGALRM, &there, NULL);
    for (int i = 0; i < 2; i++) {
        where = 0;
        if (i) raise(SIGALRM); else { alarm(1); while (!where) PAUSE(); }
        CHECK(where > other && where < other + sizeof other);
        CHECK(told & SS_ONSTACK);
    }
    there.sa_flags = 0; where = 0;
    sigaction(SIGALRM, &there, NULL); raise(SIGALRM);
    CHECK(where && !(where > other && where < other + sizeof other));
    CHECK(!sigaltstack(&none, NULL));

    /* The handler gets the registers of the loop and may send it somewhere else, as Go does. */
    struct sigaction away = {0};
    away.sa_sigaction = on_away; away.sa_flags = SA_SIGINFO;
    sigaction(SIGALRM, &away, NULL);
    for (int i = 0; i < 20; i++) {
        struct itimerval soon = {{0, 0}, {0, 3000 + i * 100}};
        setitimer(ITIMER_REAL, &soon, NULL);
        CHECK(endless(1000 + i) == 1000 + i + 7);
    }

    /* The default action ends a program that computes. */
    pid_t p = fork();
    if (!p) { signal(SIGALRM, SIG_DFL); alarm(1); for (;;) PAUSE(); }
    int st = 0;
    CHECK(waitpid(p, &st, 0) == p && WIFSIGNALED(st) && WTERMSIG(st) == SIGALRM);
    printf("signals: %d ticks, avx %d\n", (int)ticks, avx);
    printf("signals: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
