/* Programs that handle their own faults, as Java, .NET or Go do: the handler
 * sees the registers, changes them and lets the program go on elsewhere. */
#include <execinfo.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

/* Words of the machine state: exception state, registers. */
#if defined(__x86_64__)
enum { PC = 2 + 16, RESULT = 2 + 0, BASE = 2 + 2, SAVED = 2 + 1, LOAD = 3, TRAP = 0, ILLEGAL = 2 };
#define READ(from, result, kept) __asm__ volatile("movq (%%rcx), %%rax" : "=a"(result) : "c"(from), "b"(kept) : "memory")
#define POLL(from) __asm__ volatile("testl %%eax, (%0)" :: "c"(from) : "cc")
enum { POLL_SIZE = 2 };
#define BAD() __asm__ volatile("ud2")
#define STOP() __asm__ volatile("int3")
#else
enum { PC = 2 + 32, RESULT = 2 + 5, BASE = 2 + 1, SAVED = 2 + 9, LOAD = 4, TRAP = 4, ILLEGAL = 4 };
#define READ(from, result, kept) do { register uint64_t out __asm__("x5"); register const void *f __asm__("x1") = (from); \
    register uint64_t k __asm__("x9") = (kept); __asm__ volatile("ldr %0, [%1]" : "=r"(out) : "r"(f), "r"(k) : "memory"); result = out; } while (0)
#define POLL(from) __asm__ volatile("ldr wzr, [%0]" :: "r"(from))
enum { POLL_SIZE = 4 };
#define BAD() __asm__ volatile("udf #0")
#define STOP() __asm__ volatile("brk #1")
#endif

static volatile int seen, how, blocked;
static volatile uint64_t address, base, saved;
static char *volatile place;
static sigjmp_buf back;
static char other[65536] __attribute__((aligned(16)));

static void *chain[32];
static volatile int calls;
static void handler(int signal, siginfo_t *info, void *context) {
    uint64_t *machine = ((uint64_t **)context)[6];
    char here;
    seen = signal;
    address = (uint64_t)info->si_addr;
    base = machine[BASE];
    saved = machine[SAVED];
    place = &here;
    sigset_t now;
    pthread_sigmask(SIG_BLOCK, NULL, &now);
    blocked = sigismember(&now, signal);
    switch (how) {
    case 0: machine[RESULT] = 4711; machine[PC] += LOAD; break;
    case 1: machine[PC] += POLL_SIZE; break;
    case 2: siglongjmp(back, 5);
    case 3: machine[PC] += signal == SIGTRAP ? TRAP : ILLEGAL; break;
    case 5: calls = backtrace(chain, 32); machine[PC] += POLL_SIZE; break;
    case 4: mprotect((void *)(address & -(uint64_t)getpagesize()), getpagesize(), PROT_READ | PROT_WRITE); break;
    }
}
static int is_blocked(int signal) {
    sigset_t now;
    pthread_sigmask(SIG_BLOCK, NULL, &now);
    return sigismember(&now, signal);
}
static double keep_double(double x) { POLL((void *)0x48); return x * 2; }

/* A handler can tell which function failed and who called it. */
__attribute__((noinline)) static int fails(void) { POLL((void *)0x50); return getpid() + ++seen; }
__attribute__((noinline)) static int calls_it(void) { return fails() + 1; }
static int in(void *address, void *start) { return (uintptr_t)address - (uintptr_t)start < 64; }
static int told(void) {
    how = 5;
    calls_it();
    for (int i = 0; i + 1 < calls; i++)
        if (in(chain[i], (void *)fails)) return in(chain[i + 1], (void *)calls_it);
    return 0;
}

typedef int function(void);
static void code(uint32_t *to, int value) {
#if defined(__x86_64__)
    const unsigned char bytes[] = {0xb8, value, 0, 0, 0, 0xc3}; /* mov eax, value; ret */
    memcpy(to, bytes, sizeof bytes);
#else
    to[0] = 0x52800000 | value << 5; /* mov w0, value */
    to[1] = 0xd65f03c0;
#endif
    __builtin___clear_cache((char *)to, (char *)(to + 2));
}

