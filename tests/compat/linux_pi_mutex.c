// SPDX-License-Identifier: MIT
// Mutexes with priority inheritance. JUCE uses them for every lock.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int bad;
#define CHECK(name, got, want) do { int g = (got), w = (want); \
    if (g != w) { printf("%s: %d, expected %d\n", name, g, w); bad = 1; } } while (0)

static void hang(int sig) {
    (void)sig;
    static const char text[] = "linux-pi-mutex: FAIL, hangs\n";
    write(1, text, sizeof text - 1);
    _exit(1);
}
static volatile sig_atomic_t handled;
static void handler(int sig) { (void)sig; handled++; }

static int create(pthread_mutex_t *m, int type, int robust, int shared) {
    pthread_mutexattr_t a;
    pthread_mutexattr_init(&a);
    pthread_mutexattr_settype(&a, type);
    pthread_mutexattr_setprotocol(&a, PTHREAD_PRIO_INHERIT);
    if (robust) pthread_mutexattr_setrobust(&a, PTHREAD_MUTEX_ROBUST);
    if (shared) pthread_mutexattr_setpshared(&a, PTHREAD_PROCESS_SHARED);
    return pthread_mutex_init(m, &a);
}
static struct timespec in_ms(clockid_t clock, long ms) {
    struct timespec t;
    clock_gettime(clock, &t);
    t.tv_nsec += ms * 1000000;
    t.tv_sec += t.tv_nsec / 1000000000;
    t.tv_nsec %= 1000000000;
    return t;
}

static pthread_mutex_t mutex, robust;
static long counter;
static void *count(void *arg) {
    for (int i = 0; i < 20000; i++) {
        pthread_mutex_lock(&mutex);
        long value = counter;
        if (i % 512 == 0) usleep(1);
        counter = value + 1;
        pthread_mutex_unlock(&mutex);
    }
    return arg;
}
static void *others(void *arg) {
    struct timespec t = in_ms(CLOCK_REALTIME, 150);
    CHECK("trylock", pthread_mutex_trylock(&mutex), EBUSY);
    CHECK("timedlock", pthread_mutex_timedlock(&mutex, &t), ETIMEDOUT);
    t = in_ms(CLOCK_MONOTONIC, 150);
    CHECK("clocklock", pthread_mutex_clocklock(&mutex, CLOCK_MONOTONIC, &t), ETIMEDOUT);
    CHECK("foreign unlock", pthread_mutex_unlock(&mutex), EPERM);
    CHECK("lock", pthread_mutex_lock(&mutex), 0);
    CHECK("unlock", pthread_mutex_unlock(&mutex), 0);
    return arg;
}
static void *abandon(void *arg) {
    CHECK("robust lock", pthread_mutex_lock(&robust), 0);
    usleep(200000);
    return arg;
}

int main(void) {
    pthread_t t[4];
    signal(SIGALRM, hang);
    alarm(40);

    CHECK("init", create(&mutex, PTHREAD_MUTEX_RECURSIVE, 0, 0), 0);
    if (bad) goto end;
    CHECK("recursive 1", pthread_mutex_lock(&mutex), 0);
    CHECK("recursive 2", pthread_mutex_lock(&mutex), 0);
    CHECK("recursive 3", pthread_mutex_unlock(&mutex), 0);

    // A handler without SA_RESTART must not end the wait early.
    struct sigaction action = {.sa_handler = handler};
    sigaction(SIGUSR1, &action, 0);
    pthread_create(t, 0, others, 0);
    usleep(500000);
    for (int i = 0; i < 3; i++) {
        pthread_kill(t[0], SIGUSR1);
        for (int wait = 0; handled <= i && wait < 100; wait++) usleep(10000);
    }
    CHECK("signals", handled, 3);
    CHECK("recursive 4", pthread_mutex_unlock(&mutex), 0);
    pthread_join(t[0], 0);

    for (int i = 0; i < 4; i++) pthread_create(&t[i], 0, count, 0);
    for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
    CHECK("counter", counter, 80000);

    CHECK("robust init", create(&robust, PTHREAD_MUTEX_NORMAL, 1, 0), 0);
    pthread_create(t, 0, abandon, 0);
    usleep(50000);
    CHECK("owner died", pthread_mutex_lock(&robust), EOWNERDEAD);
    CHECK("consistent", pthread_mutex_consistent(&robust), 0);
    CHECK("robust unlock", pthread_mutex_unlock(&robust), 0);
    pthread_join(t[0], 0);

    struct { pthread_mutex_t m; int value; } *s =
        mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    CHECK("shared init", create(&s->m, PTHREAD_MUTEX_NORMAL, 0, 1), 0);
    pid_t child = fork();
    for (int i = 0; i < 2000; i++) {
        pthread_mutex_lock(&s->m);
        s->value++;
        pthread_mutex_unlock(&s->m);
    }
    if (!child) _exit(0);
    waitpid(child, 0, 0);
    CHECK("shared value", s->value, 4000);
end:
    puts(bad ? "linux-pi-mutex: FAIL" : "linux-pi-mutex: PASS");
    return bad;
}
