// SPDX-License-Identifier: MIT
/* While a program forks again and again, some of its threads write to pages
 * and another one gives the same pages back. A write that comes at the moment
 * of the return gets a new page of zeros and never ends the program. */
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { PAGES = 64, WRITERS = 2, SIZE = 4096 };
static volatile char *area;
static atomic_int stop, wrong;
static atomic_ulong writes, returns;

static void fault(int number) {
    static const char text[] = "linux_fork_dontneed: FAIL a write ended with a signal\n";
    (void)number;
    if (write(1, text, sizeof text - 1) < 0) {}
    _exit(1);
}

static void *writer(void *number) {
    long me = (long)number;
    unsigned long n = 0;
    while (!atomic_load(&stop)) {
        volatile char *page = area + n++ % PAGES * SIZE;
        page[me] = (char)(1 + me);
        char now = page[me];
        if (now && now != 1 + me) atomic_store(&wrong, 1);
    }
    atomic_fetch_add(&writes, n);
    return NULL;
}

static void *giver(void *unused) {
    unsigned long n = 0;
    while (!atomic_load(&stop)) {
        if (madvise((void *)(area + n++ % PAGES * SIZE), SIZE, MADV_DONTNEED)) atomic_store(&wrong, 1);
    }
    atomic_fetch_add(&returns, n);
    return unused;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 4;
    signal(SIGSEGV, fault);
    signal(SIGBUS, fault);
    area = mmap(NULL, PAGES * SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (area == MAP_FAILED) return 1;
    pthread_t thread[WRITERS + 1];
    for (long i = 0; i <= WRITERS; i++)
        if (pthread_create(&thread[i], NULL, i < WRITERS ? writer : giver, (void *)i)) return 1;
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    unsigned forks = 0;
    do {
        pid_t child = fork();
        if (!child) { usleep(300); _exit(0); }
        int status;
        if (child < 0 || waitpid(child, &status, 0) != child || status) return 1;
        forks++;
        clock_gettime(CLOCK_MONOTONIC, &now);
    } while (now.tv_sec - start.tv_sec + (now.tv_nsec - start.tv_nsec) / 1e9 < seconds);
    atomic_store(&stop, 1);
    for (int i = 0; i <= WRITERS; i++) pthread_join(thread[i], NULL);
    printf("linux_fork_dontneed: %u forks, %lu writes, %lu pages given back\nlinux_fork_dontneed: %s\n",
           forks, atomic_load(&writes), atomic_load(&returns), atomic_load(&wrong) ? "FAIL" : "PASS");
    return atomic_load(&wrong);
}
