// SPDX-License-Identifier: MIT
// Compare pidfd readiness on Linux and LXE. A pipe holds the child until armed.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <sys/epoll.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define check(test) do { if (!(test)) { \
    printf("linux_pidfd_open: FAIL line %d: %s\n", __LINE__, #test); \
    return 1; \
} } while (0)

static int pid_open(pid_t pid, unsigned flags) {
    return syscall(SYS_pidfd_open, pid, flags);
}

static int readiness(int fd, int ep, const char *phase, int expected, int timeout) {
    struct epoll_event event = {0};
    struct pollfd p = {.fd = fd, .events = POLLIN | POLLOUT};
    int ne = epoll_wait(ep, &event, 1, timeout);
    int np = poll(&p, 1, 0);
    printf("%s poll=%d/%#x epoll=%d/%#x\n", phase, np, (unsigned)p.revents,
           ne, event.events);
    check(ne == !!expected && np == !!expected);
    check(p.revents == expected && event.events == (unsigned)expected);
    check(!ne || event.data.u64 == 0x12345678);
    return 0;
}

static int gate_worker[2];

static void *worker(void *arg) {
    pid_t tid = syscall(SYS_gettid);
    if (write(*(int *)arg, &tid, sizeof(tid)) != sizeof(tid)) return (void *)1;
    char c;
    return read(gate_worker[0], &c, 1) == 1 ? NULL : (void *)1;
}

static int check_worker(void) {
    pthread_t t;
    check(pipe(gate_worker) == 0);
    int ids[2];
    check(pipe(ids) == 0);
    check(pthread_create(&t, NULL, worker, &ids[1]) == 0);
    struct pollfd ready = {.fd = ids[0], .events = POLLIN};
    check(poll(&ready, 1, 5000) == 1 && ready.revents == POLLIN);
    pid_t tid;
    check(read(ids[0], &tid, sizeof(tid)) == sizeof(tid));
    check(close(ids[0]) == 0 && close(ids[1]) == 0);
    check(tid > 0);
    check(pid_open(tid, 0) == -1 && errno == ENOENT);
    int fd = pid_open(tid, O_EXCL); // PIDFD_THREAD
    check(fd >= 0);
    int flags = fcntl(fd, F_GETFL);
    check(flags >= 0 && (flags & O_EXCL));
    struct pollfd p = {.fd = fd, .events = POLLIN | POLLRDNORM};
    check(poll(&p, 1, 0) == 0);
    check(write(gate_worker[1], "x", 1) == 1);
    void *result;
    check(pthread_join(t, &result) == 0 && !result);
    check(poll(&p, 1, 5000) == 1);
    check(p.revents == (POLLIN | POLLRDNORM | POLLHUP));
    check(close(fd) == 0 && close(gate_worker[0]) == 0 && close(gate_worker[1]) == 0);
    puts("thread pidfd: PASS");
    return 0;
}

int main(void) {
    check(pid_open(0, 0) == -1 && errno == EINVAL);
    check(pid_open(-1, 0) == -1 && errno == EINVAL);
    check(pid_open(getpid(), 0x80000000u) == -1 && errno == EINVAL);
    check(pid_open(INT_MAX, 0) == -1 && errno == ESRCH);

    int self = pid_open(getpid(), O_NONBLOCK);
    check(self >= 0);
    int flags = fcntl(self, F_GETFL);
    check(flags >= 0 && (flags & O_NONBLOCK));
    check(check_worker() == 0);
    struct pollfd owner = {.fd = self, .events = POLLIN};
    check(poll(&owner, 1, 0) == 0);
    check(close(self) == 0);

    int gate[2];
    check(pipe(gate) == 0);
    pid_t pid = fork();
    check(pid >= 0);
    if (!pid) {
        char byte;
        close(gate[1]);
        _exit(read(gate[0], &byte, 1) == 0 ? 37 : 1);
    }
    close(gate[0]);
    int original = pid_open(pid, 0);
    check(original >= 0 && fcntl(original, F_GETFD) == FD_CLOEXEC);
    int fd = dup(original);
    check(fd >= 0 && fcntl(fd, F_GETFD) == 0);
    check(close(original) == 0);
    int ep = epoll_create1(0);
    check(ep >= 0);
    struct epoll_event watch = {.events = EPOLLIN | EPOLLOUT, .data.u64 = 0x12345678};
    check(epoll_ctl(ep, EPOLL_CTL_ADD, fd, &watch) == 0);
    check(readiness(fd, ep, "live", 0, 0) == 0);
    check(close(gate[1]) == 0);
    check(readiness(fd, ep, "exited", POLLIN, 5000) == 0);
    int zombie = pid_open(pid, 0);
    check(zombie >= 0);
    struct pollfd pending = {.fd = zombie, .events = POLLIN};
    check(poll(&pending, 1, 0) == 1 && pending.revents == POLLIN);
    check(close(zombie) == 0);
    int status;
    check(waitpid(pid, &status, 0) == pid);
    check(WIFEXITED(status) && WEXITSTATUS(status) == 37);
    check(readiness(fd, ep, "reaped", POLLIN | POLLHUP, 0) == 0);
    check(pid_open(pid, 0) == -1 && errno == ESRCH);
    check(close(ep) == 0 && close(fd) == 0);
    puts("linux_pidfd_open: PASS");
    return 0;
}
