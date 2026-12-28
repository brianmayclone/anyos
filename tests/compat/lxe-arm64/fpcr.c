/* Each thread keeps its own floating point settings: next to other threads,
 * through system calls and signals, and in new threads and processes. */
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/wait.h>
#include <unistd.h>

enum { UP = 1 << 22, DOWN = 2 << 22, FLUSH = 1 << 24, ALTERNATE = 7 /* FIZ, AH and NEP of FEAT_AFP */ };
static int failed;
static unsigned further;
static volatile sig_atomic_t seen;

static uint64_t get(void) {
    uint64_t value;
    __asm__ volatile("mrs %0, fpcr" : "=r"(value));
    return value;
}

static void set(uint64_t value) { __asm__ volatile("msr fpcr, %0\nisb" : : "r"(value)); }

static void check(const char *name, int good) {
    printf("%s settings: %s\n", good ? "PASS" : "FAIL", name);
    failed |= !good;
}

/* One third is rounded as the settings say. */
static int rounds(uint64_t mode) {
    volatile double one = 1, three = 3;
    uint64_t bits;
    double third = one / three;
    memcpy(&bits, &third, sizeof bits);
    return bits == (mode & UP ? 0x3fd5555555555556 : 0x3fd5555555555555);
}

static void *keep(void *wanted) {
    uint64_t mine = (uintptr_t)wanted, wrong = 0;
    set(mine);
    for (int i = 0; i < 2000000; i++) {
        wrong += get() != mine || !rounds(mine);
        if (i % 1000 == 0) usleep(1), wrong += get() != mine;
    }
    return (void *)(uintptr_t)wrong;
}

static void *inherited(void *unused) {
    (void)unused;
    return (void *)(uintptr_t)get();
}

static void on_signal(int number) {
    (void)number;
    set(DOWN);
    seen = 1;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "new")) return get() != 0;
    uint64_t mmfr1;
    __asm__("mrs %0, id_aa64mmfr1_el1" : "=r"(mmfr1));
    int afp = mmfr1 >> 44 & 15;
    check("MRS and HWCAP2 agree about AFP", !afp == !(getauxval(AT_HWCAP2) >> 20 & 1));
    if (afp) further = ALTERNATE;
    printf("     further settings %s\n", afp ? "tested" : "unknown to this processor");
    check("a new program starts without any", !get());

    uint64_t modes[] = {UP | FLUSH | further, DOWN, UP, 0, DOWN | FLUSH, further};
    enum { THREADS = sizeof modes / sizeof *modes };
    pthread_t threads[THREADS];
    void *wrong, *value;
    for (int i = 0; i < THREADS; i++) pthread_create(threads + i, NULL, keep, (void *)(uintptr_t)modes[i]);
    int good = 1;
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], &wrong), good &= !wrong;
    check("six threads keep different ones", good);

    set(modes[0]);
    signal(SIGUSR1, on_signal);
    raise(SIGUSR1);
    check("a signal handler does not change them", seen && get() == modes[0]);
    pthread_create(threads, NULL, inherited, NULL);
    pthread_join(threads[0], &value);
    check("a new thread inherits them", (uintptr_t)value == modes[0]);
    int status = -1;
    pid_t child = fork();
    if (!child) _exit(get() != modes[0] || !rounds(modes[0]));
    waitpid(child, &status, 0);
    check("a copy of the process inherits them", child > 0 && !status);
    status = -1;
    child = fork();
    if (!child) execl("/proc/self/exe", argv[0], "new", NULL), _exit(3);
    waitpid(child, &status, 0);
    check("another program starts without any", child > 0 && !status);
    set(0);
    return failed;
}
