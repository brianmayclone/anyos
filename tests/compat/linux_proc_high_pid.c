// SPDX-License-Identifier: MIT
// A process keeps /proc/self/fd when its number is above 65535. Claude Code
// looks up its folder there and did not start any more after half an hour.
// Run by hand, it takes about two minutes. KUnit checks the numbers.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

enum { HIGH = 65536, TRIES = 80000 };

#define CHECK(x) do { if (!(x)) { \
    printf("linux_proc_high_pid: FAIL pid %d line %d: %s (%s)\n", getpid(), __LINE__, #x, strerror(errno)); \
    return 1; } } while (0)

static void *number(void *out) { *(int *)out = gettid(); return NULL; }

static int look_at(int fd) {
    char name[64], target[256];
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(name, target, sizeof target);
    CHECK(n == 4 && !memcmp(target, "/tmp", 4));
    snprintf(name, sizeof name, "/proc/%d/fd/%d", getpid(), fd);
    CHECK(readlink(name, target, sizeof target) == 4);
    int again = open(name, O_RDONLY | O_DIRECTORY);
    CHECK(again >= 0 && close(again) == 0);
    snprintf(name, sizeof name, "/proc/self/fdinfo/%d", fd);
    CHECK(access(name, R_OK) == 0);
    return 0;
}

// Programs may raise their limit, and then have descriptors up to 8191.
static int look(void) {
    struct rlimit most = {8192, 8192};
    CHECK(setrlimit(RLIMIT_NOFILE, &most) == 0);
    int fd = open("/tmp", O_PATH | O_DIRECTORY);
    CHECK(fd >= 0 && dup2(fd, 1023) == 1023 && dup2(fd, 1024) == 1024 && dup2(fd, 8191) == 8191);
    return look_at(fd) || look_at(1023) || look_at(1024) || look_at(8191);
}

int main(void) {
    int last = getpid();
    if (look()) return 1;
    for (int i = 0; last < HIGH && i < TRIES; i++) {
        pthread_t t;
        CHECK(pthread_create(&t, NULL, number, &last) == 0 && pthread_join(t, NULL) == 0);
    }
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(getpid() > HIGH);
        _exit(look());
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid);
    if (status) return 1;
    printf("linux_proc_high_pid: PASS (pid %d)\n", pid);
    return 0;
}
