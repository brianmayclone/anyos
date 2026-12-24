// The vector registers of threads that share the CPUs must survive switches
// and signals. Uses AVX-512 where the system offers it, otherwise AVX or SSE.
#include <immintrin.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <unistd.h>

enum { THREADS = 24, ROUNDS = 300 };
static int level;
static volatile int failed, signals;

__attribute__((target("avx512f"))) static int zmm(uint64_t seed) {
    uint64_t in[8], low[8], high[8];
    uint16_t mask = (uint16_t)(seed * 40503u) | 1, got;
    for (int i = 0; i < 8; i++) in[i] = seed * 0x9e3779b97f4a7c15u + i;
    __asm__ volatile("vmovdqu64 %[in], %%zmm3\n vmovdqu64 %[in], %%zmm29\n kmovw %[m], %%k5\n"
                     "mov $20000, %%ecx\n1: pause\n dec %%ecx\n jnz 1b\n"
                     "vmovdqu64 %%zmm3, %[low]\n vmovdqu64 %%zmm29, %[high]\n kmovw %%k5, %%eax\n mov %%ax, %[g]\n"
                     : [low] "=m"(low), [high] "=m"(high), [g] "=m"(got)
                     : [in] "m"(in), [m] "r"((uint32_t)mask)
                     : "ecx", "eax", "xmm3", "xmm29", "k5", "cc");
    return !memcmp(in, low, 64) && !memcmp(in, high, 64) && got == mask;
}

__attribute__((target("avx"))) static int ymm(uint64_t seed) {
    uint64_t in[4], out[4];
    for (int i = 0; i < 4; i++) in[i] = seed * 0x9e3779b97f4a7c15u + i;
    __asm__ volatile("vmovdqu %1, %%ymm3\n mov $20000, %%ecx\n1: pause\n dec %%ecx\n jnz 1b\n vmovdqu %%ymm3, %0\n"
                     : "=m"(out) : "m"(in) : "ecx", "xmm3", "cc");
    return !memcmp(in, out, 32);
}

static int xmm(uint64_t seed) {
    uint64_t in[2] = {seed, ~seed}, out[2];
    __asm__ volatile("movdqu %1, %%xmm3\n mov $20000, %%ecx\n1: pause\n dec %%ecx\n jnz 1b\n movdqu %%xmm3, %0\n"
                     : "=m"(out) : "m"(in) : "ecx", "xmm3", "cc");
    return !memcmp(in, out, 16);
}

static int check(uint64_t seed) {
    return level == 512 ? zmm(seed) : level == 256 ? ymm(seed) : xmm(seed);
}

// The handler overwrites the registers of the interrupted code.
static void on_signal(int sig) {
    (void)sig;
    signals++;
    if (!check(0xdeadbeef)) failed = 2;
}

static void *work(void *arg) {
    uint64_t id = (uintptr_t)arg;
    for (int i = 0; i < ROUNDS && !failed; i++) {
        if (!check(id << 32 | i)) failed = 1;
        // Some threads leave the registers unused for a while.
        if (id % 3 == 0) sched_yield();
    }
    return 0;
}

// A child starts with the rounding mode of its parent, a new program with the
// usual one.
static int modes(const char *self) {
    unsigned mxcsr = _mm_getcsr();
    unsigned short word = 0x0b7f, got; // round up
    _mm_setcsr(mxcsr | 0x4000);
    __asm__ volatile("fldcw %0" : : "m"(word));
    pid_t child = fork();
    if (!child) {
        __asm__ volatile("fnstcw %0" : "=m"(got));
        if (!(_mm_getcsr() & 0x4000) || got != word) _exit(1);
        execl(self, self, "new", (char *)0);
        _exit(2);
    }
    int status = -1;
    waitpid(child, &status, 0);
    _mm_setcsr(mxcsr);
    word = 0x037f;
    __asm__ volatile("fldcw %0" : : "m"(word));
    if (status) printf("rounding modes: %x\n", status);
    return status == 0;
}

int main(int argc, char **argv) {
    if (argc > 1) {
        unsigned short got;
        __asm__ volatile("fnstcw %0" : "=m"(got));
        return (_mm_getcsr() & 0x6000) || (got & 0x0c00) ? 3 : 0;
    }
    __builtin_cpu_init();
    level = __builtin_cpu_supports("avx512f") ? 512 : __builtin_cpu_supports("avx") ? 256 : 128;
    if (!modes(argv[0])) failed = 3;
    struct sigaction act = {.sa_handler = on_signal, .sa_flags = SA_RESTART};
    sigaction(SIGALRM, &act, 0);
    struct itimerval every = {{0, 20000}, {0, 20000}};
    setitimer(ITIMER_REAL, &every, 0);
    pthread_t threads[THREADS];
    for (uintptr_t i = 0; i < THREADS; i++) pthread_create(&threads[i], 0, work, (void *)(i + 1));
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], 0);
    printf("%d bit, %d signals\n", level, signals);
    printf("linux_vector_state: %s\n", failed || !signals ? "FAIL" : "PASS");
    return failed || !signals;
}
