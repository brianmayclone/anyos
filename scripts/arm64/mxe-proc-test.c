/* Static AArch64 Linux guest probe. Build with cc -static -O2 mxe-proc-test.c -o mxe-proc-test.
 * Exit 42 on success. Run under LXE to exercise the Linux calls used by MXE.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/epoll.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(expr) do { \
    errno = 0; \
    if (!(expr)) { \
        printf("FAIL %s:%d %s errno=%d\n", __func__, __LINE__, #expr, errno); \
        goto out; \
    } \
} while (0)

static int fifo_test(void) {
    char dir[] = "/tmp/mxe-proc-XXXXXX";
    int parent = -1, fd = -1, created = 0, named = 0, ok = 0;
    struct stat st;
    char byte;
    CHECK(mkdtemp(dir) != NULL);
    created = 1;
    parent = open(dir, O_RDONLY | O_DIRECTORY);
    CHECK(parent >= 0);
    CHECK(syscall(SYS_mknodat, parent, "fifo", S_IFIFO | 0600, 0) == 0);
    named = 1;
    CHECK(fstatat(parent, "fifo", &st, 0) == 0 && S_ISFIFO(st.st_mode));
    CHECK(syscall(SYS_mknodat, parent, "fifo", S_IFIFO | 0600, 0) == -1 && errno == EEXIST);
    fd = openat(parent, "fifo", O_RDWR | O_NONBLOCK);
    CHECK(fd >= 0);
    CHECK(unlinkat(parent, "fifo", 0) == 0);
    named = 0;
    CHECK(write(fd, "F", 1) == 1);
    CHECK(read(fd, &byte, 1) == 1 && byte == 'F');
    ok = 1;
out:
    if (fd >= 0) close(fd);
    if (named) unlinkat(parent, "fifo", 0);
    if (parent >= 0) close(parent);
    if (created && rmdir(dir) != 0) {
        printf("FAIL rmdir errno=%d\n", errno);
        ok = 0;
    }
    if (ok) puts("PASS mknodat FIFO and I/O after unlink");
    return ok;
}

static int pidfd_test(void) {
    int gate[2] = {-1, -1}, fd = -1, queue = -1, status, ok = 0;
    pid_t child = -1;
    struct epoll_event event = {.events = EPOLLIN, .data.u64 = 123};
    struct epoll_event ready;
    CHECK(syscall(SYS_pidfd_open, 0, 0) == -1 && errno == EINVAL);
    CHECK(pipe(gate) == 0);
    child = fork();
    CHECK(child >= 0);
    if (child == 0) {
        char byte;
        close(gate[1]);
        _exit(read(gate[0], &byte, 1) == 1 && byte == 'X' ? 42 : 1);
    }
    close(gate[0]);
    gate[0] = -1;
    CHECK(syscall(SYS_pidfd_open, child, 0x80000000u) == -1 && errno == EINVAL);
    fd = syscall(SYS_pidfd_open, child, 0);
    CHECK(fd >= 0);
    CHECK(fcntl(fd, F_GETFD) == FD_CLOEXEC);
    struct pollfd watch = {.fd = fd, .events = POLLIN};
    CHECK(poll(&watch, 1, 0) == 0 && watch.revents == 0);
    /* MXE's EVFILT_PROC uses epoll, so watch the same descriptor both ways. */
    queue = epoll_create1(EPOLL_CLOEXEC);
    CHECK(queue >= 0);
    CHECK(epoll_ctl(queue, EPOLL_CTL_ADD, fd, &event) == 0);
    CHECK(epoll_wait(queue, &ready, 1, 0) == 0);
    CHECK(write(gate[1], "X", 1) == 1);
    CHECK(epoll_wait(queue, &ready, 1, 5000) == 1);
    CHECK((ready.events & EPOLLIN) && ready.data.u64 == 123);
    CHECK(poll(&watch, 1, 0) == 1 && (watch.revents & POLLIN));
    CHECK(waitpid(child, &status, 0) == child);
    child = -1;
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 42);
    CHECK(poll(&watch, 1, 0) == 1);
    CHECK((watch.revents & (POLLIN | POLLHUP)) == (POLLIN | POLLHUP));
    CHECK(epoll_ctl(queue, EPOLL_CTL_DEL, fd, NULL) == 0);
    ok = 1;
out:
    if (gate[0] >= 0) close(gate[0]);
    if (gate[1] >= 0) close(gate[1]);
    if (child > 0) waitpid(child, NULL, 0);
    if (queue >= 0) close(queue);
    if (fd >= 0) close(fd);
    if (ok) puts("PASS pidfd_open poll/epoll before and after child exit");
    return ok;
}

int main(void) {
    setbuf(stdout, NULL);
    int fifo = fifo_test();
    int pidfd = pidfd_test();
    return fifo && pidfd ? 42 : 1;
}
