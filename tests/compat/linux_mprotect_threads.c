/* A right that was taken from a page is gone at once for all threads, whichever
 * processor they run on, sleep on or come back to, and whichever the caller of
 * mprotect is moved to meanwhile. */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

enum { USERS = 6, ROUNDS = 200, PAGES = 64, SIZE = PAGES * 4096, WRITE = 0, READ = 1, RUN = 2 };
static const char *const names[] = {"write", "read", "run"};
/* The same memory twice. The rights of the second view never change. */
static unsigned char *page, *view;
static volatile int kind, closed, done;
static struct { volatile unsigned long n; char pad[56]; } used[USERS];
static pid_t caller;
static int cpus;

static void fault(int sig, siginfo_t *info, void *context) {
    (void)sig, (void)context;
    if ((unsigned long)info->si_addr - (unsigned long)page >= SIZE) _exit(3);
    while (closed && !done) usleep(20);
}

static void *user(void *arg) {
    long me = (long)arg;
    /* One page each, all over the range. The first bytes are a return. */
    unsigned char *own = page + me * (PAGES / USERS) * 4096;
    for (unsigned long n = 0; !done; n++) {
        if (kind == WRITE) (*(volatile unsigned long *)(own + 64))++;
        else if (kind == READ) (void)*(volatile unsigned char *)own;
        else ((void (*)(void))own)();
        used[me].n++;
        if (me % 2 && n % 64 == 0) usleep(30);
    }
    return 0;
}

/* Move the caller of mprotect from processor to processor all the time. */
static void *mover(void *arg) {
    for (unsigned n = 0; !done; n++) {
        cpu_set_t one;
        CPU_ZERO(&one);
        CPU_SET(n % cpus, &one);
        sched_setaffinity(caller, sizeof one, &one);
        if (n % 4 == 0) usleep(n % 50);
    }
    return arg;
}

/* What is left of the rights when one of them is taken. */
static const int less[] = {PROT_READ | PROT_EXEC, PROT_NONE, PROT_READ | PROT_WRITE};
static const int all = PROT_READ | PROT_WRITE | PROT_EXEC;

static void pin(int cpu) {
    cpu_set_t one;
    CPU_ZERO(&one);
    CPU_SET(cpu, &one);
    sched_setaffinity(0, sizeof one, &one);
}

/* One user alone on each other processor in turn. Nothing else there clears its
 * translations by chance, so this finds a missing notice at once. */
static int alone(int what) {
    int late = 0;
    kind = what;
    for (int cpu = 1; cpu < cpus && cpu < 8; cpu++) {
        pthread_t thread;
        done = closed = 0;
        pin(cpu);
        pthread_create(&thread, 0, user, 0);
        pin(0);
        for (int round = 0; round < 100; round++) {
            unsigned long n = used[0].n;
            while (used[0].n - n < 1000) usleep(10);
            closed = 1;
            if (mprotect(page, 4096, less[what])) return perror("mprotect"), 1;
            n = used[0].n;
            usleep(500);
            late += used[0].n - n > 1;
            if (mprotect(page, 4096, all)) return perror("mprotect"), 1;
            closed = 0;
        }
        done = 1;
        pthread_join(thread, 0);
    }
    printf("%s alone: %d late\n", names[what], late);
    return late != 0;
}

static void look(unsigned long *out) {
    for (int i = 0; i < USERS; i++)
        out[i] = kind == WRITE ? *(volatile unsigned long *)(view + i * (PAGES / USERS) * 4096 + 64) : used[i].n;
}

static int test(int what) {
    /* A read or call that ended just before may still be counted. */
    const unsigned long allowed = what == WRITE ? 0 : 1;
    pthread_t threads[USERS + 1];
    int late = 0;
    unsigned long total = 0;
    kind = what, done = closed = 0;
    for (long i = 0; i < USERS; i++) used[i].n = 0, pthread_create(&threads[i], 0, user, (void *)i);
    pthread_create(&threads[USERS], 0, mover, 0);
    for (int round = 0; round < ROUNDS; round++) {
        unsigned long before[USERS], after[USERS];
        /* All of them use the page when the right is taken. */
        for (int i = 0; i < USERS; i++) {
            unsigned long n = used[i].n;
            while (used[i].n - n < 100) usleep(10);
        }
        closed = 1;
        if (mprotect(page, SIZE, less[what])) return perror("mprotect"), 1;
        look(before);
        usleep(round % 100);
        look(after);
        for (int i = 0; i < USERS; i++) late += after[i] - before[i] > allowed;
        if (mprotect(page, SIZE, all)) return perror("mprotect"), 1;
        closed = 0;
    }
    done = 1;
    for (int i = 0; i <= USERS; i++) pthread_join(threads[i], 0);
    for (int i = 0; i < USERS; i++) total += used[i].n;
    printf("%s: %d late, %lu in all\n", names[what], late, total);
    return late || !total;
}

int main(void) {
    int fd = memfd_create("page", 0);
    if (fd < 0 || ftruncate(fd, SIZE)) return perror("memfd"), 1;
    page = mmap(0, SIZE, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_SHARED, fd, 0);
    view = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (page == MAP_FAILED || view == MAP_FAILED) return perror("mmap"), 1;
    for (int i = 0; i < PAGES; i++) view[i * 4096] = 0xc3;
    caller = syscall(SYS_gettid);
    cpus = sysconf(_SC_NPROCESSORS_ONLN);
    struct sigaction act = {.sa_sigaction = fault, .sa_flags = SA_SIGINFO};
    sigaction(SIGSEGV, &act, 0);
    int failed = 0;
    for (int what = WRITE; what <= RUN; what++) failed |= alone(what);
    /* Another process that takes processors away in between. */
    pid_t other = fork();
    if (!other) for (;;) { for (volatile int i = 0; i < 100000; i++); usleep(50); }
    for (int what = WRITE; what <= RUN; what++) failed |= test(what);
    kill(other, SIGKILL);
    waitpid(other, 0, 0);
    printf("%s with %d processors\n", failed ? "MPROTECT_THREADS_FAILED" : "MPROTECT_THREADS_OK", cpus);
    return failed;
}
