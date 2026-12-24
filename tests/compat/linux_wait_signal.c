/* wait4 and waitid while a signal arrives: EINTR, SA_RESTART and the default
 * action. Also builds for i386 (-m32).
 *   lxe run /opt/linux_wait_signal
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;
static volatile sig_atomic_t caught;

static void check(int ok, const char *what, int kind) {
    if (!ok) {
        failures++;
        printf("linux_wait_signal: FAILED %s, call %d (errno %d)\n", what, kind, errno);
    }
}

static void note(int sig) { (void)sig; caught++; }

static pid_t sleeper(int ms) {
    pid_t pid = fork();
    if (pid == 0) {
        prctl(PR_SET_PDEATHSIG, SIGKILL);
        usleep(ms * 1000);
        _exit(7);
    }
    return pid;
}

/* Returns the child, or -1. */
static pid_t wait_for(int kind, pid_t pid) {
    siginfo_t info;
    memset(&info, 0, sizeof info);
    if (kind == 0) return waitpid(pid, 0, 0);
    return waitid(P_PID, pid, &info, WEXITED) ? -1 : info.si_pid;
}

/* Send `sig` to this process in 100 ms. */
static pid_t send_later(int sig) {
    pid_t pid = fork();
    if (pid == 0) {
        usleep(100000);
        kill(getppid(), sig);
        _exit(0);
    }
    return pid;
}

/* Send SIGALRM to this process in 100 ms and end `child` some time later. The
 * child does not end by itself: a busy host can stand still for longer. */
static pid_t ring(int flags, pid_t child) {
    struct sigaction sa = {.sa_handler = note, .sa_flags = flags};
    sigaction(SIGALRM, &sa, 0);
    caught = 0;
    pid_t pid = fork();
    if (pid == 0) {
        usleep(100000);
        kill(getppid(), SIGALRM);
        usleep(300000);
        kill(child, SIGKILL);
        _exit(0);
    }
    return pid;
}

int main(void) {
    for (int kind = 0; kind < 2; kind++) {
        pid_t pid = sleeper(20000);
        pid_t sender = ring(0, pid);
        errno = 0;
        check(wait_for(kind, pid) == -1 && errno == EINTR && caught == 1, "EINTR", kind);
        check(wait_for(kind, pid) == pid, "wait again", kind);
        check(waitpid(sender, 0, 0) == sender, "sender", kind);

        pid = sleeper(20000);
        sender = ring(SA_RESTART, pid);
        check(wait_for(kind, pid) == pid && caught == 1, "SA_RESTART", kind);
        check(waitpid(sender, 0, 0) == sender, "sender", kind);

        /* An ignored signal does not end the wait. */
        pid = sleeper(300);
        signal(SIGUSR1, SIG_IGN);
        sender = send_later(SIGUSR1);
        check(wait_for(kind, pid) == pid, "ignored signal", kind);
        check(waitpid(sender, 0, 0) == sender, "sender", kind);

        /* Default action, and a stop in between, for a process that waits. */
        for (int stop = 0; stop < 2; stop++) {
            int status = 0;
            pid = fork();
            if (pid == 0) {
                wait_for(kind, sleeper(5000));
                _exit(1);
            }
            usleep(150000);
            if (stop) {
                kill(pid, SIGSTOP);
                usleep(100000);
                kill(pid, SIGCONT);
                usleep(100000);
                check(waitpid(pid, &status, WNOHANG) == 0, "still waiting after SIGCONT", kind);
            }
            kill(pid, SIGTERM);
            check(waitpid(pid, &status, 0) == pid && WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM,
                  "SIGTERM ends a waiting process", kind);
        }
    }
    if (!failures) puts("linux_wait_signal: PASS");
    return failures != 0;
}
