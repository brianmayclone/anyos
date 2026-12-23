// SPDX-License-Identifier: MIT
// Clocks count finer than a millisecond, and no wait ends early.
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/epoll.h>
#include <sys/select.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_clock: FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

static int64_t now(clockid_t clock) {
    struct timespec ts;
    clock_gettime(clock, &ts);
    return ts.tv_sec * 1000000000LL + ts.tv_nsec;
}

static struct timespec spec(int64_t ns) {
    return (struct timespec){ns / 1000000000, ns % 1000000000};
}

static _Atomic int backwards;

static void *watch(void *arg) {
    int64_t last = 0;
    for (int i = 0; i < 200000; i++) {
        int64_t t = now(CLOCK_MONOTONIC);
        if (t < last) backwards = 1;
        last = t;
    }
    return arg;
}

int main(void) {
    static const clockid_t clocks[] = {CLOCK_MONOTONIC, CLOCK_REALTIME};
    for (int c = 0; c < 2; c++) {
        int steps = 0;
        int64_t start = now(clocks[c]), last = start, t;
        while ((t = now(clocks[c])) < start + 5000000) {
            CHECK(t >= last);
            steps += t != last;
            last = t;
        }
        CHECK(steps > 100);
    }
    struct timeval tv;
    gettimeofday(&tv, NULL);
    int64_t apart = now(CLOCK_REALTIME) / 1000 - (tv.tv_sec * 1000000LL + tv.tv_usec);
    CHECK(apart >= 0 && apart < 100000);

    int ep = epoll_create1(0), timer = timerfd_create(CLOCK_MONOTONIC, 0), word = 0;
    double worst[8] = {0};
    for (int i = 0; i < 40; i++) {
        int64_t wait = 1000000 + i * 137000, whole = wait / 1000000 * 1000000;
        for (int kind = 0; kind < 8; kind++) {
            int64_t begin = now(CLOCK_MONOTONIC), least = wait;
            struct timespec rel = spec(wait), until = spec(begin + wait), wall;
            struct itimerspec once = {.it_value = rel};
            struct epoll_event event;
            uint64_t count;
            switch (kind) {
            case 0: nanosleep(&rel, NULL); break;
            case 1: clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &until, NULL); break;
            case 2: wall = spec(now(CLOCK_REALTIME) + wait); clock_nanosleep(CLOCK_REALTIME, TIMER_ABSTIME, &wall, NULL); break;
            case 3: poll(NULL, 0, wait / 1000000); least = whole; break;
            case 4: epoll_wait(ep, &event, 1, wait / 1000000); least = whole; break;
            case 5: pselect(0, NULL, NULL, NULL, &rel, NULL); break;
            case 6: CHECK(syscall(SYS_futex, &word, FUTEX_WAIT, 0, &rel, NULL, 0) == -1 && errno == ETIMEDOUT); break;
            case 7: timerfd_settime(timer, 0, &once, NULL); CHECK(read(timer, &count, 8) == 8); break;
            }
            int64_t took = now(CLOCK_MONOTONIC) - begin;
            if (took < least) {
                printf("linux_clock: FAIL wait %d of %lld ns ended after %lld ns\n", kind, (long long)least, (long long)took);
                return 1;
            }
            double late = (took - least) / 1e6;
            if (late > worst[kind]) worst[kind] = late;
        }
    }
    pthread_t threads[4];
    for (int i = 0; i < 4; i++) pthread_create(&threads[i], NULL, watch, NULL);
    for (int i = 0; i < 4; i++) pthread_join(threads[i], NULL);
    CHECK(!backwards);
    printf("linux_clock: PASS, latest wake-ups in ms:");
    for (int i = 0; i < 8; i++) printf(" %.1f", worst[i]);
    puts("");
    return 0;
}
