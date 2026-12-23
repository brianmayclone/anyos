// SPDX-License-Identifier: MIT
// CPU time clocks named by a process or thread: all clock calls know them.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#define CHECK(e) do { if (!(e)) { printf("CPU_CLOCK FAIL line=%d errno=%d\n", __LINE__, errno); return 1; } } while (0)

int main(void) {
    // The numbers are those of clock_getcpuclockid(0) and of the own thread.
    clockid_t ids[] = { CLOCK_PROCESS_CPUTIME_ID, CLOCK_THREAD_CPUTIME_ID, -6, -2, 0, 0 };
    CHECK(!clock_getcpuclockid(getpid(), &ids[4]) && !pthread_getcpuclockid(pthread_self(), &ids[5]));
    for (unsigned i = 0; i < sizeof ids / sizeof *ids; i++) {
        struct timespec res = {0}, now;
        CHECK(!clock_getres(ids[i], 0) && !clock_getres(ids[i], &res));
        CHECK(!res.tv_sec && res.tv_nsec > 0 && !clock_gettime(ids[i], &now));
    }
    struct timespec res;
    CHECK(clock_getres(((~999999) * 8) | 2, &res) == -1 && errno == EINVAL);
    CHECK(clock_getres(77, 0) == -1 && errno == EINVAL);
    puts("CPU_CLOCK_OK");
    return 0;
}
