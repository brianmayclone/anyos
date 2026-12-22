/* Foreground process group of the anyOS terminal. Interactive shells compare
 * it with their own group and stop with SIGTTIN when the two differ.
 *   lxe run /tmp/linux_foreground
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_foreground: FAILED %s (errno %d)\n", what, errno);
    }
}

int main(void) {
    signal(SIGTTOU, SIG_IGN);
    pid_t own = getpgrp();
    check(tcgetpgrp(0) == own, "own group at start");
    int go[2];
    check(pipe(go) == 0, "pipe");
    pid_t child = fork();
    if (child == 0) {
        char c;
        close(go[1]);
        if (read(go[0], &c, 1) != 1) _exit(2);
        _exit(tcgetpgrp(0) == getpid() && getpgrp() == getpid() ? 0 : 1);
    }
    check(child > 0 && setpgid(child, child) == 0, "setpgid");
    check(tcsetpgrp(0, child) == 0, "hand over the terminal");
    check(tcgetpgrp(0) == child, "child in the foreground");
    check(write(go[1], "x", 1) == 1, "write");
    int status = 0;
    check(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 0,
          "child sees its group");
    check(tcsetpgrp(0, own) == 0 && tcgetpgrp(0) == own, "take the terminal back");
    errno = 0;
    check(tcsetpgrp(0, 999999) == -1 && errno == ESRCH, "unknown group");
    if (!failures) puts("linux_foreground: PASS");
    return failures != 0;
}
