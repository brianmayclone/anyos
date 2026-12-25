// Short waits end soon after the time asked for, never before, also with many
// threads. "linux_short_waits drift SECONDS" compares the two clocks and
// prints their difference.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { ROUNDS = 201 };

static long now(clockid_t clock) {
    struct timespec t;
    clock_gettime(clock, &t);
    return t.tv_sec * 1000000000L + t.tv_nsec;
}

static int order(const void *a, const void *b) {
    long x = *(const long *)a, y = *(const long *)b;
    return (x > y) - (x < y);
}

// The median in microseconds. An early end is an error.
static long wait_for(long us) {
    long took[ROUNDS];
    struct timespec t = {us / 1000000, us % 1000000 * 1000};
    for (int i = 0; i < ROUNDS; i++) {
        long start = now(CLOCK_MONOTONIC);
        while (clock_nanosleep(CLOCK_MONOTONIC, 0, &t, NULL) == EINTR);
        took[i] = now(CLOCK_MONOTONIC) - start;
        if (took[i] < us * 1000) {
            printf("linux_short_waits: FAIL %ld us ended after %ld ns\n", us, took[i]);
            exit(1);
        }
    }
    qsort(took, ROUNDS, sizeof *took, order);
    return took[ROUNDS / 2] / 1000;
}

static void *many(void *us) {
    for (int i = 0; i < 20; i++) wait_for((long)us);
    return NULL;
}

int main(int argc, char **argv) {
    static const long waits[] = {1, 50, 160, 1000, 5000};
    setbuf(stdout, NULL);
    if (argc > 2 && !strcmp(argv[1], "drift")) {
        long real = now(CLOCK_REALTIME), mono = now(CLOCK_MONOTONIC);
        sleep(atoi(argv[2]));
        real = now(CLOCK_REALTIME) - real;
        mono = now(CLOCK_MONOTONIC) - mono;
        printf("linux_short_waits: drift %ld us after %ld ms\n", (real - mono) / 1000, mono / 1000000);
        return 0;
    }
    int slow = 0;
    for (unsigned i = 0; i < sizeof waits / sizeof *waits; i++) {
        long took = wait_for(waits[i]);
        printf("wait %ld us: %ld us\n", waits[i], took);
        // A wait that ends at a tick takes up to 1000 us longer.
        slow |= took > waits[i] + 400;
    }
    // More threads than exact waits have room. Nobody may wait forever.
    pthread_t threads[64];
    for (long i = 0; i < 64; i++)
        if (pthread_create(&threads[i], NULL, many, (void *)(i % 3 * 70 + 1))) return 1;
    alarm(60);
    for (int i = 0; i < 64; i++) pthread_join(threads[i], NULL);
    puts(slow ? "linux_short_waits: SLOW" : "linux_short_waits: PASS");
    return slow;
}
