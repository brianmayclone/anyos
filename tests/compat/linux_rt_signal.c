/* Real-time signals: every instance arrives, in order, with its value.
 *   lxe run /opt/linux_rt_signal
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/signalfd.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failures, count, order[64], values[64], codes[64];
static volatile int masked;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_rt_signal: FAILED %s (errno %d, count %d)\n", what, errno, count);
    }
}

static void note(int sig, siginfo_t *info, void *context) {
    (void)context;
    sigset_t now;
    sigprocmask(SIG_BLOCK, 0, &now);
    if (sigismember(&now, sig) && !sigismember(&now, SIGUSR1)) masked++;
    if (count < 64) {
        order[count] = sig;
        codes[count] = info->si_code;
        values[count] = info->si_value.sival_int;
    }
    count++;
}

static int queue(int sig, int value) {
    return sigqueue(getpid(), sig, (union sigval){.sival_int = value});
}

static void *waiter(void *arg) {
    sigset_t set;
    siginfo_t info;
    sigemptyset(&set);
    sigaddset(&set, SIGRTMIN + 3);
    *(volatile pid_t *)arg = syscall(SYS_gettid);
    int sig = sigtimedwait(&set, &info, &(struct timespec){5, 0});
    return (void *)(long)(sig == SIGRTMIN + 3 && info.si_code == SI_QUEUE && info.si_value.sival_int == 9);
}

int main(void) {
    struct sigaction sa = {.sa_sigaction = note, .sa_flags = SA_SIGINFO}, got;
    sigaddset(&sa.sa_mask, SIGRTMAX);
    for (int sig = SIGRTMIN; sig <= SIGRTMAX; sig++) check(sigaction(sig, &sa, 0) == 0, "sigaction");
    sigaction(SIGUSR1, &sa, 0);
    check(sigaction(SIGRTMIN, 0, &got) == 0 && got.sa_sigaction == note && sigismember(&got.sa_mask, SIGRTMAX)
          && !sigismember(&got.sa_mask, 32 + 1), "action reads back");
    /* posix_spawn of bionic reads the action of every signal. */
    for (int sig = 1; sig <= 64; sig++) {
        struct { void *handler; unsigned long flags; void *restorer; unsigned long mask; } raw = {&raw, 0, 0, 0};
        check(syscall(SYS_rt_sigaction, sig, 0, &raw, 8) == 0, "read action");
        if (sig == SIGKILL || sig == SIGSTOP)
            check(raw.handler == 0 && syscall(SYS_rt_sigaction, sig, &raw, 0, 8) == -1 && errno == EINVAL, "fixed action");
    }

    /* Direct delivery, also of the highest signal. */
    check(raise(SIGRTMIN) == 0 && count == 1 && order[0] == SIGRTMIN && codes[0] == SI_TKILL, "raise");
    check(kill(getpid(), SIGRTMAX) == 0 && count == 2 && order[1] == SIGRTMAX && codes[1] == SI_USER, "kill");
    check(syscall(SYS_tkill, syscall(SYS_gettid), SIGRTMIN + 1) == 0 && count == 3 && codes[2] == SI_TKILL, "tkill");
    check(masked == 3, "own signal is blocked in the handler");

    /* Blocked signals queue: lowest number first, then in order of sending. */
    sigset_t all, old, pending;
    sigfillset(&all);
    sigprocmask(SIG_BLOCK, &all, &old);
    count = 0;
    for (int i = 0; i < 5; i++) check(queue(SIGRTMIN + 2, 100 + i) == 0, "sigqueue");
    for (int i = 0; i < 3; i++) check(queue(SIGRTMIN + 1, 200 + i) == 0, "sigqueue");
    queue(SIGUSR1, 1);
    queue(SIGUSR1, 2);
    check(sigpending(&pending) == 0 && sigismember(&pending, SIGRTMIN + 2) && sigismember(&pending, SIGUSR1)
          && !sigismember(&pending, SIGRTMAX) && count == 0, "pending");
    /* Take them one at a time, as nested handlers would run in reverse. */
    int want[] = {200, 201, 202, 100, 101, 102, 103, 104}, ok = 1;
    siginfo_t info;
    check(sigtimedwait(&all, &info, &(struct timespec){0, 0}) == SIGUSR1 && info.si_value.sival_int == 1, "classic first");
    for (int i = 0; i < 8; i++) {
        int sig = sigtimedwait(&all, &info, &(struct timespec){0, 0});
        ok &= sig == SIGRTMIN + (i < 3 ? 1 : 2) && info.si_value.sival_int == want[i] && info.si_code == SI_QUEUE
            && info.si_pid == getpid() && info.si_uid == getuid();
    }
    check(ok, "order and values");
    check(sigtimedwait(&all, &info, &(struct timespec){0, 0}) == -1 && errno == EAGAIN, "classic signals coalesce");

    /* The same through handlers and signalfd. */
    for (int i = 0; i < 4; i++) queue(SIGRTMIN + 4, i);
    sigprocmask(SIG_SETMASK, &old, 0);
    check(count == 4 && values[0] == 0 && values[1] == 1 && values[2] == 2 && values[3] == 3, "handler for each instance");
    sigprocmask(SIG_BLOCK, &all, 0);
    int fd = signalfd(-1, &all, SFD_NONBLOCK);
    queue(SIGRTMAX, 41);
    queue(SIGRTMAX, 42);
    struct signalfd_siginfo record[3];
    check(read(fd, record, sizeof record) == 2 * sizeof *record && record[0].ssi_signo == (unsigned)SIGRTMAX
          && record[0].ssi_int == 41 && record[1].ssi_int == 42 && record[1].ssi_pid == (unsigned)getpid(), "signalfd");
    close(fd);

    /* sigsuspend restores a mask with real-time signals. */
    sigset_t open_one = all;
    sigdelset(&open_one, SIGRTMIN + 5);
    count = 0;
    queue(SIGRTMIN + 5, 7);
    check(sigsuspend(&open_one) == -1 && errno == EINTR && count == 1 && values[0] == 7, "sigsuspend");
    sigprocmask(SIG_BLOCK, 0, &pending);
    check(sigismember(&pending, SIGRTMIN + 5) && sigismember(&pending, SIGRTMAX), "mask after the handler");

    /* One thread as the receiver. */
    pthread_t thread;
    volatile pid_t tid = 0;
    void *good = 0;
    pthread_create(&thread, 0, waiter, (void *)&tid);
    while (!tid) usleep(1000);
    check(pthread_sigqueue(thread, SIGRTMIN + 3, (union sigval){.sival_int = 9}) == 0, "pthread_sigqueue");
    pthread_join(thread, &good);
    check(good != 0, "signal for one thread");

    /* Two timers share a real-time signal. Each keeps its own instance. */
    timer_t a, b;
    struct sigevent ev = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGRTMIN + 6};
    ev.sigev_value.sival_int = 1;
    check(timer_create(CLOCK_MONOTONIC, &ev, &a) == 0, "timer");
    ev.sigev_value.sival_int = 2;
    check(timer_create(CLOCK_MONOTONIC, &ev, &b) == 0, "second timer");
    struct itimerspec once = {{0, 0}, {0, 20000000}};
    timer_settime(a, 0, &once, 0);
    timer_settime(b, 0, &once, 0);
    usleep(300000);
    int seen = 0, taken = 0;
    sigset_t one;
    sigemptyset(&one);
    sigaddset(&one, SIGRTMIN + 6);
    while (sigtimedwait(&one, &info, &(struct timespec){0, 0}) > 0) {
        taken++;
        seen |= info.si_code == SI_TIMER ? info.si_value.sival_int : 8;
    }
    check(seen == 3 && taken == 2, "one instance for each timer");

    /* A full queue is an error for sigqueue, not for kill. */
    struct timespec none = {0, 0};
    int sent = 0;
    while (sent < 100000 && queue(SIGRTMIN + 7, sent) == 0) sent++;
    if (sent < 100000) check(errno == EAGAIN && sent >= 32 && kill(getpid(), SIGRTMIN + 7) == 0, "full queue");
    ok = 1;
    for (int i = 0; i < sent; i++) ok &= sigtimedwait(&all, &info, &none) == SIGRTMIN + 7 && info.si_value.sival_int == i;
    check(ok, "queue drains in order");
    while (sigtimedwait(&all, &info, &none) > 0) {}

    /* Errors and the default action. */
    check(queue(65, 0) == -1 && errno == EINVAL, "invalid signal");
    memset(&info, 0, sizeof info);
    info.si_code = SI_USER;
    check(syscall(SYS_rt_sigqueueinfo, getppid(), SIGRTMIN, &info) == -1 && errno == EPERM, "forged sender");
    int fatal[] = {SIGRTMIN, SIGRTMAX, SIGXCPU, SIGVTALRM, SIGPROF, SIGIO, SIGSYS};
    for (unsigned i = 0; i < sizeof fatal / sizeof *fatal; i++) {
        int status;
        pid_t pid = fork();
        if (pid == 0) {
            signal(fatal[i], SIG_DFL);
            sigprocmask(SIG_UNBLOCK, &all, 0);
            raise(SIGURG); /* ignored by default */
            sleep(5);
            _exit(0);
        }
        usleep(200000);
        check(kill(pid, fatal[i]) == 0 && waitpid(pid, &status, 0) == pid && WIFSIGNALED(status)
              && WTERMSIG(status) == fatal[i], "default action ends the process");
    }
    if (!failures) puts("linux_rt_signal: PASS");
    return failures != 0;
}