static void *all(void *unused) {
    uint64_t r = 0;
    how = 0;
    for (int i = 0; i < 1000; i++) {
        r = 0;
        READ((void *)(uint64_t)(8 + i), r, 0x1234567890 + i);
        if (r != 4711 || address != 8 + i || base != 8 + i || saved != 0x1234567890 + i) break;
        r = 1;
    }
    CHECK(r == 1 && (seen == SIGSEGV || seen == SIGBUS) && blocked == 1 && !is_blocked(seen));

    how = 1;
    seen = 0;
    POLL((void *)0x40);
    CHECK(seen && address == 0x40);
    seen = 0;
    CHECK(keep_double(1.25) == 2.5 && seen);

    how = 2;
    int jumped = 0;
    for (int i = 0; i < 100; i++) {
        volatile int kept = i;
        const int n = sigsetjmp(back, 1);
        if (!n) *(volatile int *)0x10 = 1;
        jumped += n == 5 && kept == i && !is_blocked(seen);
    }
    CHECK(jumped == 100);

    how = 3;
    seen = 0;
    BAD();
    CHECK(seen == SIGILL);
    STOP();
    CHECK(seen == SIGTRAP);

    how = 4;
    char *page = mmap(NULL, 16384, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
    page[100] = 7;
    CHECK(page[100] == 7 && address == (uint64_t)page + 100);
    mprotect(page, 16384, PROT_NONE);
    memset(page, 1, 200);
    CHECK(page[199] == 1);
    munmap(page, 16384);

    stack_t stack = {.ss_sp = other, .ss_size = sizeof other}, old = {0}, none = {.ss_flags = SS_DISABLE};
    CHECK(told());
    CHECK(!sigaltstack(&stack, &old));
    CHECK(told());
    how = 0;
    READ((void *)16, r, 1);
    CHECK(r == 4711 && place >= other && place < other + sizeof other);
    CHECK(!sigaltstack(&none, &old) && old.ss_sp == other);
    READ((void *)16, r, 1);
    CHECK(r == 4711 && !(place >= other && place < other + sizeof other));
    return unused;
}

/* ARM64 ignores the upper byte of an address, and C++ marks names there. */
static void marks(void) {
#if defined(__aarch64__)
    uint64_t words[8] = {1, 2, 3, 4, 5, 6, 7, 8};
    uint64_t *volatile p = (uint64_t *)((uintptr_t)words | (uintptr_t)0x80 << 56);
    uint64_t sum = 0;
    for (volatile int i = 0; i < 8; i++) sum += p[i];
    CHECK(sum == 36);
    p[2] = 30;
    __atomic_fetch_add(&p[3], 5, __ATOMIC_SEQ_CST);
    CHECK(words[2] == 30 && words[3] == 9 && (uintptr_t)p >> 56 == 0x80);
    p[4] = (uintptr_t)p;
    uint64_t *volatile next = *(uint64_t *volatile *)&p[4];
    CHECK(next == p && *next == 1);
    char name[32], *volatile text = (char *)((uintptr_t)name | (uintptr_t)0x80 << 56);
    memcpy(text, "a name of a type", 17);
    CHECK(strlen(text) == 16 && !strcmp(text, name) && text[0] == 'a');
    __uint128_t both = 0;
    __asm__ volatile("ldr %q0, [%1]" : "=w"(both) : "r"(p) : "memory");
    CHECK((uint64_t)both == 1 && (uint64_t)(both >> 64) == 2);
    /* Bad also without its mark. */
    uint64_t r = 0;
    READ((void *)((uintptr_t)0x80 << 56 | 16), r, 1);
    CHECK(r == 4711);
#endif
}

int main(void) {
    struct sigaction action = {0};
    action.sa_sigaction = handler;
    action.sa_flags = SA_SIGINFO | SA_ONSTACK;
    const int signals[] = {SIGSEGV, SIGBUS, SIGILL, SIGTRAP};
    for (int i = 0; i < 4; i++) sigaction(signals[i], &action, NULL);
    all(NULL);
    pthread_t thread;
    pthread_create(&thread, NULL, all, NULL);
    pthread_join(thread, NULL);
    marks();

    /* Code that the program writes and replaces. */
    uint32_t *made = mmap(NULL, 16384, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANON, -1, 0);
    int right = 0;
    for (int i = 0; i < 100; i++) {
        code(made, i);
        right += ((function *)made)() == i;
    }
    CHECK(right == 100);

    /* Without a handler the fault ends the process. */
    signal(SIGSEGV, SIG_DFL);
    signal(SIGBUS, SIG_DFL);
    fflush(stdout);
    int status = 0;
    const pid_t child = fork();
    if (!child) *(volatile int *)0x10 = 1;
    extern int waitpid(pid_t, int *, int);
    CHECK(waitpid(child, &status, 0) == child && ((status & 127) == SIGSEGV || (status & 127) == SIGBUS));

    printf("faults: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
