/* Standard streams of a Linux program started with SYS_SPAWN_STREAMS.
 *
 * In the anyOS terminal every pipeline stage is started that way:
 *   echo one two | lxe run /tmp/linux_streams | cat
 * expects "linux_streams: ok". The order matters: a child and a thread end while the
 * program still writes. An echo of the input must not appear.
 * Without a pipeline the program expects a terminal:
 *   lxe run /tmp/linux_streams tty
 * A thread that waits for input must not outlive its process. After
 *   sleep 9 | lxe run /tmp/linux_streams leave | cat
 *   lxe run /tmp/linux_streams leave
 * "ps" lists no thread "input_waiter", also while the sleep goes on.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <sys/prctl.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_streams: FAILED %s (errno %d)\n", what, errno);
    }
}

static void streams(int terminal) {
    for (int fd = 0; fd < 3; fd++) {
        struct stat st;
        struct termios t;
        check(isatty(fd) == terminal, "isatty");
        check((tcgetattr(fd, &t) == 0) == terminal, "tcgetattr");
        check(fstat(fd, &st) == 0, "fstat");
        struct statx sx;
        check(statx(fd, "", AT_EMPTY_PATH, STATX_TYPE, &sx) == 0, "statx");
        check(terminal ? S_ISCHR(sx.stx_mode) : S_ISFIFO(sx.stx_mode), "statx type");
        check(terminal ? S_ISCHR(st.st_mode) : S_ISFIFO(st.st_mode), "file type");
    }
}

static void *worker(void *arg) {
    return arg;
}

/* A thread that ends must not end the streams of its process. */
static void thread(void) {
    pthread_t t;
    check(pthread_create(&t, NULL, worker, NULL) == 0, "pthread_create");
    check(pthread_join(t, NULL) == 0, "pthread_join");
    struct timespec pause = { 0, 50000000 };
    nanosleep(&pause, NULL);
}

/* Git finds out that way whether its output is still open. */
static void closed(void) {
    struct stat st;
    struct statx sx;
    int copy = dup(0);
    close(0);
    check(fstat(0, &st) == -1 && errno == EBADF, "fstat of closed input");
    check(statx(0, "", AT_EMPTY_PATH, STATX_TYPE, &sx) == -1 && errno == EBADF, "statx of closed input");
    check(dup(copy) == 0, "dup takes the free place");
    close(copy);
}

static void *input_waiter(void *arg) {
    char c;
    prctl(PR_SET_NAME, "input_waiter");
    while (read(0, &c, 1) > 0) {}
    return arg;
}

static int leave(void) {
    pthread_t t;
    struct timespec pause = { 0, 200000000 };
    check(pthread_create(&t, NULL, input_waiter, NULL) == 0, "pthread_create");
    nanosleep(&pause, NULL);
    printf("linux_streams: %s\n", failures ? "failed" : "left");
    fflush(stdout);
    _exit(failures != 0);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "leave")) return leave();
    int terminal = argc > 1 && !strcmp(argv[1], "tty");
    closed();
    streams(terminal);
    thread();
    if (argc > 1 && !strcmp(argv[1], "child")) {
        /* The input arrives unchanged and ends. */
        char buf[256];
        size_t len = 0;
        ssize_t n;
        struct pollfd p = { .fd = 0, .events = POLLIN };
        do {
            check(poll(&p, 1, 5000) == 1, "poll");
            n = read(0, buf + len, sizeof buf - 1 - len);
            if (n > 0) len += n;
        } while (n > 0 && len < sizeof buf - 1);
        buf[len] = 0;
        check(n == 0, "end of input");
        check(!strcmp(buf, "one two\n"), "input");
    } else if (!terminal) {
        pid_t pid = fork();
        if (pid == 0) {
            streams(0);
            fflush(stdout);
            if (failures) _exit(1);
            execl("/proc/self/exe", argv[0], "child", (char *)0);
            _exit(2);
        }
        int status = 0;
        check(pid > 0 && waitpid(pid, &status, 0) == pid, "waitpid");
        check(WIFEXITED(status) && WEXITSTATUS(status) == 0, "child");
    }
    if (failures == 0 && (argc < 2 || terminal)) printf("linux_streams: ok\n");
    fflush(stdout);
    return failures != 0;
}
