/* timer_create, the CPU time timers and the values that reach the program.
 *   lxe run /opt/linux_posix_timer
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/signalfd.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failures;
static volatile sig_atomic_t caught, code, value, overrun;
static timer_t watched;
static volatile int late, watching;
static volatile int threads_a, threads_b;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_posix_timer: FAILED %s (errno %d, caught %d, overrun %d)\n", what, errno, caught, overrun);
    }
}

static void note(int sig, siginfo_t *info, void *context) {
    (void)sig; (void)context;
    caught++;
    code = info->si_code;
    value = info->si_value.sival_int;
    overrun = info->si_overrun;
    /* The next expiration, already queued, must not change the count. */
    if (caught == 1 && watching) usleep(50000);
    if (caught == 1 && watching) late = timer_getoverrun(watched) == overrun ? overrun : -1;
}

static void on_a(union sigval v) { __sync_fetch_and_add(&threads_a, v.sival_int); }
static void on_b(union sigval v) { __sync_fetch_and_add(&threads_b, v.sival_int); }

static long now_ms(clockid_t clock) {
    struct timespec t;
    clock_gettime(clock, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static struct itimerspec span(long first_ms, long interval_ms) {
    return (struct itimerspec){{interval_ms / 1000, interval_ms % 1000 * 1000000},
                               {first_ms / 1000, first_ms % 1000 * 1000000}};
}

static void arm(timer_t t, long first_ms, long interval_ms) {
    struct itimerspec s = span(first_ms, interval_ms);
    caught = 0;
    check(timer_settime(t, 0, &s, 0) == 0, "timer_settime");
}

static void rest(long ms) {
    for (long end = now_ms(CLOCK_MONOTONIC) + ms; now_ms(CLOCK_MONOTONIC) < end;) usleep(5000);
}

/* Returns the CPU time used until the first signal, or -1. */
static long burn(void) {
    long start = now_ms(CLOCK_PROCESS_CPUTIME_ID), limit = now_ms(CLOCK_MONOTONIC) + 5000;
    volatile unsigned long work = 0;
    while (!caught && now_ms(CLOCK_MONOTONIC) < limit)
        for (int i = 0; i < 100000; i++) work += i;
    return caught ? now_ms(CLOCK_PROCESS_CPUTIME_ID) - start : -1;
}

static void *other(void *arg) {
    *(pid_t *)arg = syscall(SYS_gettid);
    sigset_t set;
    siginfo_t info;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR2);
    struct timespec limit = {3, 0};
    int sig = sigtimedwait(&set, &info, &limit);
    return (void *)(long)(sig == SIGUSR2 && info.si_code == SI_TIMER && info.si_value.sival_int == 77);
}

/* State, wait channel and CPU time of every thread, from /proc. */
static void show_threads(void) {
    DIR *tasks = opendir("/proc/self/task");
    char path[80], line[512];
    for (struct dirent *e; tasks && (e = readdir(tasks));) {
        if (e->d_name[0] == '.') continue;
        snprintf(path, sizeof path, "/proc/self/task/%.20s/stat", e->d_name);
        FILE *f = fopen(path, "r");
        if (f && fgets(line, sizeof line, f)) printf("linux_posix_timer: thread %s", line);
        if (f) fclose(f);
    }
    if (tasks) closedir(tasks);
}

int main(int argc, char **argv) {
    timer_t t, u;
    struct itimerspec s;
    if (argc > 1) /* after execve: the old timer is gone */
        _exit(syscall(SYS_timer_gettime, 0, &s) != -1 || errno != EINVAL);

    struct sigaction sa = {.sa_sigaction = note, .sa_flags = SA_SIGINFO};
    sigaction(SIGALRM, &sa, 0);
    sigaction(SIGUSR1, &sa, 0);
    sigaction(SIGPROF, &sa, 0);
    sigaction(SIGVTALRM, &sa, 0);

    /* One shot with a value. */
    struct sigevent ev = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGUSR1};
    ev.sigev_value.sival_ptr = (void *)0x1234567855;
    check(timer_create(CLOCK_MONOTONIC, &ev, &t) == 0, "timer_create");
    long start = now_ms(CLOCK_MONOTONIC);
    arm(t, 200, 0);
    check(timer_gettime(t, &s) == 0 && s.it_value.tv_nsec > 0 && !s.it_interval.tv_nsec, "timer_gettime");
    pause();
    long took = now_ms(CLOCK_MONOTONIC) - start;
    check(took >= 199 && took < 1500 && caught == 1 && code == SI_TIMER && value == 0x34567855, "one shot");
    check(timer_gettime(t, &s) == 0 && !s.it_value.tv_sec && !s.it_value.tv_nsec, "expired reads zero");

    /* Periodic. Expirations while the signal is blocked count as overruns. */
    arm(t, 50, 50);
    rest(1000);
    check(caught >= 10 && caught <= 21, "periodic");
    sigset_t block, old;
    sigemptyset(&block);
    sigaddset(&block, SIGUSR1);
    arm(t, 0, 0);
    sigprocmask(SIG_BLOCK, &block, &old);
    arm(t, 20, 20);
    rest(500);
    watched = t;
    watching = 1;
    sigprocmask(SIG_SETMASK, &old, 0);
    watching = 0;
    check(late >= 10 && late <= 30, "overrun");
    arm(t, 0, 0);
    /* One that expired just before may still arrive, but none after it. */
    rest(20);
    caught = 0;
    rest(100);
    check(caught == 0, "cancel");

    /* Absolute time on both clocks. */
    clockid_t clocks[] = {CLOCK_MONOTONIC, CLOCK_REALTIME};
    for (int i = 0; i < 2; i++) {
        check(timer_create(clocks[i], 0, &u) == 0, "default event");
        struct timespec at;
        clock_gettime(clocks[i], &at);
        s = (struct itimerspec){.it_value = at};
        s.it_value.tv_nsec += 200000000;
        if (s.it_value.tv_nsec >= 1000000000) s.it_value.tv_sec++, s.it_value.tv_nsec -= 1000000000;
        caught = 0;
        start = now_ms(CLOCK_MONOTONIC);
        check(timer_settime(u, TIMER_ABSTIME, &s, 0) == 0, "absolute");
        while (!caught && now_ms(CLOCK_MONOTONIC) - start < 3000) usleep(5000);
        took = now_ms(CLOCK_MONOTONIC) - start;
        check(caught == 1 && took >= 190 && took < 1500, i ? "absolute wall time" : "absolute time");
        check(timer_delete(u) == 0, "timer_delete");
    }

    /* Two timers share a signal. Neither may get lost. */
    int queue;
    sigprocmask(SIG_BLOCK, &block, 0);
    queue = signalfd(-1, &block, SFD_NONBLOCK);
    ev.sigev_value.sival_int = 2;
    check(timer_create(CLOCK_MONOTONIC, &ev, &u) == 0, "second timer");
    arm(t, 50, 0);
    arm(u, 50, 0);
    int seen = 0;
    struct signalfd_siginfo record;
    for (int i = 0; i < 100 && seen != 3; i++) {
        usleep(10000);
        if (read(queue, &record, sizeof record) == sizeof record && record.ssi_code == SI_TIMER)
            seen |= record.ssi_int == 2 ? 2 : record.ssi_ptr == 0x1234567855 || sizeof(long) == 4 ? 1 : 0;
    }
    check(seen == 3, "two timers, one signal");
    close(queue);
    sigprocmask(SIG_SETMASK, &old, 0);
    check(timer_delete(u) == 0 && syscall(SYS_timer_delete, 1) == -1 && errno == EINVAL, "deleted once");

    /* One thread as the receiver. */
    sigaddset(&block, SIGUSR2);
    sigprocmask(SIG_BLOCK, &block, &old);
    pthread_t thread;
    volatile pid_t tid = 0;
    void *good = 0;
    pthread_create(&thread, 0, other, (void *)&tid);
    while (!tid) usleep(1000);
    struct sigevent one = {.sigev_notify = SIGEV_THREAD_ID, .sigev_signo = SIGUSR2};
    one.sigev_value.sival_int = 77;
    one._sigev_un._tid = tid;
    check(timer_create(CLOCK_MONOTONIC, &one, &u) == 0, "SIGEV_THREAD_ID");
    arm(u, 100, 0);
    pthread_join(thread, &good);
    check(good != 0, "signal for one thread");
    timer_delete(u);
    one._sigev_un._tid = getppid();
    check(timer_create(CLOCK_MONOTONIC, &one, &u) == -1 && errno == EINVAL, "foreign thread");
    sigprocmask(SIG_SETMASK, &old, 0);

    /* The C library calls a function in a new thread. */
    timer_t a, b;
    struct sigevent call = {.sigev_notify = SIGEV_THREAD, .sigev_notify_function = on_a};
    call.sigev_value.sival_int = 1;
    check(timer_create(CLOCK_MONOTONIC, &call, &a) == 0, "SIGEV_THREAD");
    call.sigev_notify_function = on_b;
    check(timer_create(CLOCK_REALTIME, &call, &b) == 0, "SIGEV_THREAD, second");
    arm(a, 50, 50);
    arm(b, 50, 0);
    rest(1000);
    check(threads_a >= 8 && threads_a <= 21 && threads_b == 1, "function calls");
    timer_delete(a);
    timer_delete(b);

    /* CPU time does not pass while the process sleeps. */
    struct itimerval cpu = {.it_value.tv_usec = 200000};
    caught = 0;
    check(setitimer(ITIMER_PROF, &cpu, 0) == 0, "ITIMER_PROF");
    long all = now_ms(CLOCK_PROCESS_CPUTIME_ID), own = now_ms(CLOCK_THREAD_CPUTIME_ID);
    rest(600);
    if (caught) { /* Seen twice in many runs. Show which thread was charged. */
        printf("linux_posix_timer: process %ld ms, this thread %ld ms\n",
               now_ms(CLOCK_PROCESS_CPUTIME_ID) - all, now_ms(CLOCK_THREAD_CPUTIME_ID) - own);
        show_threads();
    }
    check(caught == 0, "no CPU time in a sleep");
    long used = burn();
    check(used >= 100 && used < 600, "ITIMER_PROF time");
    caught = 0;
    check(setitimer(ITIMER_VIRTUAL, &cpu, 0) == 0, "ITIMER_VIRTUAL");
    used = burn();
    check(used >= 190 && used < 1500, "ITIMER_VIRTUAL time");
    clockid_t cpus[] = {CLOCK_PROCESS_CPUTIME_ID, CLOCK_THREAD_CPUTIME_ID};
    for (int i = 0; i < 2; i++) {
        check(timer_create(cpus[i], &ev, &u) == 0, "CPU clock");
        arm(u, 200, 0);
        used = burn();
        check(used >= 190 && used < 600, i ? "thread CPU timer" : "process CPU timer");
        timer_delete(u);
    }

    clockid_t mine;
    check(pthread_getcpuclockid(pthread_self(), &mine) == 0 && now_ms(mine) >= 400
          && now_ms(mine) <= now_ms(CLOCK_PROCESS_CPUTIME_ID), "pthread_getcpuclockid");

    /* Errors. */
    ev.sigev_signo = 99;
    check(timer_create(CLOCK_MONOTONIC, &ev, &u) == -1 && errno == EINVAL, "invalid signal");
    check(timer_create(55, 0, &u) == -1 && errno == EINVAL, "invalid clock");
    s = span(1, 0);
    s.it_value.tv_nsec = 1000000000;
    check(timer_settime(t, 0, &s, 0) == -1 && errno == EINVAL, "invalid time");

    /* fork and execve drop the timers. */
    arm(t, 300, 0);
    int status;
    pid_t pid = fork();
    if (pid == 0) _exit(syscall(SYS_timer_gettime, 0, &s) != -1 || errno != EINVAL);
    check(waitpid(pid, &status, 0) == pid && status == 0, "not inherited by fork");
    pid = fork();
    if (pid == 0) {
        timer_create(CLOCK_MONOTONIC, 0, &u);
        execl(argv[0], argv[0], "gone", (char *)0);
        _exit(9);
    }
    while (waitpid(pid, &status, 0) != pid);
    check(status == 0, "dropped by execve");
    if (!failures) puts("linux_posix_timer: PASS");
    return failures != 0;
}
