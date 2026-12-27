/* Waiting for a signal sleeps: it costs no CPU time and ends promptly.
 *   lxe run /opt/linux_signal_sleep
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failures;
static volatile int caught;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_signal_sleep: FAILED %s (errno %d)\n", what, errno);
    }
}

static long now_ms(clockid_t clock) {
    struct timespec t;
    clock_gettime(clock, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void note(int sig) { (void)sig; caught++; }

static long cpu;
static atomic_long received;

static void *receiver(void *arg) {
    long got = 0;
    siginfo_t info;
    while (got < 5 && sigwaitinfo(arg, &info) == SIGUSR1) received = ++got;
    cpu = now_ms(CLOCK_THREAD_CPUTIME_ID);
    return (void *)got;
}

int main(void) {
    sigset_t set, old;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigprocmask(SIG_BLOCK, &set, &old);
    pthread_t thread;
    pthread_create(&thread, 0, receiver, &set);
    for (int i = 0; i < 5; i++) {
        usleep(400000);
        pthread_kill(thread, SIGUSR1);
        /* Another blocked signal must not end the wait. */
        pthread_kill(thread, SIGCHLD);
        /* A second one while the first is pending would be lost. On a busy
         * computer the receiver may need longer than the pause above. */
        long sent = now_ms(CLOCK_MONOTONIC);
        while (received <= i && now_ms(CLOCK_MONOTONIC) - sent < 10000) usleep(10000);
        if (received <= i) {
            check(0, "the signal did not end the wait");
            return 1;
        }
    }
    void *got;
    pthread_join(thread, &got);
    check((long)got == 5, "sigwaitinfo");
    printf("linux_signal_sleep: %ld ms of CPU time in 2 s\n", cpu);
    check(cpu < 60, "CPU time while waiting");

    struct timespec limit = {0, 300000000}, none = {0, 0};
    long start = now_ms(CLOCK_MONOTONIC);
    check(sigtimedwait(&set, 0, &limit) == -1 && errno == EAGAIN && now_ms(CLOCK_MONOTONIC) - start >= 299,
          "time limit");
    check(sigtimedwait(&set, 0, &none) == -1 && errno == EAGAIN, "no waiting");
    raise(SIGUSR1);
    check(sigtimedwait(&set, 0, &none) == SIGUSR1, "signal queued before");

    /* A handler ends both calls. Children without a handler do not. */
    struct sigaction sa = {.sa_handler = note};
    sigaction(SIGUSR2, &sa, 0);
    pid_t me = getpid();
    for (int suspend = 0; suspend < 2; suspend++) {
        caught = 0;
        pid_t quiet = fork();
        if (quiet == 0) _exit(0);
        pid_t sender = fork();
        if (sender == 0) {
            usleep(300000);
            kill(me, SIGUSR2);
            _exit(0);
        }
        start = now_ms(CLOCK_MONOTONIC);
        int result = suspend ? sigsuspend(&old) : sigwaitinfo(&set, 0);
        int error = errno;
        check(result == -1 && error == EINTR && caught == 1 && now_ms(CLOCK_MONOTONIC) - start >= 100,
              suspend ? "sigsuspend" : "interrupted sigwaitinfo");
        waitpid(quiet, 0, 0);
        waitpid(sender, 0, 0);
    }
    if (!failures) puts("linux_signal_sleep: PASS");
    return failures != 0;
}
