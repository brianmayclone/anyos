#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/syscall.h>

static long ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000000L + t.tv_nsec;
}
static int check(unsigned long wanted) {
    unsigned long actual = 0;
    unsigned cpu;
    if (syscall(SYS_sched_getaffinity, 0, sizeof actual, &actual) < 0 || actual != wanted) return 11;
    for (int i = 0; i < 128; i++) {
        sched_yield();
        if (syscall(SYS_getcpu, &cpu, NULL, NULL) || cpu >= 64 || !(wanted & (1UL << cpu))) return 12;
    }
    return 0;
}
int main(void) {
    unsigned long all = 0, zero = 0;
    if (syscall(SYS_sched_getaffinity, 0, sizeof all, &all) < 0 || !all) return 1;
    for (int i = 0; i < 5; i++) {
        long start = ns();
        for (int j = 0; j < 50000; j++) sched_yield();
        printf("yield ns/op %ld\n", (ns() - start) / 50000);
    }
    fflush(stdout);
    if (!syscall(SYS_sched_setaffinity, 0, sizeof zero, &zero)) return 2;
    for (unsigned long bits = all; bits; bits &= bits - 1) {
        unsigned long one = bits & -bits;
        if (syscall(SYS_sched_setaffinity, 0, sizeof one, &one)) return 3;
        int rc = check(one);
        if (rc) return rc;
        int status, pid = fork();
        if (!pid) _exit(check(one));
        if (pid < 0 || waitpid(pid, &status, 0) != pid || status) return 4;
    }
    if (syscall(SYS_sched_setaffinity, 0, sizeof all, &all)) return 5;
    int rc = check(all);
    if (rc) return rc;
    // Change a child mask from the parent, including a possible blocked wake.
    int channel[2];
    if (pipe(channel)) return 20;
    int child = fork();
    if (child < 0) return 21;
    if (!child) {
        close(channel[1]);
        unsigned long one;
        if (read(channel[0], &one, sizeof one) != sizeof one) _exit(22);
        _exit(check(one));
    }
    close(channel[0]);
    unsigned long one = all & -all;
    if (syscall(SYS_sched_setaffinity, child, sizeof one, &one)) return 23;
    if (write(channel[1], &one, sizeof one) != sizeof one) return 24;
    close(channel[1]);
    int status;
    if (waitpid(child, &status, 0) != child || status) return 25;
    return check(all);
}
