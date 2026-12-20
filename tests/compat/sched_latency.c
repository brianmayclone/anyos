// gcc -O2 -static tests/compat/sched_latency.c -o sched_latency
// Without arguments run three windows with eight workers. Each optional
// argument selects a worker count for one window, e.g. 1 4 8 16 8.
// Keep the periodic task and all workers on one CPU to force contention.
// --pressure also runs one yield loop on each of up to three other CPUs.
#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static long ms(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) exit(2);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}
static int compare(const void *a, const void *b) {
    long x = *(const long *)a, y = *(const long *)b;
    return (x > y) - (x < y);
}
enum { PERIOD = 4, DURATION = 2000, DEFAULT_WORKERS = 8, MAX_WORKERS = 32 };
enum { MAX_PRESSURE = 3 };
static int run(int workers, const int *others, int pressure) {
    int fd[2];
    if (pipe(fd)) return 3;
    long start = ms() + 200, stop = start + DURATION;
    for (int i = 0; i < pressure; ++i) {
        pid_t pid = fork();
        if (pid < 0) return 4;
        if (!pid) {
            close(fd[0]);
            close(fd[1]);
            cpu_set_t set;
            CPU_ZERO(&set);
            CPU_SET(others[i], &set);
            if (sched_setaffinity(0, sizeof set, &set)) _exit(10);
            while (ms() < stop) sched_yield();
            _exit(0);
        }
    }
    for (int i = 0; i < workers; ++i) {
        pid_t pid = fork();
        if (pid < 0) return 4;
        if (!pid) {
            close(fd[0]);
            unsigned blocks = 0;
            uint32_t x = i + 1;
            while (ms() < start) sched_yield();
            while (ms() < stop) {
                for (int j = 0; j < 65536; ++j) x = 1664525u * x + 1013904223u;
                __asm__ volatile("" : "+r"(x));
                ++blocks;
            }
            _exit(write(fd[1], &blocks, sizeof blocks) == sizeof blocks ? 0 : 5);
        }
    }
    close(fd[1]);
    while (ms() < start) sched_yield();
    long samples[DURATION], count = 0, missed = 0;
    long worst_index = 0, worst_due = 0;
    for (long now = ms(); now < stop - PERIOD && count < DURATION;) {
        long due = now + PERIOD;
        struct timespec req = {0, PERIOD * 1000000};
        if (nanosleep(&req, NULL)) return 6;
        now = ms();
        samples[count] = now - due;
        if (!count || samples[count] > samples[worst_index]) {
            worst_index = count;
            worst_due = due;
        }
        ++count;
        if (now - due >= PERIOD) ++missed;
    }
    if (!count) return 7;
    unsigned work = 0, least = UINT32_MAX, most = 0;
    for (int i = 0; i < workers; ++i) {
        unsigned blocks;
        if (read(fd[0], &blocks, sizeof blocks) != sizeof blocks || !blocks) return 8;
        work += blocks;
        if (blocks < least) least = blocks;
        if (blocks > most) most = blocks;
    }
    close(fd[0]);
    for (int i = 0; i < workers + pressure; ++i) {
        int status;
        if (wait(&status) < 0 || status) return 8;
    }
    qsort(samples, count, sizeof(long), compare);
    printf("WAKE workers=%d samples=%ld p50=%ld p95=%ld p99=%ld worst=%ld missed=%ld blocks=%u least=%u most=%u"
           " start_ms=%ld worst_due_ms=%ld worst_sample=%ld pressure=%d\n",
           workers, count, samples[count/2], samples[count*95/100], samples[count*99/100],
           samples[count-1], missed, work, least, most, start, worst_due, worst_index + 1, pressure);
    fflush(stdout);
    return 0;
}
int main(int argc, char **argv) {
    cpu_set_t set;
    if (sched_getaffinity(0, sizeof set, &set)) return 1;
    int cpu = CPU_SETSIZE-1;
    while (cpu && !CPU_ISSET(cpu, &set)) --cpu;
    int others[MAX_PRESSURE], pressure = 0;
    if (argc > 1 && !strcmp(argv[1], "--pressure")) {
        for (int i = 0; i < cpu && pressure < MAX_PRESSURE; ++i)
            if (CPU_ISSET(i, &set)) others[pressure++] = i;
        if (!pressure) return 10;
        --argc;
        ++argv;
    }
    CPU_ZERO(&set);
    CPU_SET(cpu, &set);
    if (sched_setaffinity(0, sizeof set, &set)) return 1;
    for (int i = 0; i < (argc > 1 ? argc - 1 : 3); ++i) {
        long workers = DEFAULT_WORKERS;
        if (argc > 1) {
            char *end;
            workers = strtol(argv[i + 1], &end, 10);
            if (*end || workers < 1 || workers > MAX_WORKERS) return 9;
        }
        int rc = run((int)workers, others, pressure);
        if (rc) return rc;
    }
    return 0;
}
