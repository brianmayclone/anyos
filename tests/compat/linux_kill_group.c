/* kill() for process groups, as shells and terminals use it.
 *   lxe run /opt/linux_kill_group
 */
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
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

int main(void) {
    alarm(20);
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
