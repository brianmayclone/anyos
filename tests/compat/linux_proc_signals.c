// SPDX-License-Identifier: MIT
// cc -O2 -static -pthread linux_proc_signals.c -o proc_signals
// The signal sets in /proc/PID/status, which jstack and jcmd wait for, and
// names that a program gives its other threads.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_proc_signals: FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)
#define BIT(sig) (1ULL << ((sig) - 1))

static _Atomic int tid;
static pthread_barrier_t hold;

static void *thread(void *arg) {
    tid = syscall(SYS_gettid);
    pthread_barrier_wait(&hold);
    pthread_barrier_wait(&hold);
    return arg;
}

static void handler(int sig) { (void)sig; }

static unsigned long long field(int pid, const char *name) {
    char path[64], line[256];
    unsigned long long value = ~0ULL;
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *file = fopen(path, "r");
    if (!file) return value;
    while (fgets(line, sizeof line, file))
        if (!strncmp(line, name, strlen(name))) value = strtoull(line + strlen(name), NULL, 16);
    fclose(file);
    return value;
}

int main(void) {
    int me = getpid(), status;
    sigset_t set;
    signal(SIGQUIT, handler);
    signal(SIGRTMAX, handler);
    signal(SIGUSR2, SIG_IGN);
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigaddset(&set, SIGTERM);
    sigaddset(&set, SIGRTMIN + 3);
    CHECK(!sigprocmask(SIG_BLOCK, &set, NULL));
    CHECK(field(me, "SigBlk:") == (BIT(SIGUSR1) | BIT(SIGTERM) | BIT(SIGRTMIN + 3)));
    unsigned long long caught = field(me, "SigCgt:");
    CHECK((caught & (BIT(SIGQUIT) | BIT(SIGRTMAX))) == (BIT(SIGQUIT) | BIT(SIGRTMAX)));
    CHECK(!(caught & (BIT(SIGUSR2) | BIT(SIGHUP))));
    CHECK(field(me, "SigIgn:") & BIT(SIGUSR2));
    CHECK(field(me, "SigPnd:") == 0 && field(me, "ShdPnd:") == 0);
    CHECK(!syscall(SYS_tgkill, me, me, SIGUSR1) && !kill(me, SIGTERM));
    CHECK(field(me, "SigPnd:") == BIT(SIGUSR1) && field(me, "ShdPnd:") == BIT(SIGTERM));

    // Another process sees them as well.
    pid_t child = fork();
    if (!child) _exit(field(me, "SigCgt:") == caught && field(getpid(), "ShdPnd:") == 0 ? 0 : 1);
    CHECK(child > 0 && waitpid(child, &status, 0) == child && status == 0);

    pthread_t t;
    char name[16], path[64];
    pthread_barrier_init(&hold, NULL, 2);
    CHECK(!pthread_create(&t, NULL, thread, NULL));
    pthread_barrier_wait(&hold);
    CHECK(!pthread_setname_np(t, "worker"));
    CHECK(!pthread_getname_np(t, name, sizeof name) && !strcmp(name, "worker"));
    CHECK(!pthread_getname_np(pthread_self(), name, sizeof name) && strcmp(name, "worker"));
    snprintf(path, sizeof path, "/proc/self/task/%d/comm", tid);
    int fd = open(path, O_WRONLY);
    CHECK(fd >= 0 && write(fd, "a name that is too long", 23) == 23 && !close(fd));
    CHECK(!pthread_getname_np(t, name, sizeof name) && !strcmp(name, "a name that is "));
    pthread_barrier_wait(&hold);
    pthread_join(t, NULL);
    puts("linux_proc_signals: PASS");
    return 0;
}
