// SPDX-License-Identifier: MIT
// A futex wait ends for a wake, a time limit or a signal, and for nothing
// else. Programs that wait without a loop go on too early otherwise.
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static int word, other, bad;
static int result, code, limit_ms;
static atomic_int finished, handled;
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "signal handler needs lock-free counters");

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static long futex(int *at, int op, int value, void *four, int *second, int third) {
    return syscall(SYS_futex, at, op | FUTEX_PRIVATE_FLAG, value, four, second, third);
}
static void handler(int sig) { (void)sig; handled++; }
static void expect(const char *name, long got, long want) {
    if (got != want) { printf("%s: %ld, expected %ld\n", name, got, want); bad = 1; }
}
// A signal handler can finish before rt_sigreturn restarts FUTEX_WAIT.
// A wake that finds no waiter is lost, so retry only that case.
static int wake_one(const char *name, int *at) {
    long until = now_ms() + 2000;
    for (;;) {
        long n = futex(at, FUTEX_WAKE, 1, 0, 0, 0);
        if (n == 1) return 1;
        if (n != 0 || finished || now_ms() >= until) {
            printf("%s: wake=%ld errno=%d finished=%d\n", name, n, n < 0 ? errno : 0, finished);
            return 0;
        }
        usleep(1000);
    }
}
static void *waiter(void *arg) {
    struct timespec t = {limit_ms / 1000, limit_ms % 1000 * 1000000L};
    errno = 0;
    result = futex(&word, FUTEX_WAIT, 0, limit_ms ? &t : 0, 0, 0);
    code = errno;
    finished = 1;
    return arg;
}
// Starts a waiter and gives a wait that ends early the time to do so.
static pthread_t start(int limit) {
    pthread_t t;
    limit_ms = limit;
    finished = 0;
    int rc = pthread_create(&t, 0, waiter, 0);
    if (rc) { printf("pthread_create: %d\n", rc); exit(1); }
    usleep(250000);
    return t;
}
static void end(const char *name, pthread_t t, int want, int error) {
    pthread_join(t, 0);
    expect(name, result, want);
    if (want < 0) expect(name, code, error);
}

int main(void) {
    alarm(30);
    pthread_t t = start(0);
    expect("no early return", finished, 0);
    if (!wake_one("woken", &word)) return 1;
    end("wake", t, 0, 0);

    long begin = now_ms();
    t = start(1000);
    expect("no early timeout", finished, 0);
    end("timeout", t, -1, ETIMEDOUT);
    long took = now_ms() - begin;
    if (took < 995 || took > 1400) expect("milliseconds", took, 1000);

    // The first word may change once the waiter is on the second queue.
    t = start(0);
    expect("requeued", futex(&word, FUTEX_CMP_REQUEUE, 0, (void *)1, &other, 0), 1);
    if (bad) return 1;
    word = 1;
    usleep(400000);
    expect("no early return from the second word", finished, 0);
    if (!wake_one("after requeue", &other)) return 1;
    end("wake after requeue", t, 0, 0);
    word = 0;

    struct sigaction action = {.sa_handler = handler, .sa_flags = SA_RESTART};
    sigaction(SIGUSR1, &action, 0);
    t = start(0);
    begin = now_ms();
    expect("send restart signal", pthread_kill(t, SIGUSR1), 0);
    while (!handled && !finished && now_ms() - begin < 2000) usleep(1000);
    long elapsed = now_ms() - begin;
    if (elapsed >= 400) printf("restart signal observed after %ld ms\n", elapsed);
    expect("handled", handled, 1);
    if (bad) return 1;
    // Keep the entire observation window even when delivery was late.
    usleep(400000);
    expect("goes on waiting", finished, 0);
    if (!wake_one("after signal", &word)) return 1;
    end("wake after signal", t, 0, 0);
    expect("handled once", handled, 1);

    action.sa_flags = 0;
    sigaction(SIGUSR1, &action, 0);
    long delay[5];
    for (int i = 0; i < 5; i++) {
        t = start(0);
        begin = now_ms();
        pthread_kill(t, SIGUSR1);
        end("signal", t, -1, EINTR);
        delay[i] = now_ms() - begin;
        for (int k = i; k > 0 && delay[k] < delay[k - 1]; k--) {
            long later = delay[k - 1];
            delay[k - 1] = delay[k];
            delay[k] = later;
        }
    }
    // Single ones may be late on a busy machine, but not most of them.
    if (delay[2] > 25) expect("milliseconds until a signal ends the wait", delay[2], 0);
    puts(bad ? "linux-futex-wait: FAIL" : "linux-futex-wait: PASS");
    return bad;
}
