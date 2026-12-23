// SPDX-License-Identifier: MIT
// POSIX record locks, O_APPEND through F_SETFL, FIOCLEX and SIGCHLD.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef F_OFD_SETLK
#define F_OFD_SETLK 37
#endif

static int failed;
static void check(int ok, const char *what) {
    if (!ok) { printf("linux_record_lock: FAIL %s (errno %d)\n", what, errno); failed = 1; }
}
static int lock(int fd, int cmd, int type, off_t start, off_t len) {
    struct flock l = {.l_type = type, .l_whence = SEEK_SET, .l_start = start, .l_len = len};
    return fcntl(fd, cmd, &l);
}
// Can another process lock this range? 1: yes, 0: no.
static int other(const char *path, int type, off_t start, off_t len) {
    int status;
    pid_t child = fork();
    if (!child) {
        int fd = open(path, O_RDWR);
        if (!lock(fd, F_SETLK, type, start, len)) _exit(1);
        _exit(errno == EAGAIN || errno == EACCES ? 0 : 2);
    }
    waitpid(child, &status, 0);
    return WEXITSTATUS(status);
}
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}
static volatile int signals;
static void on_signal(int sig) { (void)sig; signals++; }

static void ranges(const char *path) {
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644), status, up[2];
    check(fd >= 0 && write(fd, "0123456789", 10) == 10, "file");
    check(!lock(fd, F_SETLK, F_WRLCK, 10, 10), "write lock");
    check(other(path, F_WRLCK, 15, 1) == 0, "a second writer is refused");
    check(other(path, F_RDLCK, 0, 0) == 0, "a reader is refused");
    check(other(path, F_WRLCK, 20, 5) == 1, "a free range");
    check(!lock(fd, F_SETLK, F_RDLCK, 10, 10) && other(path, F_RDLCK, 10, 10) == 1, "shared readers");
    check(other(path, F_WRLCK, 10, 10) == 0, "a writer beside a reader");
    check(!lock(fd, F_SETLK, F_UNLCK, 12, 2) && other(path, F_WRLCK, 12, 2) == 1
          && other(path, F_WRLCK, 14, 1) == 0, "unlock in the middle");

    // The holder and its range, seen from a child. A fork does not inherit locks.
    pid_t parent = getpid(), child = fork();
    if (!child) {
        struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 14};
        int ok = !fcntl(fd, F_GETLK, &l) && l.l_type == F_RDLCK && l.l_pid == parent
            && l.l_start == 14 && l.l_len == 6;
        ok &= lock(fd, F_SETLK, F_WRLCK, 14, 1) == -1;
        close(fd); // must not release the locks of the parent
        _exit(!ok);
    }
    waitpid(child, &status, 0);
    check(!status, "F_GETLK and fork");
    check(other(path, F_WRLCK, 14, 1) == 0, "a child does not release the lock");
    struct flock own = {.l_type = F_WRLCK, .l_whence = SEEK_SET};
    check(!fcntl(fd, F_GETLK, &own) && own.l_type == F_UNLCK, "own locks do not conflict");

    // A second descriptor of the same process shares the locks. Closing it drops them all.
    int second = open(path, O_RDWR);
    check(!lock(second, F_SETLK, F_WRLCK, 14, 6) && other(path, F_RDLCK, 14, 1) == 0, "convert by a second descriptor");
    struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET};
    check(fcntl(second, F_OFD_SETLK, &l) == -1 && errno == EAGAIN, "process and description locks conflict");
    close(second);
    check(other(path, F_WRLCK, 0, 0) == 1, "closing any descriptor releases the locks");
    check(!lock(fd, F_SETLK, F_WRLCK, 0, 0) && dup2(1, open(path, O_RDWR)) >= 0
          && other(path, F_WRLCK, 0, 0) == 1, "dup2 over a descriptor releases the locks");

    // Wait for a process that ends without unlocking.
    check(!pipe(up), "pipe");
    if (!(child = fork())) {
        char c = !!lock(open(path, O_RDWR), F_SETLK, F_WRLCK, 0, 0);
        write(up[1], &c, 1);
        usleep(300000);
        _exit(0);
    }
    char c = 1;
    read(up[0], &c, 1);
    double start = now();
    check(!c && !lock(fd, F_SETLKW, F_WRLCK, 0, 0) && now() - start > 0.15, "F_SETLKW waits for the end of a process");
    waitpid(child, &status, 0);
    if (!(child = fork())) {
        struct sigaction sa = {.sa_handler = on_signal};
        sigaction(SIGALRM, &sa, 0);
        alarm(1);
        _exit(!(lock(open(path, O_RDWR), F_SETLKW, F_WRLCK, 0, 0) == -1 && errno == EINTR));
    }
    waitpid(child, &status, 0);
    check(!status, "a signal ends F_SETLKW");
    int reader = open(path, O_RDONLY);
    check(lock(reader, F_SETLK, F_WRLCK, 0, 1) == -1 && errno == EBADF, "write lock on a read-only descriptor");
    check(lock(fd, F_SETLK, 7, 0, 1) == -1 && errno == EINVAL, "unknown type");
    check(fcntl(fd, F_SETLK, (void *)8) == -1 && errno == EFAULT, "bad pointer");
    check(fcntl(999, F_SETLK, &l) == -1 && errno == EBADF, "bad descriptor");
    close(reader);
    close(fd);
    unlink(path);
}

