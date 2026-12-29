// SPDX-License-Identifier: MIT
// Calls that the C library and programs of Debian 13 use first. Passes on Linux.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

enum { epoll_pwait2_nr = 441, fchmodat2_nr = 452 };
static int failed;
#define check(ok) do { errno = 0; if (!(ok)) failed = 1, printf("linux_newer_calls: FAILED line %d: %s (errno %d)\n", __LINE__, #ok, errno); } while (0)
#define fails(call, code) check((call) == -1 && errno == (code))

static mode_t mode_of(const char *path) {
    struct stat st;
    return lstat(path, &st) ? 0 : st.st_mode & 07777;
}

static long chmod_at(int dir, const char *path, mode_t mode, int flags) {
    return syscall(fchmodat2_nr, dir, path, mode, flags);
}

static void modes(void) {
    char dir[] = "/tmp/newer-XXXXXX";
    check(mkdtemp(dir) && !chdir(dir));
    int at = open(".", O_RDONLY | O_DIRECTORY), file = open("file", O_CREAT | O_RDWR, 0600);
    check(at >= 0 && file >= 0 && !symlink("file", "link") && !mkdir("sub", 0700));
    check(!chmod_at(at, "file", 0640, 0) && mode_of("file") == 0640);
    check(!chmod_at(AT_FDCWD, "file", 0600, AT_SYMLINK_NOFOLLOW) && mode_of("file") == 0600);
    check(!chmod_at(at, "link", 0644, 0) && mode_of("file") == 0644);
    fails(chmod_at(at, "link", 0600, AT_SYMLINK_NOFOLLOW), EOPNOTSUPP);
    check(mode_of("file") == 0644);
    check(!chmod_at(at, "sub", 0750, AT_SYMLINK_NOFOLLOW) && mode_of("sub") == 0750);
    check(!chmod_at(file, "", 0604, AT_EMPTY_PATH) && mode_of("file") == 0604);
    int path = open("file", O_PATH);
    check(!chmod_at(path, "", 0600, AT_EMPTY_PATH) && mode_of("file") == 0600);
    fails(chmod_at(at, "", 0600, 0), ENOENT);
    fails(chmod_at(at, "none", 0600, AT_SYMLINK_NOFOLLOW), ENOENT);
    fails(chmod_at(at, "file", 0600, 1), EINVAL);
    fails(chmod_at(99, "file", 0600, 0), EBADF);
    fails(chmod_at(99, "", 0600, AT_EMPTY_PATH), EBADF);
    fails(chmod_at(at, (char *)8, 0600, 0), EFAULT);
    // What the C library makes of it
    check(!fchmodat(at, "file", 0640, AT_SYMLINK_NOFOLLOW) && mode_of("file") == 0640);
    unlink("file"), unlink("link"), rmdir("sub"), rmdir(dir);
    close(at), close(file), close(path);
}

static volatile int signals;
static void on_signal(int number) { signals += number == SIGUSR1; }

static void events(void) {
    int queue = epoll_create1(0), ends[2];
    struct epoll_event e = {.events = EPOLLIN, .data.u32 = 7}, got[2];
    check(!pipe(ends) && !epoll_ctl(queue, EPOLL_CTL_ADD, ends[0], &e));
    const struct timespec none = {0}, some = {0, 30000000}, bad = {0, 1000000000}, before = {-1, 0};
    struct timespec start, end;
    check(syscall(epoll_pwait2_nr, queue, got, 2, &none, NULL, 0) == 0);
    clock_gettime(CLOCK_MONOTONIC, &start);
    check(syscall(epoll_pwait2_nr, queue, got, 2, &some, NULL, 0) == 0);
    clock_gettime(CLOCK_MONOTONIC, &end);
    check((end.tv_sec - start.tv_sec) * 1000000000L + end.tv_nsec - start.tv_nsec >= 30000000);
    check(some.tv_nsec == 30000000); // no rest is written back
    check(write(ends[1], "x", 1) == 1);
    check(syscall(epoll_pwait2_nr, queue, got, 2, NULL, NULL, 0) == 1 && got[0].data.u32 == 7);
    fails(syscall(epoll_pwait2_nr, queue, got, 2, &bad, NULL, 0), EINVAL);
    fails(syscall(epoll_pwait2_nr, queue, got, 2, &before, NULL, 0), EINVAL);
    fails(syscall(epoll_pwait2_nr, queue, got, 0, &none, NULL, 0), EINVAL);
    fails(syscall(epoll_pwait2_nr, queue, got, 2, (void *)8, NULL, 0), EFAULT);
    fails(syscall(epoll_pwait2_nr, 99, got, 2, &none, NULL, 0), EBADF);
    // The mask counts only while it waits.
    char c;
    sigset_t blocked, open;
    signal(SIGUSR1, on_signal);
    sigemptyset(&open), sigemptyset(&blocked), sigaddset(&blocked, SIGUSR1);
    check(read(ends[0], &c, 1) == 1 && !sigprocmask(SIG_BLOCK, &blocked, NULL) && !raise(SIGUSR1) && !signals);
    fails(syscall(epoll_pwait2_nr, queue, got, 2, NULL, &open, 8), EINTR);
    check(signals == 1 && !sigprocmask(SIG_BLOCK, NULL, &open) && sigismember(&open, SIGUSR1));
}

int main(void) {
    setbuf(stdout, NULL);
    modes();
    events();
    puts(failed ? "linux_newer_calls: FAIL" : "linux_newer_calls: PASS");
    return failed;
}
