/* kill() for process groups, as shells and terminals use it, and SIGKILL that
 * a program sends to itself: it ends all threads, whoever asks and whichever
 * thread is named.
 *   lxe run /opt/linux_kill_group
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;
static volatile sig_atomic_t caught;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_kill_group: FAILED %s (errno %d)\n", what, errno);
    }
}

static void note(int sig) { caught = sig; }
static void *idle(void *arg) { for (;;) pause(); return arg; }

/* A process with a second thread in `group`, 0 for a new one. */
static pid_t start(pid_t group) {
    int ready[2];
    char c;
    if (pipe(ready)) return -1;
    pid_t pid = fork();
    if (pid == 0) {
        pthread_t t;
        signal(SIGTERM, SIG_DFL);
        setpgid(0, group);
        pthread_create(&t, 0, idle, 0);
        (void)!write(ready[1], "x", 1);
        idle(0);
    }
    close(ready[1]);
    check(read(ready[0], &c, 1) == 1, "start");
    close(ready[0]);
    return pid;
}

static int died(pid_t pid, int sig) {
    int status = 0;
    return waitpid(pid, &status, 0) == pid && WIFSIGNALED(status) && WTERMSIG(status) == sig;
}

static pid_t peer;
static void end_self(int how) {
    if (how == 0) raise(SIGKILL);
    else if (how == 1) kill(getpid(), SIGKILL);
    else syscall(SYS_tgkill, getpid(), peer, SIGKILL);
}
static void *worker(void *how) {
    usleep(20000);
    peer = getpid();
    end_self((int)(long)how);
    return idle(0);
}
static void *named(void *arg) { __atomic_store_n(&peer, gettid(), __ATOMIC_RELEASE); return idle(arg); }

/* The caller is a worker while the first thread waits, or the other way round. */
static void ends_itself(int how, int by_worker) {
    pid_t pid = fork();
    if (pid == 0) {
        pthread_t t, u;
        pthread_create(&t, 0, idle, 0);
        if (by_worker) {
            pthread_create(&u, 0, worker, (void *)(long)how);
        } else {
            pthread_create(&u, 0, named, 0);
            while (!__atomic_load_n(&peer, __ATOMIC_ACQUIRE)) usleep(1000);
            end_self(how);
        }
        idle(0);
    }
    int status = 0, gone = 0;
    for (int i = 0; i < 100 && !(gone = waitpid(pid, &status, WNOHANG) == pid); i++) usleep(20000);
    if (!gone || !WIFSIGNALED(status) || WTERMSIG(status) != SIGKILL) {
        failures++;
        printf("linux_kill_group: FAILED SIGKILL to itself, way %d by %s: %s, status %#x\n", how, by_worker ? "a worker" : "the first thread", gone ? "ended" : "still there", status);
    }
    if (!gone) { kill(pid, SIGKILL); waitpid(pid, 0, 0); }
}

int main(void) {
    alarm(40);
    int signals[] = {SIGHUP, SIGKILL, SIGTERM};
    for (int i = 0; i < 3; i++) {
        pid_t a = start(0), b = start(a), other = start(0);
        check(kill(-a, 0) == 0, "probe a group");
        check(kill(-a, signals[i]) == 0, "signal a group");
        check(died(a, signals[i]), "group leader ends");
        check(died(b, signals[i]), "second member ends");
        errno = 0;
        check(kill(-a, SIGTERM) == -1 && errno == ESRCH, "empty group");
        check(waitpid(other, 0, WNOHANG) == 0, "another group survives");
        check(killpg(other, SIGKILL) == 0 && died(other, SIGKILL), "killpg");
    }
    for (int i = 0; i < 6; i++) ends_itself(i / 2, i % 2);
    /* Own group, in a child so that the launcher is not affected. */
    pid_t pid = fork();
    if (pid == 0) {
        setpgid(0, 0);
        pid_t member = start(getpid());
        signal(SIGTERM, note);
        int ok = kill(0, SIGTERM) == 0 && died(member, SIGTERM) && caught == SIGTERM;
        _exit(ok && !failures ? 0 : 1);
    }
    int status = 1;
    check(waitpid(pid, &status, 0) == pid && status == 0, "own group");
    if (!failures) puts("linux_kill_group: PASS");
    return failures != 0;
}
