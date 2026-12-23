/* alarm, setitimer, pause and sleeps that end with a signal.
 *   lxe run /opt/linux_itimer
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int failures;
static volatile sig_atomic_t caught;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_itimer: FAILED %s (errno %d, caught %d)\n", what, errno, caught);
    }
}

static void note(int sig) { (void)sig; caught++; }

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void arm(long first_ms, long interval_ms) {
    struct itimerval t = {{interval_ms / 1000, interval_ms % 1000 * 1000}, {first_ms / 1000, first_ms % 1000 * 1000}};
    caught = 0;
    check(setitimer(ITIMER_REAL, &t, 0) == 0, "setitimer");
}

/* Sleeps through signals. */
static void rest(long ms) {
    for (long end = now_ms() + ms; now_ms() < end;) usleep(5000);
}

/* A child that must die from `sig`, sent by its parent if not SIGALRM. */
static void dies(int sig, const char *what) {
    pid_t pid = fork();
    if (pid == 0) {
        prctl(PR_SET_PDEATHSIG, SIGKILL);
        signal(sig, SIG_DFL);
        if (sig == SIGALRM) alarm(1);
        sleep(8);
        _exit(1);
    }
    long start = now_ms();
    int status = 0;
    if (sig != SIGALRM) {
        usleep(200000);
        kill(pid, sig);
    }
    check(waitpid(pid, &status, 0) == pid && WIFSIGNALED(status) && WTERMSIG(status) == sig
          && now_ms() - start < 4000, what);
}

int main(int argc, char **argv) {
    struct itimerval t;
    if (argc > 1) { /* after execve: the timer of the old image still runs */
        signal(SIGALRM, note);
        check(getitimer(ITIMER_REAL, &t) == 0 && t.it_value.tv_sec + t.it_value.tv_usec > 0, "kept by execve");
        pause();
        _exit(failures || caught != 1);
    }
    struct sigaction sa = {.sa_handler = note};
    sigaction(SIGALRM, &sa, 0);

    /* One shot: pause waits for it, and it fires once. */
    long start = now_ms();
    arm(200, 0);
    check(pause() == -1 && errno == EINTR && caught == 1, "pause");
    long took = now_ms() - start;
    check(took >= 199 && took < 1500, "one-shot time");
    rest(300);
    check(caught == 1, "one shot only");
    check(getitimer(ITIMER_REAL, &t) == 0 && !t.it_value.tv_sec && !t.it_value.tv_usec, "expired reads zero");

    /* Periodic, then cancelled. */
    arm(50, 50);
    rest(1000);
    check(caught >= 10 && caught <= 21, "periodic");
    check(getitimer(ITIMER_REAL, &t) == 0 && t.it_interval.tv_usec == 50000 && t.it_value.tv_usec > 0, "getitimer");
    arm(0, 50);
    caught = 0; /* one may have come right before */
    rest(200);
    check(caught == 0, "cancel");

    /* A sleep ends early and reports the rest. */
    struct timespec want = {3, 0}, left = {9, 9};
    arm(200, 0);
    check(nanosleep(&want, &left) == -1 && errno == EINTR && left.tv_sec == 2 && left.tv_nsec > 0, "nanosleep");

    /* An ignored signal does not end it. */
    signal(SIGALRM, SIG_IGN);
    start = now_ms();
    arm(50, 0);
    check(usleep(300000) == 0 && now_ms() - start >= 299, "ignored signal");
    sigaction(SIGALRM, &sa, 0);

    /* alarm shares the timer and returns the remaining seconds. */
    arm(10000, 0);
    check(alarm(5) == 10, "alarm replaces setitimer");
    check(alarm(0) == 5 && alarm(0) == 0, "alarm cancel");
    t.it_value.tv_usec = 1000000;
    check(setitimer(ITIMER_REAL, &t, 0) == -1 && errno == EINVAL, "invalid time");
    check(setitimer(9, &t, 0) == -1 && errno == EINVAL, "invalid timer");

    /* fork does not inherit, execve does. */
    arm(300, 0);
    pid_t pid = fork();
    int status;
    if (pid == 0) {
        int none = getitimer(ITIMER_REAL, &t) == 0 && !t.it_value.tv_sec && !t.it_value.tv_usec;
        rest(500);
        _exit(!none || caught);
    }
    while (waitpid(pid, &status, 0) != pid);
    check(status == 0 && caught == 1, "not inherited by fork");
    pid = fork();
    if (pid == 0) {
        arm(500, 0);
        execl(argv[0], argv[0], "kept", (char *)0);
        _exit(9);
    }
    check(waitpid(pid, &status, 0) == pid && status == 0, "execve");

    dies(SIGALRM, "default action of alarm");
    dies(SIGTERM, "SIGTERM ends a sleep");
    if (!failures) puts("linux_itimer: PASS");
    return failures != 0;
}
