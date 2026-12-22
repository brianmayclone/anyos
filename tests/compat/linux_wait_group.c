/* Waiting for the children of one process group, as rust-analyzer does.
 *   lxe run /opt/linux_wait_group
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_wait_group: FAILED %s (errno %d)\n", what, errno);
    }
}

/* A child in `group`, 0 for a new one. It ends with `code`, or stays. */
static pid_t start(pid_t group, int code) {
    pid_t pid = fork();
    if (pid == 0) {
        setpgid(0, group);
        while (code < 0) pause();
        _exit(code);
    }
    /* Both sides set it, so that the parent does not depend on timing. */
    if (setpgid(pid, group ? group : pid) && errno != EACCES && errno != ESRCH)
        check(0, "setpgid");
    return pid;
}

static int ended(pid_t got, pid_t pid, int status, int code) {
    return got == pid && WIFEXITED(status) && WEXITSTATUS(status) == code;
}

static int none(pid_t got) { return got == -1 && errno == ECHILD; }

int main(void) {
    int status = 0;
    siginfo_t info;
    alarm(20);

    pid_t other = start(0, -1);     /* runs all the time */
    pid_t done = start(other, 5);   /* ended, but not in the group asked for */
    check(waitid(P_PID, done, &info, WEXITED | WNOWAIT) == 0, "other child ended");

    pid_t a = start(0, -1), b = start(a, 7);
    pid_t got = waitpid(-a, &status, 0);
    check(ended(got, b, status, 7), "member of the group");
    check(waitpid(-a, &status, WNOHANG) == 0, "leader still runs");
    kill(a, SIGKILL);
    check(waitpid(-a, &status, 0) == a && WIFSIGNALED(status), "leader ends");
    check(none(waitpid(-a, &status, 0)), "empty group");

    a = start(0, 3);
    check(waitid(P_PID, a, &info, WEXITED | WNOWAIT) == 0, "leader ended");
    memset(&info, 0, sizeof info);
    check(waitid(P_PGID, a, &info, WEXITED) == 0 && info.si_pid == a && info.si_status == 3,
          "waitid with a group");
    check(waitid(P_PGID, a, &info, WEXITED) == -1 && errno == ECHILD, "waitid, empty group");

    /* The own group. Neither of the two others belongs to it. */
    check(none(waitpid(0, &status, 0)), "own group without children");
    pid_t mine = fork();
    if (mine == 0) _exit(9);
    got = waitpid(0, &status, 0);
    check(ended(got, mine, status, 9), "own group");

    got = waitpid(-1, &status, 0);
    check(ended(got, done, status, 5), "any child");
    kill(other, SIGKILL);
    check(waitpid(-other, &status, 0) == other, "last child");
    check(none(waitpid(-1, &status, 0)), "no child left");
    if (!failures) puts("linux_wait_group: PASS");
    return failures != 0;
}
