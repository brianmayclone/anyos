// cc -O2 -static -pthread -o checkclone linux_clone3_pidfd.c
// Run inside LXE. Actual pidfd creation is not supported yet.
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <linux/sched.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static void *echo(void *arg) {
    return arg;
}

int main(void) {
    int sentinel = 123456;
    struct clone_args args = {
        .pidfd = (uintptr_t)&sentinel,
        .exit_signal = SIGCHLD,
    };
    long pid = syscall(SYS_clone3, &args, sizeof(args));
    if (pid == 0) _exit(17);
    assert(pid > 0);
    int status;
    assert(waitpid(pid, &status, 0) == pid);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 17);
    assert(sentinel == 123456);

    args.flags = CLONE_PIDFD;
    args.pidfd = 0;
    pid = syscall(SYS_clone3, &args, sizeof(args));
    if (pid == 0) _exit(1);
    assert(pid == -1 && errno == ENOSYS);

    for (uintptr_t i = 1; i <= 64; ++i) {
        pthread_t thread;
        void *result = NULL;
        assert(pthread_create(&thread, NULL, echo, (void *)i) == 0);
        assert(pthread_join(thread, &result) == 0);
        assert(result == (void *)i);
    }
    puts("clone3 and 64 pthread joins passed");
}
