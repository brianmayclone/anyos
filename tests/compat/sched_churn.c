// gcc -O2 -static tests/compat/sched_churn.c -o sched_churn
// Exercise scheduler TID lookup during fork, yield, affinity changes and reap.
#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { WIDTH = 8, ROUNDS = 32 };

static int worker(int cpu) {
    cpu_set_t one;
    CPU_ZERO(&one);
    CPU_SET(cpu, &one);
    if (sched_setaffinity(0, sizeof one, &one)) return 1;
    for (int i = 0; i < 32; ++i) {
        if (sched_yield() || sched_getcpu() != cpu) return 2;
    }
    return 0;
}

int main(void) {
    cpu_set_t allowed;
    if (sched_getaffinity(0, sizeof allowed, &allowed)) return 1;
    int cpus[CPU_SETSIZE], count = 0;
    for (int i = 0; i < CPU_SETSIZE; ++i)
        if (CPU_ISSET(i, &allowed)) cpus[count++] = i;
    if (!count) return 2;
    struct timespec begin, end;
    if (clock_gettime(CLOCK_MONOTONIC, &begin)) return 3;
    for (int r = 0; r < ROUNDS; ++r) {
        pid_t children[WIDTH];
        for (int i = 0; i < WIDTH; ++i) {
            pid_t pid = fork();
            if (pid < 0) return 4;
            if (!pid) {
                int rc = worker(cpus[(r + i) % count]);
                _exit(rc ? 128 + rc : (r * WIDTH + i) % 127);
            }
            children[i] = pid;
        }
        // Reap out of creation order, checking each exact identity and status.
        for (int j = 0; j < WIDTH; ++j) {
            int i = (j * 3 + r) % WIDTH, status;
            if (waitpid(children[i], &status, 0) != children[i]) return 5;
            if (!WIFEXITED(status) || WEXITSTATUS(status) != (r * WIDTH + i) % 127)
                return 6;
        }
    }
    if (clock_gettime(CLOCK_MONOTONIC, &end)) return 7;
    printf("CHURN children=%d cpus=%d elapsed_ms=%ld\n", WIDTH * ROUNDS, count,
           (end.tv_sec - begin.tv_sec) * 1000L + (end.tv_nsec - begin.tv_nsec) / 1000000);
    return 0;
}