static void counter(const char *path) {
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644), value = 0;
    write(fd, &value, sizeof value);
    for (int i = 0; i < 4; i++)
        if (!fork()) {
            int f = open(path, O_RDWR), v;
            for (int n = 0; n < 200; n++) {
                if (lock(f, F_SETLKW, F_WRLCK, 0, 0)) _exit(1);
                pread(f, &v, sizeof v, 0);
                v++;
                pwrite(f, &v, sizeof v, 0);
                lock(f, F_SETLK, F_UNLCK, 0, 0);
            }
            _exit(0);
        }
    for (int i = 0, status; i < 4; i++) check(wait(&status) > 0 && !status, "writer");
    pread(fd, &value, sizeof value, 0);
    printf("linux_record_lock: counter %d of 800\n", value);
    check(value == 800, "processes that count under a lock");
    close(fd);
    unlink(path);
}

static void append(const char *path) {
    char text[16] = {0};
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644);
    write(fd, "abc", 3);
    check(!fcntl(fd, F_SETFL, O_APPEND) && fcntl(fd, F_GETFL) & O_APPEND, "set O_APPEND");
    lseek(fd, 0, SEEK_SET);
    write(fd, "def", 3);
    check(!fcntl(fd, F_SETFL, 0) && !(fcntl(fd, F_GETFL) & O_APPEND), "clear O_APPEND");
    lseek(fd, 0, SEEK_SET);
    write(fd, "X", 1);
    check(pread(fd, text, 15, 0) == 6 && !strcmp(text, "Xbcdef"), "writes with and without O_APPEND");
    check(!ioctl(fd, FIOCLEX) && fcntl(fd, F_GETFD) == FD_CLOEXEC, "FIOCLEX");
    check(!ioctl(fd, FIONCLEX) && fcntl(fd, F_GETFD) == 0, "FIONCLEX");
    close(fd);
    unlink(path);
}

static void child_signal(void) {
    struct sigaction sa = {.sa_handler = on_signal}, old;
    sigset_t set, before, pending;
    int status;
    sigemptyset(&set);
    sigaddset(&set, SIGCHLD);
    sigaction(SIGCHLD, &sa, &old);
    signals = 0;
    pid_t child = fork();
    if (!child) _exit(3);
    while (waitpid(child, &status, 0) == -1 && errno == EINTR) {}
    check(signals == 1 && WEXITSTATUS(status) == 3, "SIGCHLD of a child that was waited for");
    sigprocmask(SIG_BLOCK, &set, &before);
    signals = 0;
    if (!(child = fork())) _exit(0);
    waitpid(child, &status, 0);
    sigpending(&pending);
    check(sigismember(&pending, SIGCHLD) && !signals, "blocked SIGCHLD stays pending");
    sigprocmask(SIG_SETMASK, &before, 0);
    check(signals == 1, "SIGCHLD after unblocking");
    sigaction(SIGCHLD, &old, 0);
}

int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    ranges("/var/tmp/record_lock");
    ranges("/tmp/record_lock");
    counter("/var/tmp/record_lock");
    append("/var/tmp/record_lock");
    append("/tmp/record_lock");
    child_signal();
    puts(failed ? "linux_record_lock: FAIL" : "linux_record_lock: PASS");
    return failed;
}
