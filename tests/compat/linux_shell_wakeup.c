// SPDX-License-Identifier: MIT
// Check shell output, EOF and child notification independently of Electron.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/signalfd.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CHECK(test)                                                                                \
    do {                                                                                           \
        if (!(test)) {                                                                             \
            fprintf(stderr, "shell wakeup failed at %d errno=%d\n", __LINE__, errno);              \
            return 1;                                                                              \
        }                                                                                          \
    } while (0)

static long ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}

static int notify[2];

static void on_child(int signo) {
    int saved = errno;
    unsigned char byte = signo;
    ssize_t ignored = write(notify[1], &byte, 1);
    (void)ignored;
    errno = saved;
}

static int probe(int use_handler) {
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGCHLD);
    CHECK(sigprocmask(SIG_BLOCK, &mask, NULL) == 0);
    int sig = signalfd(-1, &mask, SFD_NONBLOCK | SFD_CLOEXEC);
    if (use_handler) {
        close(sig);
        CHECK(pipe2(notify, O_NONBLOCK | O_CLOEXEC) == 0);
        sig = notify[0];
        struct sigaction action = {.sa_handler = on_child, .sa_flags = SA_RESTART};
        sigemptyset(&action.sa_mask);
        CHECK(sigaction(SIGCHLD, &action, NULL) == 0);
        CHECK(sigprocmask(SIG_UNBLOCK, &mask, NULL) == 0);
    }
    int poller = epoll_create1(EPOLL_CLOEXEC), pipefd[2];
    CHECK(sig >= 0 && poller >= 0 && pipe2(pipefd, O_CLOEXEC) == 0);
    struct epoll_event event = {.events = EPOLLIN | EPOLLET, .data.fd = sig};
    CHECK(epoll_ctl(poller, EPOLL_CTL_ADD, sig, &event) == 0);
    event.data.fd = pipefd[0];
    CHECK(epoll_ctl(poller, EPOLL_CTL_ADD, pipefd[0], &event) == 0);
    long start = ms();
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(pipefd[0]);
        if (dup2(pipefd[1], STDOUT_FILENO) < 0)
            _exit(126);
        close(pipefd[1]);
        execl("/bin/sh", "sh", "-c", "exec /usr/bin/env -i LXE_CHECK=ready", (char *)NULL);
        _exit(127);
    }
    close(pipefd[1]);
    CHECK(fcntl(pipefd[0], F_SETFL, O_NONBLOCK) == 0);
    long eof = -1, notified = -1;
    char data[64] = {0};
    size_t used = 0;
    while (eof < 0 || notified < 0) {
        long left = 5000 - (ms() - start);
        int ready = left > 0 ? epoll_wait(poller, &event, 1, left) : 0;
        if (ready < 0 && errno == EINTR)
            continue;
        if (ready != 1) {
            fprintf(stderr, "shell timeout eof=%ld signal=%ld bytes=%zu\n", eof, notified, used);
            return 1;
        }
        if (event.data.fd == sig) {
            if (use_handler) {
                unsigned char byte;
                CHECK(read(sig, &byte, 1) == 1 && byte == SIGCHLD);
            } else {
                struct signalfd_siginfo info;
                CHECK(read(sig, &info, sizeof info) == sizeof info);
                CHECK(info.ssi_signo == SIGCHLD && info.ssi_pid == (unsigned)pid);
            }
            notified = ms() - start;
        } else {
            for (;;) {
                CHECK(used < sizeof data - 1);
                ssize_t n = read(pipefd[0], data + used, sizeof data - 1 - used);
                if (n < 0 && errno == EAGAIN)
                    break;
                CHECK(n >= 0);
                if (!n) {
                    eof = ms() - start;
                    break;
                }
                used += n;
            }
        }
    }
    int status;
    CHECK(waitpid(pid, &status, WNOHANG) == pid);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    CHECK(strcmp(data, "LXE_CHECK=ready\n") == 0);
    printf("SHELL_WAKE_OK %s eof=%ld signal=%ld reap=%ld ms\n",
           use_handler ? "handler" : "signalfd", eof, notified, ms() - start);
    close(sig);
    if (use_handler)
        close(notify[1]);
    close(pipefd[0]);
    close(poller);
    return 0;
}

int main(void) { return probe(0) || probe(1); }
