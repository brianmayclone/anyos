// SPDX-License-Identifier: MIT
// A service goes on after the command that started it has ended, as a database
// server does. One command starts it, the next ones find it and end it.
// Run: lxe run /opt/linux_service start, then check, then stop, or after a
// restart of the computer "ended". cc -O2 -static linux_service.c -o linux_service
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define FOLDER "/var/tmp/"
#define CHECK(x) do { if (!(x)) { printf("linux_service: FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)

static volatile sig_atomic_t stop;
static void on_term(int sig) { (void)sig; stop = 1; }
static void rest(long ms) { nanosleep(&(struct timespec){ms / 1000, ms % 1000 * 1000000}, 0); }

static long number(const char *path)
{
    long n = 0;
    FILE *f = fopen(path, "r");
    if (f) { if (fscanf(f, "%ld", &n) != 1) n = 0; fclose(f); }
    return n;
}

static void put(const char *path, long n)
{
    FILE *f = fopen(path, "w");
    if (f) { fprintf(f, "%ld\n", n); fclose(f); }
}

static int serve(void)
{
    signal(SIGTERM, on_term);
    // A helper of its own, as most services have some.
    pid_t helper = fork();
    if (!helper) for (;;) pause();
    put(FOLDER "service.pid", getpid());
    for (long beat = 1; !stop; beat++) { put(FOLDER "service.beat", beat); rest(100); }
    // Closing takes a moment. Switching off has to wait for it.
    rest(700);
    kill(helper, SIGKILL);
    waitpid(helper, 0, 0);
    put(FOLDER "service.end", 1);
    return 0;
}

int main(int argc, char **argv)
{
    const char *what = argc > 1 ? argv[1] : "";
    long pid = number(FOLDER "service.pid");
    if (!strcmp(what, "start")) {
        unlink(FOLDER "service.pid"); unlink(FOLDER "service.end"); unlink(FOLDER "service.beat");
        pid_t first = fork();
        CHECK(first >= 0);
        if (!first) {
            // The command may end before a new process leaves the terminal.
            if (fork()) _exit(0);
            rest(30);
            setsid();
            int null = open("/dev/null", O_RDWR);
            for (int fd = 0; fd < 3; fd++) dup2(null, fd);
            _exit(serve());
        }
        CHECK(waitpid(first, 0, 0) == first);
    } else if (!strcmp(what, "check") || !strcmp(what, "stop")) {
        // It may still be starting.
        for (int i = 0; i < 100 && !number(FOLDER "service.beat"); i++) rest(50);
        pid = number(FOLDER "service.pid");
        CHECK(pid > 0 && !kill(pid, 0));
        long before = number(FOLDER "service.beat");
        rest(1000);
        CHECK(number(FOLDER "service.beat") > before && getsid(pid) != getsid(0));
        if (!strcmp(what, "stop")) {
            CHECK(!kill(pid, SIGTERM));
            // Nobody waits for it, and still it does not stay as a zombie.
            for (int i = 0; i < 100 && !kill(pid, 0); i++) rest(100);
            CHECK(kill(pid, 0) == -1 && errno == ESRCH && number(FOLDER "service.end") == 1);
        }
    } else if (!strcmp(what, "ended")) {
        CHECK(number(FOLDER "service.end") == 1);
    } else {
        return 2;
    }
    printf("linux_service: PASS %s\n", what);
    return 0;
}
