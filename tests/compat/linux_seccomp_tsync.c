// cc -Wall -Wextra -pthread linux_seccomp_tsync.c -o checktsync
#define _GNU_SOURCE
#include <errno.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); exit(1); } } while (0)

static pthread_barrier_t barrier;
static long sibling;

static long install(unsigned flags, unsigned nr) {
    struct sock_filter code[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, nr, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EDOM),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = { 4, code };
    return syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, flags, &prog);
}

static void *worker(void *unused) {
    (void)unused;
    sibling = syscall(SYS_gettid);
    pthread_barrier_wait(&barrier);
    pthread_barrier_wait(&barrier);
    CHECK(prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) == 1);
    CHECK(syscall(SYS_getppid) == -1 && errno == EDOM);
    CHECK(!install(0, SYS_getuid));
    pthread_barrier_wait(&barrier);
    pthread_barrier_wait(&barrier);
    CHECK(syscall(SYS_getuid) == -1 && errno == EDOM);
    CHECK(syscall(SYS_getgid) >= 0);
    return NULL;
}

int main(void) {
    pthread_t thread;
    CHECK(!pthread_barrier_init(&barrier, NULL, 2));
    CHECK(!pthread_create(&thread, NULL, worker, NULL));
    pthread_barrier_wait(&barrier);
    CHECK(!prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0));
    CHECK(!install(SECCOMP_FILTER_FLAG_TSYNC, SYS_getppid));
    CHECK(syscall(SYS_getppid) == -1 && errno == EDOM);
    pthread_barrier_wait(&barrier);
    pthread_barrier_wait(&barrier);
    // Identical instructions independently installed are divergent chains.
    CHECK(!install(0, SYS_getuid));
    CHECK(install(SECCOMP_FILTER_FLAG_TSYNC, SYS_getgid) == sibling);
    CHECK(syscall(SYS_getgid) >= 0);
    pthread_barrier_wait(&barrier);
    CHECK(!pthread_join(thread, NULL));
    puts("LXE_TSYNC_OK");
    return 0;
}
