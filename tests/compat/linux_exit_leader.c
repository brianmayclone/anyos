// SPDX-License-Identifier: MIT
// A raw SYS_exit ends the leader alone. The worker later ends the group.
// cc -O2 -static -pthread linux_exit_leader.c -o linux_exit_leader
#define _GNU_SOURCE
#include <errno.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static int ready[2], gate[2];
static int leader_tid = 1;

static int receive(int fd, char expected) {
    struct pollfd p = { .fd = fd, .events = POLLIN };
    char c;
    return poll(&p, 1, 10000) == 1 && read(fd, &c, 1) == 1 && c == expected;
}

static int worker_exit;

static void *worker(void *unused) {
    (void)unused;
    // The kernel clears this word during the leader's exit. Do not rely on
    // pthread_create returning before the worker first gets scheduled.
    for (int i = 0; __atomic_load_n(&leader_tid, __ATOMIC_ACQUIRE); ++i) {
        if (i == 5000) _exit(80);
        usleep(1000);
    }
    if (write(ready[1], "r", 1) != 1 || !receive(gate[0], 'g')) _exit(81);
    syscall(worker_exit, 37);
    _exit(82);
}

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "linux_exit_leader: FAILED line %d: %s (errno %d)\n", \
            __LINE__, #test, errno); \
    return 1; \
} } while (0)

static int run(int call) {
    alarm(20);
    signal(SIGPIPE, SIG_IGN);
    CHECK(!pipe(ready) && !pipe(gate));
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        close(ready[0]);
        close(gate[1]);
        if (syscall(SYS_set_tid_address, &leader_tid) <= 0) _exit(83);
        worker_exit = call;
        pthread_t t;
        if (pthread_create(&t, NULL, worker, NULL)) _exit(84);
        syscall(SYS_exit, 12);
        _exit(85);
    }
    close(ready[1]);
    close(gate[0]);
    CHECK(receive(ready[0], 'r'));
    int status;
    const int peek = WEXITED | WNOWAIT;
    siginfo_t info = {0};
    for (int i = 0; i < 3; ++i) {
        usleep(20000);
        info.si_pid = -1;
        CHECK(!waitid(P_PID, pid, &info, peek | WNOHANG) && info.si_pid == 0);
        info.si_pid = -1;
        CHECK(!waitid(P_ALL, 0, &info, peek | WNOHANG) && info.si_pid == 0);
        CHECK(wait4(pid, &status, WNOHANG, NULL) == 0);
    }
    if (call == -1) {
        // A signal for the departed TID must not kill its surviving worker.
        CHECK(!syscall(SYS_tgkill, pid, pid, SIGTERM) || errno == ESRCH);
        usleep(30000);
        CHECK(wait4(pid, &status, WNOHANG, NULL) == 0);
        CHECK(!kill(pid, SIGTERM));
        CHECK(wait4(pid, &status, 0, NULL) == pid);
        CHECK(WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM);
        close(ready[0]);
        close(gate[1]);
        return 0;
    }
    CHECK(write(gate[1], "g", 1) == 1);
    CHECK(!waitid(P_PID, pid, &info, peek));
    CHECK(info.si_pid == pid && info.si_code == CLD_EXITED && info.si_status == 37);
    CHECK(wait4(pid, &status, 0, NULL) == pid);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 37);
    CHECK(waitid(P_PID, pid, &info, WEXITED | WNOHANG) == -1 && errno == ECHILD);
    close(ready[0]);
    close(gate[1]);
    return 0;
}

int main(void) {
    CHECK(!run(SYS_exit_group));
    CHECK(!run(SYS_exit));
    CHECK(!run(-1));
    puts("linux_exit_leader: PASS");
    return 0;
}
