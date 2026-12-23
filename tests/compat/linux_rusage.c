/* SPDX-License-Identifier: MIT
 * CPU time as getrusage, times and wait4 report it.
 * Build: cc -static -O2 -pthread linux_rusage.c -o linux_rusage
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/times.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failed;

static void check(int ok, const char *what) {
    if (!ok) { printf("linux_rusage: FAIL %s (errno %d)\n", what, errno); failed = 1; }
}

static double seconds(clockid_t id) {
    struct timespec t;
    clock_gettime(id, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

/* Use the processor of this thread for so long. */
static void burn(double time) {
    double end = seconds(CLOCK_THREAD_CPUTIME_ID) + time;
    while (seconds(CLOCK_THREAD_CPUTIME_ID) < end) for (volatile int i = 0; i < 100000; i++) ;
}

static double total(const struct rusage *u) {
    return u->ru_utime.tv_sec + u->ru_stime.tv_sec + (u->ru_utime.tv_usec + u->ru_stime.tv_usec) / 1e6;
}

static int near(double value, double wanted) { return value > wanted - .06 && value < wanted + .15; }

static void *worker(void *unused) {
    struct rusage own;
    burn(.3);
    check(!getrusage(RUSAGE_THREAD, &own) && near(total(&own), .3), "time of a thread");
    return unused;
}

int main(void) {
    struct rusage self, child, children;
    struct tms start, now;
    pthread_t thread;
    int status;
    setvbuf(stdout, 0, _IONBF, 0);
    clock_t clock = times(&start);
    double wall = seconds(CLOCK_MONOTONIC);

    burn(.3);
    check(!getrusage(RUSAGE_SELF, &self) && near(total(&self), .3), "own time");
    check(self.ru_utime.tv_sec || self.ru_utime.tv_usec > 100000, "own time in user mode");
    pthread_create(&thread, 0, worker, 0);
    pthread_join(thread, 0);
    check(!getrusage(RUSAGE_SELF, &self) && near(total(&self), .6), "own time with an ended thread");
    usleep(300000);
    check(!getrusage(RUSAGE_SELF, &self) && near(total(&self), .6), "sleep uses no time");

    check(!getrusage(RUSAGE_CHILDREN, &children) && total(&children) == 0, "no children yet");
    pid_t pid = fork();
    if (!pid) {
        pid = fork();
        if (!pid) { burn(.2); _exit(0); }
        waitpid(pid, 0, 0);
        burn(.3);
        _exit(0);
    }
    check(wait4(pid, &status, 0, &child) == pid && !status && near(total(&child), .5), "time of a child and its child");
    check(!getrusage(RUSAGE_CHILDREN, &children) && near(total(&children), .5), "time of all children");
    errno = 0;
    check(getrusage(7, &self) == -1 && errno == EINVAL, "unknown target");

    clock = times(&now) - clock;
    wall = seconds(CLOCK_MONOTONIC) - wall;
    double hz = sysconf(_SC_CLK_TCK);
    check(near(clock / hz, wall), "clock of times");
    check(near((now.tms_utime + now.tms_stime - start.tms_utime - start.tms_stime) / hz, .6), "own time of times");
    check(near((now.tms_cutime + now.tms_cstime) / hz, .5), "children in times");
    puts(failed ? "linux_rusage: FAIL" : "linux_rusage: PASS");
    return failed;
}
