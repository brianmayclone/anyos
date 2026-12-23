/* Ctrl+C, Ctrl+\ and Ctrl+Z typed at a terminal reach the foreground group.
 * The terminal here is one with a Linux master (/dev/ptmx).
 *   lxe run /tmp/linux_terminal_keys
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>

static int failures, master;
static char output[4096];
static volatile sig_atomic_t caught;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_terminal_keys: FAILED %s (errno %d)\n", what, errno);
    }
}

static void note(int sig) { caught = sig; }

/* Collects what the terminal shows until `text` appears. */
static int shows(const char *text) {
    struct pollfd p = { .fd = master, .events = POLLIN };
    size_t used = strlen(output);
    while (!strstr(output, text)) {
        if (used + 1 >= sizeof output || poll(&p, 1, 5000) <= 0) return 0;
        ssize_t n = read(master, output + used, sizeof output - 1 - used);
        if (n <= 0) return 0;
        output[used += n] = 0;
    }
    return 1;
}

/* Starts a session on a new terminal; `what` picks the program in it. */
static pid_t start(int what) {
    output[0] = 0;
    master = posix_openpt(O_RDWR | O_NOCTTY);
    check(master >= 0 && !grantpt(master) && !unlockpt(master), "terminal");
    pid_t child = fork();
    if (child) return child;
    setsid();
    int fd = open(ptsname(master), O_RDWR);
    ioctl(fd, TIOCSCTTY, 0);
    tcsetpgrp(fd, getpid());
    close(master);
    char buf[16];
    if (what == 0) {            /* waits without looking at the terminal */
        write(fd, "ready", 5);
        for (;;) pause();
    } else if (what == 1) {     /* waits for a line, which the signal drops */
        struct sigaction act = { .sa_handler = note };
        sigaction(SIGINT, &act, NULL);
        write(fd, "ready", 5);
        ssize_t n = read(fd, buf, sizeof buf);
        if (n != -1 || errno != EINTR || caught != SIGINT) _exit(1);
        write(fd, "again", 5);
        n = read(fd, buf, sizeof buf);
        _exit(n == 2 && !memcmp(buf, "y\n", 2) ? 0 : 2);
    } else if (what == 4) {     /* the read goes on after the signal */
        signal(SIGINT, note);
        write(fd, "ready", 5);
        ssize_t n = read(fd, buf, sizeof buf);
        _exit(n == 2 && !memcmp(buf, "y\n", 2) && caught == SIGINT ? 0 : 1);
    } else if (what == 2) {     /* reads the keys itself */
        struct termios t;
        tcgetattr(fd, &t);
        cfmakeraw(&t);
        tcsetattr(fd, TCSANOW, &t);
        write(fd, "ready", 5);
        _exit(read(fd, buf, sizeof buf) == 1 && buf[0] == 3 ? 0 : 1);
    }
    /* a shell: its program is in the foreground, the shell is not */
    signal(SIGTTOU, SIG_IGN);
    pid_t job = fork();
    if (job == 0) {
        setpgid(0, 0);
        tcsetpgrp(fd, getpid());
        write(fd, "ready", 5);
        for (;;) pause();
    }
    int status;
    if (what == 5) {            /* Ctrl+Z, then fg */
        if (waitpid(job, &status, WUNTRACED) != job || !WIFSTOPPED(status) || WSTOPSIG(status) != SIGTSTP) _exit(3);
        write(fd, "stopped", 7);
        kill(-job, SIGCONT);
        if (waitpid(job, &status, WCONTINUED) != job || !WIFCONTINUED(status)) _exit(4);
        write(fd, "again", 5);
    }
    if (waitpid(job, &status, 0) != job || !WIFSIGNALED(status) || WTERMSIG(status) != SIGINT) _exit(1);
    _exit(0);
}

static void end(pid_t child, int expected, const char *what) {
    int status = -1;
    for (int i = 0; i < 500 && waitpid(child, &status, WNOHANG) == 0; i++) usleep(10000);
    check(status == expected, what);
    if (status == -1) { kill(child, SIGKILL); waitpid(child, &status, 0); }
    close(master);
}

int main(void) {
    pid_t child = start(0);
    check(shows("ready"), "start");
    write(master, "\x03", 1);
    check(shows("^C"), "echo");
    end(child, SIGINT, "Ctrl+C ends the program");

    child = start(0);
    check(shows("ready"), "start");
    write(master, "\x1c", 1);
    int status = 0;
    check(waitpid(child, &status, 0) == child && WIFSIGNALED(status) && WTERMSIG(status) == SIGQUIT, "Ctrl+\\");
    close(master);

    child = start(1);
    check(shows("ready"), "start");
    write(master, "x\x03", 2);
    check(shows("again"), "a waiting read ends");
    write(master, "y\n", 2);
    end(child, 0, "typed text is dropped");

    child = start(4);
    check(shows("ready"), "start");
    write(master, "\x03", 1);
    check(shows("^C"), "echo");
    usleep(200000);
    write(master, "y\n", 2);
    end(child, 0, "a read with SA_RESTART goes on");

    child = start(2);
    check(shows("ready"), "start");
    write(master, "\x03", 1);
    end(child, 0, "raw keys arrive unchanged");

    child = start(3);
    check(shows("ready"), "start");
    write(master, "\x03", 1);
    end(child, 0, "only the foreground group");

    child = start(5);
    check(shows("ready"), "start");
    write(master, "\x1a", 1);
    check(shows("stopped"), "Ctrl+Z stops the foreground group");
    check(shows("again"), "SIGCONT");
    write(master, "\x03", 1);
    end(child, 0, "Ctrl+C after Ctrl+Z");

    child = start(0);           /* nobody could continue it */
    check(shows("ready"), "start");
    write(master, "\x1a", 1);
    check(shows("^Z"), "echo of Ctrl+Z");
    usleep(100000);
    check(waitpid(child, &status, WNOHANG | WUNTRACED) == 0, "Ctrl+Z without a shell");
    write(master, "\x03", 1);
    end(child, SIGINT, "Ctrl+C without a shell");

    if (!failures) puts("linux_terminal_keys: PASS");
    return failures != 0;
}
